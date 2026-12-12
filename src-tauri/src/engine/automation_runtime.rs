use std::{
    collections::{HashMap, HashSet, VecDeque},
    net::SocketAddr,
    sync::{
        Arc, Mutex, RwLock,
        atomic::{AtomicU8, AtomicU64, Ordering},
    },
    time::Instant,
};

use serde::Serialize;
use tokio::{
    net::lookup_host,
    sync::mpsc,
    time::{Duration, interval},
};

use crate::{
    config::{AppConfig, repository::ConfigRepository},
    domain::{ActivityEntry, ActivityLevel, GlobalMode},
    engine::{
        automation_core::{AutomationCore, OutputCoreSnapshot},
        output_coordinator::{CommandIntent, CoordinatorAction, ManualOverride},
    },
    integrations::{
        artnet::protocol::{ArtDmxPacket, SourceKey},
        global_cache::{
            protocol::ConnectorAddress,
            session::{
                GlobalCacheSession, GlobalCacheSessionConfig, GlobalCacheSessionHandle,
                GlobalCacheSessionStatus,
            },
        },
        midi::protocol::MidiEvent,
    },
    safety::SafetyState,
};

const ACTIVITY_LIMIT: usize = 100;

#[derive(Debug, Clone)]
pub enum AutomationInput {
    ArtNet {
        interface_id: String,
        source: SourceKey,
        packet: ArtDmxPacket,
    },
    Midi {
        port_fingerprint: String,
        event: MidiEvent,
    },
    MidiPortMissing {
        port_fingerprint: String,
    },
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutomationMetrics {
    pub artnet_frames: u64,
    pub midi_events: u64,
    pub commands_requested: u64,
    pub commands_confirmed: u64,
    pub command_errors: u64,
    pub stale_commands_suppressed: u64,
}

#[derive(Debug, Clone, Default)]
pub struct AutomationRuntimeSnapshot {
    pub outputs: Vec<OutputCoreSnapshot>,
    pub device_statuses: HashMap<String, GlobalCacheSessionStatus>,
    pub device_relays: HashMap<String, Vec<(u16, u16, bool)>>,
    pub metrics: AutomationMetrics,
    pub activity: Vec<ActivityEntry>,
}

#[derive(Clone)]
pub struct AutomationHandle {
    tx: mpsc::UnboundedSender<RuntimeMessage>,
    snapshot: Arc<RwLock<AutomationRuntimeSnapshot>>,
    safety: Arc<Mutex<SafetyState>>,
    permit_epoch: Arc<AtomicU64>,
    mode: Arc<AtomicU8>,
}

impl std::fmt::Debug for AutomationHandle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("AutomationHandle")
            .finish_non_exhaustive()
    }
}

impl AutomationHandle {
    pub fn start(
        config: AppConfig,
        safety: SafetyState,
        repository: ConfigRepository,
        mode: GlobalMode,
    ) -> Result<Self, String> {
        let core = AutomationCore::new(&config, &safety, mode)?;
        let (tx, rx) = mpsc::unbounded_channel();
        let snapshot = Arc::new(RwLock::new(AutomationRuntimeSnapshot::default()));
        let safety = Arc::new(Mutex::new(safety));
        let permit_epoch = Arc::new(AtomicU64::new(0));
        let mode_atomic = Arc::new(AtomicU8::new(mode_code(mode)));
        let actor = RuntimeActor {
            core,
            config,
            repository,
            safety: Arc::clone(&safety),
            snapshot: Arc::clone(&snapshot),
            permit_epoch: Arc::clone(&permit_epoch),
            mode: Arc::clone(&mode_atomic),
            sessions: HashMap::new(),
            device_relays: HashMap::new(),
            metrics: AutomationMetrics::default(),
            activity: VecDeque::new(),
            started_at: Instant::now(),
        };
        let actor_tx = tx.clone();
        tauri::async_runtime::spawn(actor.run(rx, actor_tx));
        Ok(Self {
            tx,
            snapshot,
            safety,
            permit_epoch,
            mode: mode_atomic,
        })
    }

