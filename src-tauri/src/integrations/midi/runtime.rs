use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
    time::Instant,
};

use midir::{Ignore, MidiInput, MidiInputConnection};
use serde::Serialize;

use crate::engine::automation_runtime::AutomationInput;

use super::{
    learn::{MidiLearnCandidate, MidiLearnMachine, MidiLearnSnapshot, MidiPortIdentity},
    protocol::{MidiEvent, parse_midi_message},
};

const RECENT_MESSAGE_LIMIT: usize = 50;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MidiPortDescriptor {
    pub id: String,
    pub name: String,
    pub duplicate_name: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MidiMonitorEvent {
    pub event: MidiEvent,
    pub received_ago_ms: u64,
    pub captured_by_learn: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MidiRuntimeSnapshot {
    pub connection_status: String,
    pub selected_port: Option<MidiPortIdentity>,
    pub learn: MidiLearnSnapshot,
    pub recent_messages: Vec<MidiMonitorEvent>,
    pub ignored_messages: u64,
    pub forwarded_messages: u64,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone)]
struct StoredEvent {
    event: MidiEvent,
    received_at_ms: u64,
    captured_by_learn: bool,
}

#[derive(Debug, Default)]
struct MidiRuntimeState {
    connection_status: String,
    selected_port: Option<MidiPortIdentity>,
    learn: MidiLearnMachine,
    recent_messages: VecDeque<StoredEvent>,
    ignored_messages: u64,
    forwarded_messages: u64,
    last_error: Option<String>,
}

pub struct MidiService {
    state: Arc<Mutex<MidiRuntimeState>>,
    connection: Mutex<Option<MidiInputConnection<()>>>,
    started_at: Instant,
    automation_tx: Option<tokio::sync::mpsc::UnboundedSender<AutomationInput>>,
}

impl std::fmt::Debug for MidiService {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("MidiService")
            .finish_non_exhaustive()
    }
}

impl Default for MidiService {
    fn default() -> Self {
        Self {
            state: Arc::new(Mutex::new(MidiRuntimeState {
                connection_status: "disconnected".to_owned(),
                ..MidiRuntimeState::default()
            })),
            connection: Mutex::new(None),
            started_at: Instant::now(),
            automation_tx: None,
        }
    }
}

pub fn list_midi_input_ports() -> Result<Vec<MidiPortDescriptor>, String> {
    let input = MidiInput::new("NOVA XD GC Relay Bridge")
        .map_err(|error| format!("não foi possível iniciar o subsistema MIDI: {error}"))?;
    let mut ports = input
        .ports()
        .into_iter()
        .map(|port| {
            let name = input
                .port_name(&port)
                .unwrap_or_else(|_| "Porta MIDI sem nome".to_owned());
            MidiPortDescriptor {
                id: port.id(),
                name,
                duplicate_name: false,
            }
        })
        .collect::<Vec<_>>();
    for index in 0..ports.len() {
        ports[index].duplicate_name = ports.iter().enumerate().any(|(other_index, other)| {
            other_index != index && other.name.eq_ignore_ascii_case(&ports[index].name)
        });
    }
    ports.sort_unstable_by(|left, right| {
        left.name
            .to_ascii_lowercase()
            .cmp(&right.name.to_ascii_lowercase())
            .then_with(|| left.id.cmp(&right.id))
    });
    Ok(ports)
}

impl MidiService {
    pub fn with_automation(
        automation_tx: tokio::sync::mpsc::UnboundedSender<AutomationInput>,
    ) -> Self {
        Self {
            automation_tx: Some(automation_tx),
            ..Self::default()
        }
    }

    pub fn connect(&self, port_id: &str) -> Result<(), String> {
        let mut input = MidiInput::new("NOVA XD GC Relay Bridge")
            .map_err(|error| format!("não foi possível iniciar o subsistema MIDI: {error}"))?;
        input.ignore(Ignore::All);
        let port = input
            .find_port_by_id(port_id)
            .ok_or_else(|| "a porta MIDI selecionada não está disponível".to_owned())?;
        let port_name = input
            .port_name(&port)
            .map_err(|error| format!("não foi possível identificar a porta MIDI: {error}"))?;
        let identity = MidiPortIdentity {
            id: port.id(),
            name: port_name,
        };

        self.disconnect();
        let callback_state = Arc::clone(&self.state);
        let callback_identity = identity.clone();
        let started_at = self.started_at;
        let automation_tx = self.automation_tx.clone();
        let connection = input
            .connect(
                &port,
                "GC Relay Bridge input",
                move |_timestamp, message, _| {
                    let now_ms = started_at.elapsed().as_millis() as u64;
                    handle_message(
                        &callback_state,
                        callback_identity.clone(),
                        message,
                        now_ms,
                        automation_tx.as_ref(),
                    );
                },
                (),
            )
            .map_err(|error| format!("não foi possível abrir a porta MIDI: {error}"))?;

        {
            let mut state = self.state.lock().expect("MIDI state mutex poisoned");
            state.connection_status = "connected".to_owned();
            state.selected_port = Some(identity);
            state.last_error = None;
        }
        *self
            .connection
            .lock()
            .expect("MIDI connection mutex poisoned") = Some(connection);
        Ok(())
    }

    pub fn disconnect(&self) {
        self.connection
            .lock()
            .expect("MIDI connection mutex poisoned")
            .take();
        let mut state = self.state.lock().expect("MIDI state mutex poisoned");
        state.connection_status = "disconnected".to_owned();
        state.selected_port = None;
        state.learn.cancel();
    }

