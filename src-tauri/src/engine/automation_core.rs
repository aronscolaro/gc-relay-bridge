use std::collections::{HashMap, HashSet};

use crate::{
    config::{AppConfig, ArtNetSourcePolicyConfig, RelayOutputConfig, RuleConfig, StartupPolicy},
    domain::{GlobalMode, RuleState},
    engine::{
        output_coordinator::{
            AggregateEvaluation, CommandIntent, CoordinatorAction, CoordinatorError,
            ManualOverride, OutputCoordinator, OutputPolicy,
        },
        rule_engine::{LevelRule, aggregate_or},
    },
    integrations::{
        artnet::{
            protocol::{ArtDmxPacket, SourceKey},
            source_policy::{ArtNetRuleSources, ArtNetSourcePolicy},
        },
        midi::protocol::{MidiEvent, MidiMessageKind},
    },
    safety::SafetyState,
};
use serde::Serialize;

#[derive(Debug)]
enum RuntimeRuleKind {
    ArtNet {
        interface_id: String,
        port_address: u16,
        sources: ArtNetRuleSources,
        level: LevelRule,
    },
    MidiCc {
        port_fingerprint: String,
        channel: u8,
        controller: u8,
        level: LevelRule,
    },
    MidiNote {
        port_fingerprint: String,
        channel: u8,
        note: u8,
        state: RuleState,
    },
}

#[derive(Debug)]
struct RuntimeRule {
    enabled: bool,
    kind: RuntimeRuleKind,
    received_sample: bool,
    loss_due: bool,
}