    pub fn input_sender(&self) -> mpsc::UnboundedSender<AutomationInput> {
        let runtime_tx = self.tx.clone();
        let (input_tx, mut input_rx) = mpsc::unbounded_channel();
        tauri::async_runtime::spawn(async move {
            while let Some(input) = input_rx.recv().await {
                if runtime_tx.send(RuntimeMessage::Input(input)).is_err() {
                    return;
                }
            }
        });
        input_tx
    }

    pub fn update_configuration(&self, config: AppConfig) {
        self.permit_epoch.fetch_add(1, Ordering::SeqCst);
        let _ = self.tx.send(RuntimeMessage::Configure(config));
    }

    pub fn set_mode(&self, mode: GlobalMode) {
        self.mode.store(mode_code(mode), Ordering::SeqCst);
        self.permit_epoch.fetch_add(1, Ordering::SeqCst);
        let _ = self.tx.send(RuntimeMessage::SetMode(mode));
    }

    pub fn snapshot(&self) -> AutomationRuntimeSnapshot {
        self.snapshot
            .read()
            .expect("automation snapshot lock poisoned")
            .clone()
    }

    pub fn safety_snapshot(&self) -> SafetyState {
        self.safety
            .lock()
            .expect("automation safety lock poisoned")
            .clone()
    }

    pub fn replace_safety(&self, safety: SafetyState) {
        *self.safety.lock().expect("automation safety lock poisoned") = safety;
    }

    pub async fn set_override(
        &self,
        output_id: String,
        manual_override: ManualOverride,
    ) -> Result<(), String> {
        let (response, receive) = tokio::sync::oneshot::channel();
        self.tx
            .send(RuntimeMessage::SetOverride {
                output_id,
                manual_override,
                response,
            })
            .map_err(|_| "automation engine is unavailable".to_owned())?;
        receive
            .await
            .map_err(|_| "automation engine is unavailable".to_owned())?
    }

    pub async fn acknowledge_recovery(&self, output_id: String) -> Result<(), String> {
        let (response, receive) = tokio::sync::oneshot::channel();
        self.tx
            .send(RuntimeMessage::AcknowledgeRecovery {
                output_id,
                response,
            })
            .map_err(|_| "automation engine is unavailable".to_owned())?;
        receive
            .await
            .map_err(|_| "automation engine is unavailable".to_owned())?
    }

    pub async fn commissioning_set_state(
        &self,
        output_id: String,
        target: bool,
    ) -> Result<bool, String> {
        let (response, receive) = tokio::sync::oneshot::channel();
        self.tx
            .send(RuntimeMessage::CommissioningSetState {
                output_id,
                target,
                response,
            })
            .map_err(|_| "automation engine is unavailable".to_owned())?;
        receive
            .await
            .map_err(|_| "automation engine is unavailable".to_owned())?
    }
}

enum RuntimeMessage {
    Configure(AppConfig),
    SetMode(GlobalMode),
    SetOverride {
        output_id: String,
        manual_override: ManualOverride,
        response: tokio::sync::oneshot::Sender<Result<(), String>>,
    },
    AcknowledgeRecovery {
        output_id: String,
        response: tokio::sync::oneshot::Sender<Result<(), String>>,
    },
    CommissioningSetState {
        output_id: String,
        target: bool,
        response: tokio::sync::oneshot::Sender<Result<bool, String>>,
    },
    CommissioningFinished {
        output_id: String,
        device_id: String,
        module: u16,
        port: u16,
        result: Result<bool, String>,
        response: tokio::sync::oneshot::Sender<Result<bool, String>>,
    },
    Input(AutomationInput),
    EndpointResolved {
        permit_epoch: u64,
        device_id: String,
        result: Result<SocketAddr, String>,
    },
    Inspection {
        device_id: String,
        relays: Result<Vec<(u16, u16, bool)>, String>,
    },
    Observed {
        output_id: String,
        result: Result<bool, String>,
    },
    CommandFinished {
        output_id: String,
        result: CommandResult,
    },
}

