use std::collections::HashMap;

use crate::{
    config::{RecoveryPolicy, SignalLossPolicy},
    domain::{GlobalMode, RuleState},
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ManualOverride {
    Auto,
    ForceOn,
    ForceOff,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandReason {
    Transition,
    Divergence,
    Reconciliation,
    LossPolicy,
    Override,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandIntent {
    pub output_id: String,
    pub target: bool,
    pub reason: CommandReason,
    pub mode_epoch: u64,
    pub config_generation: u64,
    pub not_before_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoordinatorAction {
    None,
    PersistRecoveryLatch {
        output_id: String,
        target_after_persist: bool,
    },
    CommandReady(CommandIntent),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AggregateEvaluation {
    pub state: RuleState,
    pub loss_policy_due: bool,
}

impl AggregateEvaluation {
    pub fn known(state: RuleState) -> Self {
        debug_assert!(state != RuleState::Unknown);
        Self {
            state,
            loss_policy_due: false,
        }
    }

    pub fn unknown(loss_policy_due: bool) -> Self {
        Self {
            state: RuleState::Unknown,
            loss_policy_due,
        }
    }
}

#[derive(Debug, Clone)]
pub struct OutputPolicy {
    pub id: String,
    pub enabled: bool,
    pub commissioned: bool,
    pub target_valid: bool,
    pub connected: bool,
    pub signal_loss_policy: SignalLossPolicy,
    pub recovery_policy: RecoveryPolicy,
    pub minimum_dwell_ms: u64,
}

#[derive(Debug, Clone)]
struct OutputRuntime {
    policy: OutputPolicy,
    aggregate: AggregateEvaluation,
    last_known_target: Option<bool>,
    desired: Option<bool>,
    observed: Option<bool>,
    manual_override: ManualOverride,
    recovery_pending: bool,
    latch_target_awaiting_persist: Option<bool>,
    pending: Option<CommandIntent>,
    in_flight: Option<CommandIntent>,
    last_command_written_at_ms: Option<u64>,
}

impl OutputRuntime {
    fn new(policy: OutputPolicy) -> Self {
        Self {
            policy,
            aggregate: AggregateEvaluation::unknown(false),
            last_known_target: None,
            desired: None,
            observed: None,
            manual_override: ManualOverride::Auto,
            recovery_pending: false,
            latch_target_awaiting_persist: None,
            pending: None,
            in_flight: None,
            last_command_written_at_ms: None,
        }
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum CoordinatorError {
    #[error("unknown output {0}")]
    UnknownOutput(String),
    #[error("manual override is only available in ARMED")]
    OverrideOutsideArmed,
    #[error("recovery can only be acknowledged with a known aggregate")]
    RecoverySourceUnknown,
    #[error("recovery latch was not awaiting persistence")]
    LatchNotAwaitingPersistence,
    #[error("command intent is stale or no longer pending")]
    StaleIntent,
}

#[derive(Debug)]
pub struct OutputCoordinator {
    mode: GlobalMode,
    mode_epoch: u64,
    config_generation: u64,
    outputs: HashMap<String, OutputRuntime>,
}

impl Default for OutputCoordinator {
    fn default() -> Self {
        Self::new()
    }
}

impl OutputCoordinator {
    pub fn new() -> Self {
        Self {
            mode: GlobalMode::Disarmed,
            mode_epoch: 0,
            config_generation: 0,
            outputs: HashMap::new(),
        }
    }

    pub fn register_output(&mut self, policy: OutputPolicy) {
        self.outputs
            .insert(policy.id.clone(), OutputRuntime::new(policy));
    }

    pub fn set_runtime_eligibility(
        &mut self,
        output_id: &str,
        connected: bool,
        target_valid: bool,
    ) -> Result<(), CoordinatorError> {
        let output = self.output_mut(output_id)?;
        output.policy.connected = connected;
        output.policy.target_valid = target_valid;
        if !connected || !target_valid {
            output.pending = None;
        }
        Ok(())
    }

    pub fn restore_recovery_pending(&mut self, output_id: &str) -> Result<(), CoordinatorError> {
        let output = self.output_mut(output_id)?;
        output.recovery_pending = true;
        Ok(())
    }

    pub fn set_mode(&mut self, mode: GlobalMode) {
        if self.mode == mode {
            return;
        }

        self.mode = mode;
        self.mode_epoch = self.mode_epoch.saturating_add(1);
        for output in self.outputs.values_mut() {
            output.pending = None;
            if mode != GlobalMode::Armed {
                output.manual_override = ManualOverride::Auto;
            }
        }
    }

    pub fn bump_config_generation(&mut self) {
        self.config_generation = self.config_generation.saturating_add(1);
        for output in self.outputs.values_mut() {
            output.pending = None;
        }
    }

    pub fn set_override(
        &mut self,
        output_id: &str,
        manual_override: ManualOverride,
    ) -> Result<(), CoordinatorError> {
        if self.mode != GlobalMode::Armed && manual_override != ManualOverride::Auto {
            return Err(CoordinatorError::OverrideOutsideArmed);
        }

        let output = self.output_mut(output_id)?;
        output.manual_override = manual_override;
        output.pending = None;
        Ok(())
    }

    pub fn evaluate(
        &mut self,
        output_id: &str,
        aggregate: AggregateEvaluation,
        now_ms: u64,
    ) -> Result<CoordinatorAction, CoordinatorError> {
        let mode = self.mode;
        let mode_epoch = self.mode_epoch;
        let config_generation = self.config_generation;
        let output = self.output_mut(output_id)?;
        output.aggregate = aggregate;

        if let Some(known) = rule_state_target(aggregate.state) {
            output.last_known_target = Some(known);
        }

        let target = effective_target(output);
        output.desired = target;

        if mode != GlobalMode::Armed || !eligible_for_automation(output) {
            output.pending = None;
            return Ok(CoordinatorAction::None);
        }

        if output.manual_override == ManualOverride::Auto
            && aggregate.state == RuleState::Unknown
            && aggregate.loss_policy_due
            && output.policy.recovery_policy == RecoveryPolicy::RequireManualRearm
            && !output.recovery_pending
        {
            if let Some(target_after_persist) = target
                && output.latch_target_awaiting_persist.is_none()
            {
                output.latch_target_awaiting_persist = Some(target_after_persist);
                return Ok(CoordinatorAction::PersistRecoveryLatch {
                    output_id: output.policy.id.clone(),
                    target_after_persist,
                });
            }
            return Ok(CoordinatorAction::None);
        }

        schedule_or_return_ready(
            output,
            target,
            command_reason(output),
            mode_epoch,
            config_generation,
            now_ms,
        )
    }

    pub fn confirm_recovery_latch_persisted(
        &mut self,
        output_id: &str,
        now_ms: u64,
    ) -> Result<CoordinatorAction, CoordinatorError> {
        let mode_epoch = self.mode_epoch;
        let config_generation = self.config_generation;
        let mode = self.mode;
        let output = self.output_mut(output_id)?;
        let Some(target) = output.latch_target_awaiting_persist.take() else {
            return Err(CoordinatorError::LatchNotAwaitingPersistence);
        };

        output.recovery_pending = true;
        output.desired = Some(target);
        if mode != GlobalMode::Armed || !eligible_for_automation(output) {
            return Ok(CoordinatorAction::None);
        }

        schedule_or_return_ready(
            output,
            Some(target),
            CommandReason::LossPolicy,
            mode_epoch,
            config_generation,
            now_ms,
        )
    }

    pub fn acknowledge_recovery(&mut self, output_id: &str) -> Result<(), CoordinatorError> {
        let output = self.output_mut(output_id)?;
        if rule_state_target(output.aggregate.state).is_none() {
            return Err(CoordinatorError::RecoverySourceUnknown);
        }
        output.recovery_pending = false;
        output.latch_target_awaiting_persist = None;
        output.pending = None;
        Ok(())
    }

    pub fn confirm_observed(
        &mut self,
        output_id: &str,
        observed: bool,
    ) -> Result<(), CoordinatorError> {
        let output = self.output_mut(output_id)?;
        output.observed = Some(observed);
        output.in_flight = None;
        Ok(())
    }

    pub fn cancel_in_flight(&mut self, output_id: &str) -> Result<(), CoordinatorError> {
        let output = self.output_mut(output_id)?;
        output.in_flight = None;
        Ok(())
    }

    pub fn poll_ready(
        &mut self,
        output_id: &str,
        now_ms: u64,
    ) -> Result<CoordinatorAction, CoordinatorError> {
        let output = self.output_mut(output_id)?;
        let Some(intent) = output.pending.as_ref() else {
            return Ok(CoordinatorAction::None);
        };
        if now_ms < intent.not_before_ms {
            return Ok(CoordinatorAction::None);
        }
        Ok(CoordinatorAction::CommandReady(intent.clone()))
    }

    pub fn revalidate_intent(&self, intent: &CommandIntent) -> bool {
        let Some(output) = self.outputs.get(&intent.output_id) else {
            return false;
        };

        self.mode == GlobalMode::Armed
            && self.mode_epoch == intent.mode_epoch
            && self.config_generation == intent.config_generation
            && eligible_for_automation(output)
            && output.desired == Some(intent.target)
            && output.pending.as_ref() == Some(intent)
    }

    pub fn mark_command_written(
        &mut self,
        intent: &CommandIntent,
        now_ms: u64,
    ) -> Result<(), CoordinatorError> {
        if !self.revalidate_intent(intent) {
            return Err(CoordinatorError::StaleIntent);
        }

        let output = self.output_mut(&intent.output_id)?;
        output.in_flight = output.pending.take();
        output.last_command_written_at_ms = Some(now_ms);
        Ok(())
    }

    pub fn desired(&self, output_id: &str) -> Result<Option<bool>, CoordinatorError> {
        self.output(output_id).map(|output| output.desired)
    }

    pub fn recovery_pending(&self, output_id: &str) -> Result<bool, CoordinatorError> {
        self.output(output_id).map(|output| output.recovery_pending)
    }

    pub fn observed(&self, output_id: &str) -> Result<Option<bool>, CoordinatorError> {
        self.output(output_id).map(|output| output.observed)
    }

    fn output(&self, output_id: &str) -> Result<&OutputRuntime, CoordinatorError> {
        self.outputs
            .get(output_id)
            .ok_or_else(|| CoordinatorError::UnknownOutput(output_id.to_owned()))
    }

    fn output_mut(&mut self, output_id: &str) -> Result<&mut OutputRuntime, CoordinatorError> {
        self.outputs
            .get_mut(output_id)
            .ok_or_else(|| CoordinatorError::UnknownOutput(output_id.to_owned()))
    }
}

fn rule_state_target(state: RuleState) -> Option<bool> {
    match state {
        RuleState::Asserted => Some(true),
        RuleState::Deasserted => Some(false),
        RuleState::Unknown => None,
    }
}

fn eligible_for_automation(output: &OutputRuntime) -> bool {
    output.policy.enabled
        && output.policy.commissioned
        && output.policy.target_valid
        && output.policy.connected
}

fn loss_policy_target(output: &OutputRuntime) -> Option<bool> {
    match output.policy.signal_loss_policy {
        SignalLossPolicy::HoldLast => output.observed.or(output.last_known_target),
        SignalLossPolicy::Off => Some(false),
        SignalLossPolicy::On => Some(true),
    }
}

fn effective_target(output: &OutputRuntime) -> Option<bool> {
    match output.manual_override {
        ManualOverride::ForceOn => return Some(true),
        ManualOverride::ForceOff => return Some(false),
        ManualOverride::Auto => {}
    }

    if output.recovery_pending {
        return loss_policy_target(output);
    }

    if let Some(target) = rule_state_target(output.aggregate.state) {
        return Some(target);
    }

    if output.aggregate.loss_policy_due {
        loss_policy_target(output)
    } else {
        output.last_known_target
    }
}

fn command_reason(output: &OutputRuntime) -> CommandReason {
    if output.manual_override != ManualOverride::Auto {
        CommandReason::Override
    } else if output.aggregate.state == RuleState::Unknown {
        CommandReason::LossPolicy
    } else if output.observed.is_some() && output.observed != output.desired {
        CommandReason::Divergence
    } else {
        CommandReason::Transition
    }
}

fn schedule_or_return_ready(
    output: &mut OutputRuntime,
    target: Option<bool>,
    reason: CommandReason,
    mode_epoch: u64,
    config_generation: u64,
    now_ms: u64,
) -> Result<CoordinatorAction, CoordinatorError> {
    let Some(target) = target else {
        output.pending = None;
        return Ok(CoordinatorAction::None);
    };

    if output.policy.signal_loss_policy == SignalLossPolicy::HoldLast
        && output.aggregate.state == RuleState::Unknown
        && output.manual_override == ManualOverride::Auto
    {
        output.pending = None;
        return Ok(CoordinatorAction::None);
    }

    if output.observed == Some(target)
        || output
            .in_flight
            .as_ref()
            .is_some_and(|intent| intent.target == target)
    {
        output.pending = None;
        return Ok(CoordinatorAction::None);
    }

    let not_before_ms = output
        .last_command_written_at_ms
        .map(|last| last.saturating_add(output.policy.minimum_dwell_ms))
        .unwrap_or(now_ms)
        .max(now_ms);

    let intent = CommandIntent {
        output_id: output.policy.id.clone(),
        target,
        reason,
        mode_epoch,
        config_generation,
        not_before_ms,
    };

    if output.pending.as_ref() != Some(&intent) {
        output.pending = Some(intent.clone());
    }

    if now_ms >= not_before_ms {
        Ok(CoordinatorAction::CommandReady(intent))
    } else {
        Ok(CoordinatorAction::None)
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AggregateEvaluation, CommandReason, CoordinatorAction, ManualOverride, OutputCoordinator,
        OutputPolicy,
    };
    use crate::{
        config::{RecoveryPolicy, SignalLossPolicy},
        domain::{GlobalMode, RuleState},
    };

    fn policy(loss: SignalLossPolicy, recovery: RecoveryPolicy, dwell: u64) -> OutputPolicy {
        OutputPolicy {
            id: "output-1".to_owned(),
            enabled: true,
            commissioned: true,
            target_valid: true,
            connected: true,
            signal_loss_policy: loss,
            recovery_policy: recovery,
            minimum_dwell_ms: dwell,
        }
    }

    #[test]
    fn disarmed_calculates_desired_but_never_emits() {
        let mut coordinator = OutputCoordinator::new();
        coordinator.register_output(policy(
            SignalLossPolicy::HoldLast,
            RecoveryPolicy::ReconcileImmediately,
            0,
        ));

        assert_eq!(
            coordinator
                .evaluate(
                    "output-1",
                    AggregateEvaluation::known(RuleState::Asserted),
                    0,
                )
                .unwrap(),
            CoordinatorAction::None
        );
        assert_eq!(coordinator.desired("output-1").unwrap(), Some(true));
    }

    #[test]
    fn armed_transition_is_deduplicated_until_confirmation() {
        let mut coordinator = OutputCoordinator::new();
        coordinator.register_output(policy(
            SignalLossPolicy::HoldLast,
            RecoveryPolicy::ReconcileImmediately,
            0,
        ));
        coordinator.set_mode(GlobalMode::Armed);
        coordinator.confirm_observed("output-1", false).unwrap();

        let first = coordinator
            .evaluate(
                "output-1",
                AggregateEvaluation::known(RuleState::Asserted),
                10,
            )
            .unwrap();
        let CoordinatorAction::CommandReady(intent) = first else {
            panic!("expected a command");
        };
        assert_eq!(intent.reason, CommandReason::Divergence);
        coordinator.mark_command_written(&intent, 10).unwrap();

        assert_eq!(
            coordinator
                .evaluate(
                    "output-1",
                    AggregateEvaluation::known(RuleState::Asserted),
                    11,
                )
                .unwrap(),
            CoordinatorAction::None
        );
        coordinator.confirm_observed("output-1", true).unwrap();
        assert_eq!(
            coordinator
                .evaluate(
                    "output-1",
                    AggregateEvaluation::known(RuleState::Asserted),
                    12,
                )
                .unwrap(),
            CoordinatorAction::None
        );
    }

    #[test]
    fn mode_change_invalidates_unwritten_intent() {
        let mut coordinator = OutputCoordinator::new();
        coordinator.register_output(policy(
            SignalLossPolicy::Off,
            RecoveryPolicy::ReconcileImmediately,
            0,
        ));
        coordinator.set_mode(GlobalMode::Armed);

        let CoordinatorAction::CommandReady(intent) = coordinator
            .evaluate(
                "output-1",
                AggregateEvaluation::known(RuleState::Asserted),
                0,
            )
            .unwrap()
        else {
            panic!("expected a command");
        };
        coordinator.set_mode(GlobalMode::Disarmed);

        assert!(!coordinator.revalidate_intent(&intent));
    }

    #[test]
    fn manual_recovery_requires_persist_before_loss_command() {
        let mut coordinator = OutputCoordinator::new();
        coordinator.register_output(policy(
            SignalLossPolicy::Off,
            RecoveryPolicy::RequireManualRearm,
            0,
        ));
        coordinator.set_mode(GlobalMode::Armed);
        coordinator.confirm_observed("output-1", true).unwrap();

        let action = coordinator
            .evaluate("output-1", AggregateEvaluation::unknown(true), 5_000)
            .unwrap();
        assert_eq!(
            action,
            CoordinatorAction::PersistRecoveryLatch {
                output_id: "output-1".to_owned(),
                target_after_persist: false,
            }
        );
        assert!(!coordinator.recovery_pending("output-1").unwrap());

        let persisted = coordinator
            .confirm_recovery_latch_persisted("output-1", 5_000)
            .unwrap();
        assert!(matches!(persisted, CoordinatorAction::CommandReady(_)));
        assert!(coordinator.recovery_pending("output-1").unwrap());
    }

    #[test]
    fn override_does_not_clear_recovery_latch() {
        let mut coordinator = OutputCoordinator::new();
        coordinator.register_output(policy(
            SignalLossPolicy::Off,
            RecoveryPolicy::RequireManualRearm,
            0,
        ));
        coordinator.set_mode(GlobalMode::Armed);
        coordinator.confirm_observed("output-1", true).unwrap();
        coordinator
            .evaluate("output-1", AggregateEvaluation::unknown(true), 5_000)
            .unwrap();
        coordinator
            .confirm_recovery_latch_persisted("output-1", 5_000)
            .unwrap();

        coordinator
            .set_override("output-1", ManualOverride::ForceOn)
            .unwrap();
        let action = coordinator
            .evaluate("output-1", AggregateEvaluation::unknown(true), 5_001)
            .unwrap();

        assert_eq!(
            action,
            CoordinatorAction::None,
            "a force-on override must not repeat a state already observed as on"
        );
        assert!(coordinator.recovery_pending("output-1").unwrap());

        coordinator
            .set_override("output-1", ManualOverride::ForceOff)
            .unwrap();
        let action = coordinator
            .evaluate("output-1", AggregateEvaluation::unknown(true), 5_002)
            .unwrap();
        assert!(matches!(action, CoordinatorAction::CommandReady(_)));
        assert!(coordinator.recovery_pending("output-1").unwrap());
    }

    #[test]
    fn dwell_coalesces_to_latest_target() {
        let mut coordinator = OutputCoordinator::new();
        coordinator.register_output(policy(
            SignalLossPolicy::Off,
            RecoveryPolicy::ReconcileImmediately,
            100,
        ));
        coordinator.set_mode(GlobalMode::Armed);
        coordinator.confirm_observed("output-1", false).unwrap();

        let CoordinatorAction::CommandReady(on_intent) = coordinator
            .evaluate(
                "output-1",
                AggregateEvaluation::known(RuleState::Asserted),
                0,
            )
            .unwrap()
        else {
            panic!("expected on command");
        };
        coordinator.mark_command_written(&on_intent, 0).unwrap();
        coordinator.confirm_observed("output-1", true).unwrap();

        assert_eq!(
            coordinator
                .evaluate(
                    "output-1",
                    AggregateEvaluation::known(RuleState::Deasserted),
                    20,
                )
                .unwrap(),
            CoordinatorAction::None
        );
        assert_eq!(
            coordinator.poll_ready("output-1", 99).unwrap(),
            CoordinatorAction::None
        );
        assert!(matches!(
            coordinator.poll_ready("output-1", 100).unwrap(),
            CoordinatorAction::CommandReady(_)
        ));
    }
}