impl RuntimeRule {
    fn state(&self) -> RuleState {
        match &self.kind {
            RuntimeRuleKind::ArtNet { level, .. } | RuntimeRuleKind::MidiCc { level, .. } => {
                level.state()
            }
            RuntimeRuleKind::MidiNote { state, .. } => *state,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputCoreSnapshot {
    pub output_id: String,
    pub aggregate: RuleState,
    pub desired: Option<bool>,
    pub observed: Option<bool>,
    pub recovery_pending: bool,
}

#[derive(Debug)]
pub struct AutomationCore {
    outputs: HashMap<String, RelayOutputConfig>,
    output_rules: HashMap<String, Vec<String>>,
    rules: HashMap<String, RuntimeRule>,
    coordinator: OutputCoordinator,
}

impl AutomationCore {
    pub fn new(config: &AppConfig, safety: &SafetyState, mode: GlobalMode) -> Result<Self, String> {
        config.validate().map_err(|error| error.to_string())?;
        let mut coordinator = OutputCoordinator::new();
        let mut outputs = HashMap::new();
        let mut output_rules = HashMap::new();
        let mut rules = HashMap::new();

        for output in &config.outputs {
            coordinator.register_output(OutputPolicy {
                id: output.id.clone(),
                enabled: output.enabled,
                commissioned: output.commissioned,
                target_valid: false,
                connected: false,
                signal_loss_policy: output.signal_loss_policy,
                recovery_policy: output.recovery_policy,
                minimum_dwell_ms: output.minimum_dwell_ms,
            });
            if safety
                .recovery_pending_output_ids
                .iter()
                .any(|id| id == &output.id)
            {
                coordinator
                    .restore_recovery_pending(&output.id)
                    .map_err(|error| error.to_string())?;
            }

            let mut rule_ids = Vec::with_capacity(output.rules.len());
            for rule_config in &output.rules {
                let (id, rule) = build_rule(rule_config, output.signal_loss_timeout_ms)?;
                rule_ids.push(id.clone());
                rules.insert(id, rule);
            }
            output_rules.insert(output.id.clone(), rule_ids);
            outputs.insert(output.id.clone(), output.clone());
        }
        coordinator.set_mode(mode);
        Ok(Self {
            outputs,
            output_rules,
            rules,
            coordinator,
        })
    }

    pub fn set_mode(&mut self, mode: GlobalMode) {
        self.coordinator.set_mode(mode);
    }

    pub fn set_device_eligibility(
        &mut self,
        device_id: &str,
        connected: bool,
        valid_connectors: &HashSet<(u16, u16)>,
    ) -> Result<(), CoordinatorError> {
        for output in self
            .outputs
            .values()
            .filter(|output| output.device_id == device_id)
        {
            self.coordinator.set_runtime_eligibility(
                &output.id,
                connected,
                valid_connectors.contains(&(output.module, output.port)),
            )?;
        }
        Ok(())
    }

    pub fn ingest_artnet(
        &mut self,
        interface_id: &str,
        source: SourceKey,
        packet: &ArtDmxPacket,
        now_ms: u64,
    ) -> Result<Vec<CoordinatorAction>, CoordinatorError> {
        for rule in self.rules.values_mut() {
            let RuntimeRuleKind::ArtNet {
                interface_id: selected_interface,
                port_address,
                sources,
                level,
            } = &mut rule.kind
            else {
                continue;
            };
            if rule.enabled
                && selected_interface == interface_id
                && *port_address == packet.port_address
            {
                sources.ingest(source, packet, now_ms);
                if let Some(value) = sources.effective().value {
                    level.apply_sample(u16::from(value), now_ms);
                    rule.received_sample = true;
                    rule.loss_due = false;
                }
            }
        }
        self.evaluate_all(now_ms)
    }

    pub fn ingest_midi(
        &mut self,
        port_fingerprint: &str,
        event: &MidiEvent,
        now_ms: u64,
    ) -> Result<Vec<CoordinatorAction>, CoordinatorError> {
        for rule in self.rules.values_mut() {
            if !rule.enabled {
                continue;
            }
            match &mut rule.kind {
                RuntimeRuleKind::MidiCc {
                    port_fingerprint: selected_port,
                    channel,
                    controller,
                    level,
                } if selected_port == port_fingerprint
                    && *channel == event.channel
                    && *controller == event.number
                    && event.kind == MidiMessageKind::ControlChange =>
                {
                    level.apply_sample(u16::from(event.value), now_ms);
                    rule.received_sample = true;
                    rule.loss_due = false;
                }
                RuntimeRuleKind::MidiNote {
                    port_fingerprint: selected_port,
                    channel,
                    note,
                    state,
                } if selected_port == port_fingerprint
                    && *channel == event.channel
                    && *note == event.number =>
                {
                    *state = if event.active {
                        RuleState::Asserted
                    } else {
                        RuleState::Deasserted
                    };
                    rule.received_sample = true;
                    rule.loss_due = false;
                }
                _ => {}
            }
        }
        self.evaluate_all(now_ms)
    }

    pub fn mark_midi_port_missing(
        &mut self,
        port_fingerprint: &str,
        now_ms: u64,
    ) -> Result<Vec<CoordinatorAction>, CoordinatorError> {
        for rule in self.rules.values_mut() {
            match &mut rule.kind {
                RuntimeRuleKind::MidiCc {
                    port_fingerprint: selected_port,
                    level,
                    ..
                } if selected_port == port_fingerprint => {
                    level.mark_unknown();
                    rule.loss_due = rule.received_sample;
                }
                RuntimeRuleKind::MidiNote {
                    port_fingerprint: selected_port,
                    state,
                    ..
                } if selected_port == port_fingerprint => {
                    *state = RuleState::Unknown;
                    rule.loss_due = rule.received_sample;
                }
                _ => {}
            }
        }
        self.evaluate_all(now_ms)
    }

    pub fn tick(&mut self, now_ms: u64) -> Result<Vec<CoordinatorAction>, CoordinatorError> {
        for rule in self.rules.values_mut() {
            match &mut rule.kind {
                RuntimeRuleKind::ArtNet { sources, level, .. } => {
                    if let Some(value) = sources.advance_time(now_ms).value {
                        level.apply_sample(u16::from(value), now_ms);
                        rule.received_sample = true;
                        rule.loss_due = false;
                    } else {
                        level.mark_unknown();
                        rule.loss_due = rule.received_sample;
                    }
                }
                RuntimeRuleKind::MidiCc { level, .. } => {
                    level.advance_time(now_ms);
                }
                RuntimeRuleKind::MidiNote { .. } => {}
            }
        }
        self.evaluate_all(now_ms)
    }

    pub fn confirm_observed(
        &mut self,
        output_id: &str,
        observed: bool,
        now_ms: u64,
    ) -> Result<Vec<CoordinatorAction>, CoordinatorError> {
        self.coordinator.confirm_observed(output_id, observed)?;
        self.evaluate_output(output_id, now_ms)
            .map(|action| vec![action])
    }

    pub fn mark_command_written(
        &mut self,
        intent: &CommandIntent,
        now_ms: u64,
    ) -> Result<(), CoordinatorError> {
        self.coordinator.mark_command_written(intent, now_ms)
    }

    pub fn cancel_in_flight(&mut self, output_id: &str) -> Result<(), CoordinatorError> {
        self.coordinator.cancel_in_flight(output_id)
    }

    pub fn set_override(
        &mut self,
        output_id: &str,
        manual_override: ManualOverride,
        now_ms: u64,
    ) -> Result<CoordinatorAction, CoordinatorError> {
        self.coordinator.set_override(output_id, manual_override)?;
        self.evaluate_output(output_id, now_ms)
    }

    pub fn acknowledge_recovery(
        &mut self,
        output_id: &str,
        now_ms: u64,
    ) -> Result<CoordinatorAction, CoordinatorError> {
        self.coordinator.acknowledge_recovery(output_id)?;
        self.evaluate_output(output_id, now_ms)
    }

    pub fn aggregate(&self, output_id: &str) -> RuleState {
        self.aggregate_for(output_id)
    }

    pub fn confirm_recovery_latch_persisted(
        &mut self,
        output_id: &str,
        now_ms: u64,
    ) -> Result<CoordinatorAction, CoordinatorError> {
        self.coordinator
            .confirm_recovery_latch_persisted(output_id, now_ms)
    }

    pub fn output(&self, output_id: &str) -> Option<&RelayOutputConfig> {
        self.outputs.get(output_id)
    }

    pub fn outputs_for_device(&self, device_id: &str) -> Vec<(String, u16, u16)> {
        self.outputs
            .values()
            .filter(|output| output.device_id == device_id)
            .map(|output| (output.id.clone(), output.module, output.port))
            .collect()
    }

    pub fn snapshots(&self) -> Vec<OutputCoreSnapshot> {
        let mut snapshots = self
            .outputs
            .keys()
            .map(|output_id| OutputCoreSnapshot {
                output_id: output_id.clone(),
                aggregate: self.aggregate_for(output_id),
                desired: self.coordinator.desired(output_id).unwrap_or(None),
                observed: self.coordinator.observed(output_id).unwrap_or(None),
                recovery_pending: self
                    .coordinator
                    .recovery_pending(output_id)
                    .unwrap_or(false),
            })
            .collect::<Vec<_>>();
        snapshots.sort_unstable_by(|left, right| left.output_id.cmp(&right.output_id));
        snapshots
    }

    fn evaluate_all(&mut self, now_ms: u64) -> Result<Vec<CoordinatorAction>, CoordinatorError> {
        let output_ids = self.outputs.keys().cloned().collect::<Vec<_>>();
        output_ids
            .iter()
            .map(|output_id| self.evaluate_output(output_id, now_ms))
            .collect()
    }

    fn evaluate_output(
        &mut self,
        output_id: &str,
        now_ms: u64,
    ) -> Result<CoordinatorAction, CoordinatorError> {
        let aggregate = self.aggregate_for(output_id);
        let loss_policy_due = aggregate == RuleState::Unknown && self.loss_due_for(output_id);
        self.coordinator.evaluate(
            output_id,
            AggregateEvaluation {
                state: aggregate,
                loss_policy_due,
            },
            now_ms,
        )
    }

    fn aggregate_for(&self, output_id: &str) -> RuleState {
        self.output_rules
            .get(output_id)
            .and_then(|ids| {
                aggregate_or(
                    ids.iter().filter_map(|id| {
                        self.rules.get(id).map(|rule| (rule.enabled, rule.state()))
                    }),
                )
            })
            .unwrap_or(RuleState::Unknown)
    }

    fn loss_due_for(&self, output_id: &str) -> bool {
        self.output_rules.get(output_id).is_some_and(|ids| {
            ids.iter().any(|id| {
                self.rules
                    .get(id)
                    .is_some_and(|rule| rule.enabled && rule.loss_due)
            })
        })
    }
}

fn build_rule(
    config: &RuleConfig,
    signal_loss_timeout_ms: u64,
) -> Result<(String, RuntimeRule), String> {
    match config {
        RuleConfig::ArtNetLevel {
            id,
            enabled,
            interface_id,
            port_address,
            channel_1_based,
            on_threshold,
            off_threshold,
            debounce_ms,
            source_policy,
            startup_policy,
        } => {
            let mut level = LevelRule::new(
                id,
                u16::from(*on_threshold),
                u16::from(*off_threshold),
                *debounce_ms,
            )
            .map_err(|error| error.to_string())?;
            initialize_level(&mut level, *startup_policy);
            Ok((
                id.clone(),
                RuntimeRule {
                    enabled: *enabled,
                    received_sample: false,
                    loss_due: false,
                    kind: RuntimeRuleKind::ArtNet {
                        interface_id: interface_id.clone(),
                        port_address: *port_address,
                        sources: ArtNetRuleSources::new(
                            *channel_1_based,
                            match source_policy {
                                ArtNetSourcePolicyConfig::AutoLock => {
                                    ArtNetSourcePolicy::AutoLock {
                                        signal_loss_timeout_ms,
                                    }
                                }
                                ArtNetSourcePolicyConfig::HtpMerge => ArtNetSourcePolicy::HtpMerge,
                            },
                        ),
                        level,
                    },
                },
            ))
        }
        RuleConfig::MidiCcLevel {
            id,
            enabled,
            port_fingerprint,
            channel_1_based,
            controller,
            on_threshold,
            off_threshold,
            debounce_ms,
            startup_policy,
        } => {
            let mut level = LevelRule::new(
                id,
                u16::from(*on_threshold),
                u16::from(*off_threshold),
                *debounce_ms,
            )
            .map_err(|error| error.to_string())?;
            initialize_level(&mut level, *startup_policy);
            Ok((
                id.clone(),
                RuntimeRule {
                    enabled: *enabled,
                    received_sample: false,
                    loss_due: false,
                    kind: RuntimeRuleKind::MidiCc {
                        port_fingerprint: port_fingerprint.clone(),
                        channel: *channel_1_based,
                        controller: *controller,
                        level,
                    },
                },
            ))
        }
        RuleConfig::MidiNoteLevel {
            id,
            enabled,
            port_fingerprint,
            channel_1_based,
            note,
            startup_policy,
        } => Ok((
            id.clone(),
            RuntimeRule {
                enabled: *enabled,
                received_sample: false,
                loss_due: false,
                kind: RuntimeRuleKind::MidiNote {
                    port_fingerprint: port_fingerprint.clone(),
                    channel: *channel_1_based,
                    note: *note,
                    state: startup_state(*startup_policy),
                },
            },
        )),
    }
}

fn initialize_level(level: &mut LevelRule, startup_policy: StartupPolicy) {
    if startup_policy == StartupPolicy::AssumeInactive {
        level.assume_inactive();
    }
}

fn startup_state(policy: StartupPolicy) -> RuleState {
    match policy {
        StartupPolicy::WaitForFirstEvent => RuleState::Unknown,
        StartupPolicy::AssumeInactive => RuleState::Deasserted,
    }
}

#[cfg(test)]
mod tests {
    use std::{collections::HashSet, net::Ipv4Addr};

    use crate::{
        config::{
            AppConfig, ArtNetSourcePolicyConfig, GlobalCacheDeviceConfig, RecoveryPolicy,
            RelayOutputConfig, RuleConfig, SignalLossPolicy, StartupPolicy,
        },
        domain::{GlobalMode, RuleState},
        engine::output_coordinator::CoordinatorAction,
        integrations::{
            artnet::protocol::{ArtDmxPacket, SourceKey},
            midi::protocol::parse_midi_message,
        },
        safety::SafetyState,
    };

    use super::AutomationCore;

    fn config() -> AppConfig {
        AppConfig {
            devices: vec![GlobalCacheDeviceConfig {
                id: "gc".to_owned(),
                name: "Fake".to_owned(),
                host: "127.0.0.1".to_owned(),
                port: 4998,
                enabled: true,
                discovery_uuid: None,
            }],
            outputs: vec![RelayOutputConfig {
                id: "relay".to_owned(),
                name: "Relay".to_owned(),
                device_id: "gc".to_owned(),
                module: 1,
                port: 1,
                enabled: true,
                signal_loss_policy: SignalLossPolicy::Off,
                signal_loss_timeout_ms: 5_000,
                recovery_policy: RecoveryPolicy::ReconcileImmediately,
                minimum_dwell_ms: 0,
                commissioned: true,
                rules: vec![
                    RuleConfig::ArtNetLevel {
                        id: "artnet".to_owned(),
                        enabled: true,
                        interface_id: "lo0@127.0.0.1".to_owned(),
                        port_address: 1,
                        channel_1_based: 128,
                        on_threshold: 128,
                        off_threshold: 127,
                        debounce_ms: 0,
                        source_policy: ArtNetSourcePolicyConfig::AutoLock,
                        startup_policy: StartupPolicy::WaitForFirstEvent,
                    },
                    RuleConfig::MidiCcLevel {
                        id: "midi".to_owned(),
                        enabled: true,
                        port_fingerprint: "virtual".to_owned(),
                        channel_1_based: 1,
                        controller: 21,
                        on_threshold: 64,
                        off_threshold: 63,
                        debounce_ms: 0,
                        startup_policy: StartupPolicy::WaitForFirstEvent,
                    },
                ],
            }],
            ..AppConfig::default()
        }
    }

    fn source() -> SourceKey {
        SourceKey {
            remote_ipv4: Ipv4Addr::LOCALHOST,
            physical: 0,
            port_address: 1,
        }
    }

    fn packet(value: u8) -> ArtDmxPacket {
        let mut payload = vec![0; 512];
        payload[127] = value;
        ArtDmxPacket {
            protocol_version: 14,
            sequence: 1,
            physical: 0,
            port_address: 1,
            payload,
        }
    }

    #[test]
    fn wait_for_first_event_stays_unknown_and_disarmed_never_emits() {
        let mut core =
            AutomationCore::new(&config(), &SafetyState::default(), GlobalMode::Disarmed).unwrap();
        assert_eq!(core.snapshots()[0].aggregate, RuleState::Unknown);
        let actions = core
            .ingest_artnet("lo0@127.0.0.1", source(), &packet(255), 1)
            .unwrap();
        assert!(
            actions
                .iter()
                .all(|action| *action == CoordinatorAction::None)
        );
        assert_eq!(core.snapshots()[0].desired, Some(true));
    }

    #[test]
    fn artnet_and_midi_are_combined_with_ternary_or() {
        let mut core =
            AutomationCore::new(&config(), &SafetyState::default(), GlobalMode::Armed).unwrap();
        core.set_device_eligibility("gc", true, &HashSet::from([(1, 1)]))
            .unwrap();
        core.confirm_observed("relay", false, 0).unwrap();

        let actions = core
            .ingest_artnet("lo0@127.0.0.1", source(), &packet(0), 1)
            .unwrap();
        assert!(
            actions
                .iter()
                .all(|action| *action == CoordinatorAction::None)
        );
        assert_eq!(core.snapshots()[0].aggregate, RuleState::Unknown);

        let event = parse_midi_message(&[0xb0, 21, 127]).unwrap();
        let actions = core.ingest_midi("virtual", &event, 2).unwrap();
        assert!(actions.iter().any(
            |action| matches!(action, CoordinatorAction::CommandReady(intent) if intent.target)
        ));
        assert_eq!(core.snapshots()[0].aggregate, RuleState::Asserted);
    }

    #[test]
    fn artnet_expires_but_midi_silence_remains_valid_until_port_missing() {
        let mut core =
            AutomationCore::new(&config(), &SafetyState::default(), GlobalMode::Disarmed).unwrap();
        let event = parse_midi_message(&[0xb0, 21, 0]).unwrap();
        core.ingest_midi("virtual", &event, 0).unwrap();
        core.ingest_artnet("lo0@127.0.0.1", source(), &packet(0), 0)
            .unwrap();
        core.tick(20_000).unwrap();
        assert_eq!(core.snapshots()[0].aggregate, RuleState::Unknown);

        let event = parse_midi_message(&[0xb0, 21, 127]).unwrap();
        core.ingest_midi("virtual", &event, 20_001).unwrap();
        core.tick(200_000).unwrap();
        assert_eq!(core.snapshots()[0].aggregate, RuleState::Asserted);
        core.mark_midi_port_missing("virtual", 200_001).unwrap();
        assert_eq!(core.snapshots()[0].aggregate, RuleState::Unknown);
    }
}