enum CommandResult {
    Confirmed(bool),
    SkippedStale,
    Failed(String),
}

struct ManagedSession {
    session: GlobalCacheSession,
    handle: GlobalCacheSessionHandle,
    last_status: GlobalCacheSessionStatus,
}

struct RuntimeActor {
    core: AutomationCore,
    config: AppConfig,
    repository: ConfigRepository,
    safety: Arc<Mutex<SafetyState>>,
    snapshot: Arc<RwLock<AutomationRuntimeSnapshot>>,
    permit_epoch: Arc<AtomicU64>,
    mode: Arc<AtomicU8>,
    sessions: HashMap<String, ManagedSession>,
    device_relays: HashMap<String, Vec<(u16, u16, bool)>>,
    metrics: AutomationMetrics,
    activity: VecDeque<ActivityEntry>,
    started_at: Instant,
}

impl RuntimeActor {
    async fn run(
        mut self,
        mut rx: mpsc::UnboundedReceiver<RuntimeMessage>,
        tx: mpsc::UnboundedSender<RuntimeMessage>,
    ) {
        self.resolve_configured_devices(&tx);
        self.publish();
        let mut ticker = interval(Duration::from_millis(50));
        loop {
            tokio::select! {
                _ = ticker.tick() => {
                    self.poll_session_statuses(&tx);
                    let actions = self.core.tick(self.now_ms()).unwrap_or_default();
                    self.process_actions(actions, &tx);
                    self.publish();
                }
                message = rx.recv() => {
                    let Some(message) = message else {
                        self.stop_sessions();
                        return;
                    };
                    self.handle_message(message, &tx);
                    self.publish();
                }
            }
        }
    }