    pub fn arm_learn(&self) -> Result<(), String> {
        let mut state = self.state.lock().expect("MIDI state mutex poisoned");
        if state.connection_status != "connected" || state.selected_port.is_none() {
            return Err("selecione e conecte uma porta MIDI antes do Learn".to_owned());
        }
        state.learn.arm(self.now_ms());
        Ok(())
    }

    pub fn retry_learn(&self) -> Result<(), String> {
        self.state
            .lock()
            .expect("MIDI state mutex poisoned")
            .learn
            .retry(self.now_ms())
            .map_err(|error| error.to_string())
    }

    pub fn cancel_learn(&self) {
        self.state
            .lock()
            .expect("MIDI state mutex poisoned")
            .learn
            .cancel();
    }

    pub fn confirm_learn(&self) -> Result<MidiLearnCandidate, String> {
        self.state
            .lock()
            .expect("MIDI state mutex poisoned")
            .learn
            .confirm(self.now_ms())
            .map_err(|error| error.to_string())
    }

    pub fn snapshot(&self) -> MidiRuntimeSnapshot {
        self.refresh_connection_status();
        let now_ms = self.now_ms();
        let mut state = self.state.lock().expect("MIDI state mutex poisoned");
        MidiRuntimeSnapshot {
            connection_status: state.connection_status.clone(),
            selected_port: state.selected_port.clone(),
            learn: state.learn.snapshot(now_ms),
            recent_messages: state
                .recent_messages
                .iter()
                .rev()
                .map(|message| MidiMonitorEvent {
                    event: message.event.clone(),
                    received_ago_ms: now_ms.saturating_sub(message.received_at_ms),
                    captured_by_learn: message.captured_by_learn,
                })
                .collect(),
            ignored_messages: state.ignored_messages,
            forwarded_messages: state.forwarded_messages,
            last_error: state.last_error.clone(),
        }
    }

    fn refresh_connection_status(&self) {
        let selected_id = self
            .state
            .lock()
            .expect("MIDI state mutex poisoned")
            .selected_port
            .as_ref()
            .map(|port| port.id.clone());
        let Some(selected_id) = selected_id else {
            return;
        };
        let still_present = list_midi_input_ports()
            .map(|ports| ports.iter().any(|port| port.id == selected_id))
            .unwrap_or(false);
        if !still_present {
            self.connection
                .lock()
                .expect("MIDI connection mutex poisoned")
                .take();
            let mut state = self.state.lock().expect("MIDI state mutex poisoned");
            if let (Some(tx), Some(port)) = (&self.automation_tx, &state.selected_port) {
                let _ = tx.send(AutomationInput::MidiPortMissing {
                    port_fingerprint: port.id.clone(),
                });
            }
            state.connection_status = "missing".to_owned();
            state.learn.cancel();
            state.last_error = Some("a porta MIDI foi desconectada".to_owned());
        }
    }

    fn now_ms(&self) -> u64 {
        self.started_at.elapsed().as_millis() as u64
    }
}

fn handle_message(
    state: &Arc<Mutex<MidiRuntimeState>>,
    port: MidiPortIdentity,
    raw_message: &[u8],
    now_ms: u64,
    automation_tx: Option<&tokio::sync::mpsc::UnboundedSender<AutomationInput>>,
) {
    let Ok(event) = parse_midi_message(raw_message) else {
        let mut state = state.lock().expect("MIDI state mutex poisoned");
        state.ignored_messages = state.ignored_messages.saturating_add(1);
        return;
    };
    let mut state = state.lock().expect("MIDI state mutex poisoned");
    let dispatch = state.learn.ingest(port.clone(), event.clone(), now_ms);
    if dispatch.forward_to_rules {
        state.forwarded_messages = state.forwarded_messages.saturating_add(1);
        if let Some(tx) = automation_tx {
            let _ = tx.send(AutomationInput::Midi {
                port_fingerprint: port.id.clone(),
                event: event.clone(),
            });
        }
    }
    state.recent_messages.push_back(StoredEvent {
        event,
        received_at_ms: now_ms,
        captured_by_learn: dispatch.captured,
    });
    while state.recent_messages.len() > RECENT_MESSAGE_LIMIT {
        state.recent_messages.pop_front();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};

    use super::{MidiRuntimeState, handle_message, list_midi_input_ports};
    use crate::integrations::midi::learn::MidiPortIdentity;

    fn port() -> MidiPortIdentity {
        MidiPortIdentity {
            id: "mock".to_owned(),
            name: "Mock MIDI".to_owned(),
        }
    }

    #[test]
    fn runtime_suppresses_learn_event_and_ignores_clock() {
        let state = Arc::new(Mutex::new(MidiRuntimeState::default()));
        state.lock().unwrap().learn.arm(0);
        handle_message(&state, port(), &[0xf8], 1, None);
        handle_message(&state, port(), &[0xb0, 21, 64], 2, None);

        let state = state.lock().unwrap();
        assert_eq!(state.ignored_messages, 1);
        assert_eq!(state.forwarded_messages, 0);
        assert!(state.recent_messages[0].captured_by_learn);
    }

    #[test]
    fn native_port_enumeration_does_not_require_a_connected_device() {
        assert!(list_midi_input_ports().is_ok());
    }
}