    fn handle_message(
        &mut self,
        message: RuntimeMessage,
        tx: &mpsc::UnboundedSender<RuntimeMessage>,
    ) {
        match message {
            RuntimeMessage::Configure(config) => {
                self.stop_sessions();
                self.device_relays.clear();
                let safety = self
                    .safety
                    .lock()
                    .expect("automation safety lock poisoned")
                    .clone();
                match AutomationCore::new(
                    &config,
                    &safety,
                    mode_from_code(self.mode.load(Ordering::SeqCst)),
                ) {
                    Ok(core) => {
                        self.core = core;
                        self.config = config;
                        self.activity(
                            ActivityLevel::Info,
                            "System",
                            "Configuration applied to the engine",
                        );
                        self.resolve_configured_devices(tx);
                    }
                    Err(error) => self.activity(ActivityLevel::Error, "System", &error),
                }
            }
            RuntimeMessage::SetMode(mode) => {
                self.core.set_mode(mode);
                self.activity(
                    ActivityLevel::Info,
                    "System",
                    &format!("Mode changed to {mode:?}"),
                );
            }
            RuntimeMessage::SetOverride {
                output_id,
                manual_override,
                response,
            } => {
                let result = self
                    .core
                    .set_override(&output_id, manual_override, self.now_ms())
                    .map_err(|error| error.to_string());
                match result {
                    Ok(action) => {
                        self.process_actions(vec![action], tx);
                        let _ = response.send(Ok(()));
                    }
                    Err(error) => {
                        let _ = response.send(Err(error));
                    }
                }
            }
            RuntimeMessage::AcknowledgeRecovery {
                output_id,
                response,
            } => {
                let result = if self.core.aggregate(&output_id) == crate::domain::RuleState::Unknown
                {
                    Err("recovery can only be acknowledged when the rule state is known".to_owned())
                } else {
                    let persist = {
                        let mut safety =
                            self.safety.lock().expect("automation safety lock poisoned");
                        safety.acknowledge(&output_id);
                        self.repository
                            .save_safety(&safety)
                            .map_err(|error| error.to_string())
                    };
                    persist.and_then(|()| {
                        self.core
                            .acknowledge_recovery(&output_id, self.now_ms())
                            .map_err(|error| error.to_string())
                            .map(|action| self.process_actions(vec![action], tx))
                    })
                };
                let _ = response.send(result.map(|_| ()));
            }
            RuntimeMessage::CommissioningSetState {
                output_id,
                target,
                response,
            } => {
                if mode_from_code(self.mode.load(Ordering::SeqCst)) != GlobalMode::Commissioning {
                    let _ =
                        response.send(Err("manual testing requires COMMISSIONING mode".to_owned()));
                    return;
                }
                let Some(output) = self.core.output(&output_id).cloned() else {
                    let _ = response.send(Err("configured output not found".to_owned()));
                    return;
                };
                if !output.enabled {
                    let _ = response.send(Err("output is disabled".to_owned()));
                    return;
                }
                let Some(session) = self.sessions.get(&output.device_id) else {
                    let _ = response.send(Err("Global Caché has no active session".to_owned()));
                    return;
                };
                if !matches!(session.last_status, GlobalCacheSessionStatus::Ready { .. }) {
                    let _ = response.send(Err(
                        "Global Caché must be online with validated capabilities".to_owned(),
                    ));
                    return;
                }
                let Ok(connector) = ConnectorAddress::new(output.module, output.port) else {
                    let _ = response.send(Err("invalid relay address".to_owned()));
                    return;
                };
                let permit_epoch = self.permit_epoch.load(Ordering::SeqCst);
                let shared_permit = Arc::clone(&self.permit_epoch);
                let shared_mode = Arc::clone(&self.mode);
                let handle = session.handle.clone();
                let tx = tx.clone();
                self.metrics.commands_requested = self.metrics.commands_requested.saturating_add(1);
                tauri::async_runtime::spawn(async move {
                    let result = if shared_permit.load(Ordering::SeqCst) != permit_epoch
                        || mode_from_code(shared_mode.load(Ordering::SeqCst))
                            != GlobalMode::Commissioning
                    {
                        Err("test canceled because the operating mode changed".to_owned())
                    } else {
                        handle
                            .set_state(connector, target)
                            .await
                            .map_err(|error| error.to_string())
                    };
                    let _ = tx.send(RuntimeMessage::CommissioningFinished {
                        output_id,
                        device_id: output.device_id,
                        module: output.module,
                        port: output.port,
                        result,
                        response,
                    });
                });
            }
            RuntimeMessage::CommissioningFinished {
                output_id,
                device_id,
                module,
                port,
                result,
                response,
            } => match result {
                Ok(observed) => {
                    self.metrics.commands_confirmed =
                        self.metrics.commands_confirmed.saturating_add(1);
                    let _ = self
                        .core
                        .confirm_observed(&output_id, observed, self.now_ms());
                    self.update_device_relay_state(&device_id, module, port, observed);
                    self.activity(
                        ActivityLevel::Info,
                        &output_id,
                        if observed {
                            "Teste manual confirmado: On"
                        } else {
                            "Teste manual confirmado: Off"
                        },
                    );
                    let _ = response.send(Ok(observed));
                }
                Err(error) => {
                    self.metrics.command_errors = self.metrics.command_errors.saturating_add(1);
                    self.activity(ActivityLevel::Error, &output_id, &error);
                    let _ = response.send(Err(error));
                }
            },
            RuntimeMessage::Input(input) => {
                let now_ms = self.now_ms();
                let actions = match input {
                    AutomationInput::ArtNet {
                        interface_id,
                        source,
                        packet,
                    } => {
                        self.metrics.artnet_frames = self.metrics.artnet_frames.saturating_add(1);
                        self.core
                            .ingest_artnet(&interface_id, source, &packet, now_ms)
                    }
                    AutomationInput::Midi {
                        port_fingerprint,
                        event,
                    } => {
                        self.metrics.midi_events = self.metrics.midi_events.saturating_add(1);
                        self.core.ingest_midi(&port_fingerprint, &event, now_ms)
                    }
                    AutomationInput::MidiPortMissing { port_fingerprint } => {
                        self.core.mark_midi_port_missing(&port_fingerprint, now_ms)
                    }
                }
                .unwrap_or_default();
                self.process_actions(actions, tx);
            }
            RuntimeMessage::EndpointResolved {
                permit_epoch,
                device_id,
                result,
            } => {
                if permit_epoch != self.permit_epoch.load(Ordering::SeqCst) {
                    return;
                }
                match result {
                    Ok(endpoint) => {
                        let session = GlobalCacheSession::start(
                            endpoint,
                            GlobalCacheSessionConfig::default(),
                        );
                        let handle = session.handle();
                        self.sessions.insert(
                            device_id,
                            ManagedSession {
                                session,
                                handle,
                                last_status: GlobalCacheSessionStatus::Disconnected,
                            },
                        );
                    }
                    Err(error) => {
                        self.activity(ActivityLevel::Error, &device_id, &error);
                    }
                }
            }
            RuntimeMessage::Inspection { device_id, relays } => match relays {
                Ok(relays) => {
                    let connectors = relays
                        .iter()
                        .map(|(module, port, _)| (*module, *port))
                        .collect::<HashSet<_>>();
                    let _ = self
                        .core
                        .set_device_eligibility(&device_id, true, &connectors);
                    self.device_relays.insert(device_id.clone(), relays.clone());
                    for (output_id, module, port) in self.core.outputs_for_device(&device_id) {
                        if let Some((_, _, observed)) =
                            relays.iter().find(|(candidate_module, candidate_port, _)| {
                                *candidate_module == module && *candidate_port == port
                            })
                        {
                            let _ = tx.send(RuntimeMessage::Observed {
                                output_id,
                                result: Ok(*observed),
                            });
                        } else {
                            self.activity(
                                ActivityLevel::Warning,
                                &output_id,
                                &format!(
                                    "Relay {module}:{port} is missing from the validated device capabilities"
                                ),
                            );
                        }
                    }
                }
                Err(error) => self.activity(ActivityLevel::Error, &device_id, &error),
            },
            RuntimeMessage::Observed { output_id, result } => match result {
                Ok(observed) => {
                    let actions = self
                        .core
                        .confirm_observed(&output_id, observed, self.now_ms())
                        .unwrap_or_default();
                    self.process_actions(actions, tx);
                }
                Err(error) => self.activity(ActivityLevel::Warning, &output_id, &error),
            },
            RuntimeMessage::CommandFinished { output_id, result } => match result {
                CommandResult::Confirmed(observed) => {
                    self.metrics.commands_confirmed =
                        self.metrics.commands_confirmed.saturating_add(1);
                    let actions = self
                        .core
                        .confirm_observed(&output_id, observed, self.now_ms())
                        .unwrap_or_default();
                    if let Some(output) = self.core.output(&output_id).cloned() {
                        self.update_device_relay_state(
                            &output.device_id,
                            output.module,
                            output.port,
                            observed,
                        );
                    }
                    self.activity(
                        ActivityLevel::Info,
                        &output_id,
                        if observed {
                            "Confirmed state: On"
                        } else {
                            "Confirmed state: Off"
                        },
                    );
                    self.process_actions(actions, tx);
                }
                CommandResult::SkippedStale => {
                    self.metrics.stale_commands_suppressed =
                        self.metrics.stale_commands_suppressed.saturating_add(1);
                    let _ = self.core.cancel_in_flight(&output_id);
                }
                CommandResult::Failed(error) => {
                    self.metrics.command_errors = self.metrics.command_errors.saturating_add(1);
                    let _ = self.core.cancel_in_flight(&output_id);
                    self.activity(ActivityLevel::Error, &output_id, &error);
                }
            },
        }
    }

    fn process_actions(
        &mut self,
        actions: Vec<CoordinatorAction>,
        tx: &mpsc::UnboundedSender<RuntimeMessage>,
    ) {
        for action in actions {
            match action {
                CoordinatorAction::None => {}
                CoordinatorAction::PersistRecoveryLatch {
                    output_id,
                    target_after_persist: _,
                } => {
                    let save_result = {
                        let mut safety =
                            self.safety.lock().expect("automation safety lock poisoned");
                        safety.mark_recovery_pending(&output_id);
                        self.repository.save_safety(&safety)
                    };
                    match save_result {
                        Ok(()) => {
                            let next = self
                                .core
                                .confirm_recovery_latch_persisted(&output_id, self.now_ms())
                                .unwrap_or(CoordinatorAction::None);
                            self.process_actions(vec![next], tx);
                        }
                        Err(error) => self.activity(
                            ActivityLevel::Error,
                            &output_id,
                            &format!("Could not save the safety latch: {error}"),
                        ),
                    }
                }
                CoordinatorAction::CommandReady(intent) => self.dispatch_command(intent, tx),
            }
        }
    }

    fn dispatch_command(
        &mut self,
        intent: CommandIntent,
        tx: &mpsc::UnboundedSender<RuntimeMessage>,
    ) {
        let Some(output) = self.core.output(&intent.output_id).cloned() else {
            return;
        };
        let Some(session) = self.sessions.get(&output.device_id) else {
            return;
        };
        if !matches!(session.last_status, GlobalCacheSessionStatus::Ready { .. }) {
            return;
        }
        if self
            .core
            .mark_command_written(&intent, self.now_ms())
            .is_err()
        {
            return;
        }
        self.metrics.commands_requested = self.metrics.commands_requested.saturating_add(1);
        let permit_epoch = self.permit_epoch.load(Ordering::SeqCst);
        let shared_permit = Arc::clone(&self.permit_epoch);
        let shared_mode = Arc::clone(&self.mode);
        let handle = session.handle.clone();
        let tx = tx.clone();
        tauri::async_runtime::spawn(async move {
            let result = if shared_permit.load(Ordering::SeqCst) != permit_epoch
                || mode_from_code(shared_mode.load(Ordering::SeqCst)) != GlobalMode::Armed
            {
                CommandResult::SkippedStale
            } else {
                match ConnectorAddress::new(output.module, output.port) {
                    Ok(connector) => match handle.set_state(connector, intent.target).await {
                        Ok(observed) => CommandResult::Confirmed(observed),
                        Err(error) => CommandResult::Failed(error.to_string()),
                    },
                    Err(error) => CommandResult::Failed(error.to_string()),
                }
            };
            let _ = tx.send(RuntimeMessage::CommandFinished {
                output_id: intent.output_id,
                result,
            });
        });
    }

    fn poll_session_statuses(&mut self, tx: &mpsc::UnboundedSender<RuntimeMessage>) {
        let mut ready_transitions = Vec::new();
        let mut disconnected = Vec::new();
        for (device_id, session) in &mut self.sessions {
            let status = session.handle.subscribe_status().borrow().clone();
            if status == session.last_status {
                continue;
            }
            let was_ready = matches!(session.last_status, GlobalCacheSessionStatus::Ready { .. });
            let is_ready = matches!(status, GlobalCacheSessionStatus::Ready { .. });
            session.last_status = status;
            if is_ready && !was_ready {
                ready_transitions.push((device_id.clone(), session.handle.clone()));
            } else if was_ready && !is_ready {
                disconnected.push(device_id.clone());
            }
        }
        for device_id in disconnected {
            let _ = self
                .core
                .set_device_eligibility(&device_id, false, &HashSet::new());
            self.device_relays.remove(&device_id);
        }
        for (device_id, handle) in ready_transitions {
            let tx = tx.clone();
            tauri::async_runtime::spawn(async move {
                let relays = handle
                    .inspect()
                    .await
                    .map(|report| {
                        report
                            .relay_states
                            .into_iter()
                            .map(|(connector, state)| (connector.module, connector.port, state))
                            .collect()
                    })
                    .map_err(|error| error.to_string());
                let _ = tx.send(RuntimeMessage::Inspection { device_id, relays });
            });
        }
    }

    fn resolve_configured_devices(&self, tx: &mpsc::UnboundedSender<RuntimeMessage>) {
        let permit_epoch = self.permit_epoch.load(Ordering::SeqCst);
        for device in self.config.devices.iter().filter(|device| device.enabled) {
            let host = device.host.clone();
            let port = device.port;
            let device_id = device.id.clone();
            let tx = tx.clone();
            tauri::async_runtime::spawn(async move {
                let result = lookup_host((host.as_str(), port))
                    .await
                    .map_err(|error| error.to_string())
                    .and_then(|mut endpoints| {
                        endpoints
                            .find(SocketAddr::is_ipv4)
                            .ok_or_else(|| "endpoint did not resolve to an IPv4 address".to_owned())
                    });
                let _ = tx.send(RuntimeMessage::EndpointResolved {
                    permit_epoch,
                    device_id,
                    result,
                });
            });
        }
    }

    fn stop_sessions(&mut self) {
        for (_, session) in self.sessions.drain() {
            tauri::async_runtime::spawn(session.session.stop());
        }
    }

    fn publish(&self) {
        let device_statuses = self
            .sessions
            .iter()
            .map(|(id, session)| (id.clone(), session.last_status.clone()))
            .collect();
        *self
            .snapshot
            .write()
            .expect("automation snapshot lock poisoned") = AutomationRuntimeSnapshot {
            outputs: self.core.snapshots(),
            device_statuses,
            device_relays: self.device_relays.clone(),
            metrics: self.metrics.clone(),
            activity: self.activity.iter().cloned().rev().collect(),
        };
    }

    fn update_device_relay_state(&mut self, device_id: &str, module: u16, port: u16, state: bool) {
        if let Some(relays) = self.device_relays.get_mut(device_id)
            && let Some((_, _, stored)) =
                relays
                    .iter_mut()
                    .find(|(candidate_module, candidate_port, _)| {
                        *candidate_module == module && *candidate_port == port
                    })
        {
            *stored = state;
        }
    }

    fn activity(&mut self, level: ActivityLevel, source: &str, message: &str) {
        self.activity.push_back(ActivityEntry {
            id: format!("runtime-{}", self.now_ms()),
            time: format!("{} ms", self.now_ms()),
            level,
            source: source.to_owned(),
            message: message.to_owned(),
        });
        while self.activity.len() > ACTIVITY_LIMIT {
            self.activity.pop_front();
        }
    }

    fn now_ms(&self) -> u64 {
        self.started_at.elapsed().as_millis() as u64
    }
}

fn mode_code(mode: GlobalMode) -> u8 {
    match mode {
        GlobalMode::Disarmed => 0,
        GlobalMode::Commissioning => 1,
        GlobalMode::Armed => 2,
    }
}

fn mode_from_code(code: u8) -> GlobalMode {
    match code {
        1 => GlobalMode::Commissioning,
        2 => GlobalMode::Armed,
        _ => GlobalMode::Disarmed,
    }
}

#[cfg(test)]
mod tests {
    use std::{
        net::Ipv4Addr,
        time::{SystemTime, UNIX_EPOCH},
    };

    use tokio::time::{Duration, sleep, timeout};

    use crate::{
        config::{
            AppConfig, ArtNetSourcePolicyConfig, GlobalCacheDeviceConfig, RecoveryPolicy,
            RelayOutputConfig, RuleConfig, SignalLossPolicy, StartupPolicy,
            repository::ConfigRepository,
        },
        domain::GlobalMode,
        engine::automation_runtime::{AutomationHandle, AutomationInput},
        integrations::artnet::protocol::{ArtDmxPacket, SourceKey},
        safety::SafetyState,
        simulators::global_cache::{
            FakeGlobalCacheProfile, FakeGlobalCacheServer, FakeGlobalCacheServerConfig,
        },
    };

    fn temporary_directory() -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "gc-relay-automation-runtime-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    #[tokio::test]
    async fn live_actor_keeps_disarmed_safe_then_drives_validated_fake_relay() {
        let server = FakeGlobalCacheServer::start(
            FakeGlobalCacheProfile::Ip2Cc,
            FakeGlobalCacheServerConfig::default(),
        )
        .await
        .unwrap();
        let config = AppConfig {
            devices: vec![GlobalCacheDeviceConfig {
                id: "gc".to_owned(),
                name: "Fake IP2CC".to_owned(),
                host: server.addr().ip().to_string(),
                port: server.addr().port(),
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
                rules: vec![RuleConfig::ArtNetLevel {
                    id: "rule".to_owned(),
                    enabled: true,
                    interface_id: "lo0@127.0.0.1".to_owned(),
                    port_address: 1,
                    channel_1_based: 1,
                    on_threshold: 128,
                    off_threshold: 127,
                    debounce_ms: 0,
                    source_policy: ArtNetSourcePolicyConfig::AutoLock,
                    startup_policy: StartupPolicy::WaitForFirstEvent,
                }],
            }],
            ..AppConfig::default()
        };
        let repository = ConfigRepository::new(temporary_directory());
        repository.save_config(&config).unwrap();
        repository.save_safety(&SafetyState::default()).unwrap();
        let handle = AutomationHandle::start(
            config,
            SafetyState::default(),
            repository,
            GlobalMode::Disarmed,
        )
        .unwrap();

        timeout(Duration::from_secs(2), async {
            loop {
                if handle
                    .snapshot()
                    .device_statuses
                    .values()
                    .any(|status| {
                        matches!(
                            status,
                            crate::integrations::global_cache::session::GlobalCacheSessionStatus::Ready { .. }
                        )
                    })
                {
                    break;
                }
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("fake Global Cache session did not become ready");

        assert!(
            handle
                .commissioning_set_state("relay".to_owned(), true)
                .await
                .is_err()
        );
        handle.set_mode(GlobalMode::Commissioning);
        assert!(
            handle
                .commissioning_set_state("relay".to_owned(), true)
                .await
                .unwrap()
        );
        assert!(
            !handle
                .commissioning_set_state("relay".to_owned(), false)
                .await
                .unwrap()
        );
        assert_eq!(server.device().lock().await.setstate_count(), 2);
        handle.set_mode(GlobalMode::Disarmed);

        let input = handle.input_sender();
        input
            .send(AutomationInput::ArtNet {
                interface_id: "lo0@127.0.0.1".to_owned(),
                source: SourceKey {
                    remote_ipv4: Ipv4Addr::LOCALHOST,
                    physical: 0,
                    port_address: 1,
                },
                packet: ArtDmxPacket {
                    protocol_version: 14,
                    sequence: 1,
                    physical: 0,
                    port_address: 1,
                    payload: vec![255; 512],
                },
            })
            .unwrap();
        sleep(Duration::from_millis(100)).await;
        assert_eq!(server.device().lock().await.setstate_count(), 2);

        handle.set_mode(GlobalMode::Armed);
        timeout(Duration::from_secs(2), async {
            loop {
                if server.device().lock().await.relay_state(1, 1) == Some(true) {
                    break;
                }
                sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("armed automation did not drive fake relay");
        assert_eq!(server.device().lock().await.setstate_count(), 3);

        handle.set_mode(GlobalMode::Disarmed);
        input
            .send(AutomationInput::ArtNet {
                interface_id: "lo0@127.0.0.1".to_owned(),
                source: SourceKey {
                    remote_ipv4: Ipv4Addr::LOCALHOST,
                    physical: 0,
                    port_address: 1,
                },
                packet: ArtDmxPacket {
                    protocol_version: 14,
                    sequence: 2,
                    physical: 0,
                    port_address: 1,
                    payload: vec![0; 512],
                },
            })
            .unwrap();
        sleep(Duration::from_millis(100)).await;
        assert_eq!(server.device().lock().await.setstate_count(), 3);
        server.stop().await.unwrap();
    }
}
