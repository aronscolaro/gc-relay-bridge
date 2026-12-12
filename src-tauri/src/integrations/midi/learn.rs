use serde::Serialize;
use thiserror::Error;

use super::protocol::MidiEvent;

pub const MIDI_LEARN_DURATION_MS: u64 = 15_000;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MidiPortIdentity {
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MidiLearnCandidate {
    pub port: MidiPortIdentity,
    pub event: MidiEvent,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MidiLearnSnapshot {
    pub phase: String,
    pub remaining_ms: u64,
    pub candidate: Option<MidiLearnCandidate>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MidiLearnDispatch {
    pub forward_to_rules: bool,
    pub captured: bool,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum MidiLearnError {
    #[error("inicie o MIDI Learn antes de tentar novamente")]
    NotArmed,
    #[error("nenhum candidato MIDI aguarda confirmação")]
    NoCandidate,
}

#[derive(Debug, Clone)]
enum LearnState {
    Idle,
    Armed {
        deadline_ms: u64,
        candidate: Option<MidiLearnCandidate>,
    },
    TimedOut,
}

#[derive(Debug, Clone)]
pub struct MidiLearnMachine {
    state: LearnState,
}

impl Default for MidiLearnMachine {
    fn default() -> Self {
        Self {
            state: LearnState::Idle,
        }
    }
}

impl MidiLearnMachine {
    pub fn arm(&mut self, now_ms: u64) {
        self.state = LearnState::Armed {
            deadline_ms: now_ms.saturating_add(MIDI_LEARN_DURATION_MS),
            candidate: None,
        };
    }

    pub fn cancel(&mut self) {
        self.state = LearnState::Idle;
    }

    pub fn ingest(
        &mut self,
        port: MidiPortIdentity,
        event: MidiEvent,
        now_ms: u64,
    ) -> MidiLearnDispatch {
        self.expire(now_ms);
        let LearnState::Armed {
            candidate,
            deadline_ms: _,
        } = &mut self.state
        else {
            return MidiLearnDispatch {
                forward_to_rules: true,
                captured: false,
            };
        };
        if candidate.is_some() || !event.learn_eligible {
            return MidiLearnDispatch {
                forward_to_rules: true,
                captured: false,
            };
        }

        *candidate = Some(MidiLearnCandidate { port, event });
        MidiLearnDispatch {
            forward_to_rules: false,
            captured: true,
        }
    }

    pub fn confirm(&mut self, now_ms: u64) -> Result<MidiLearnCandidate, MidiLearnError> {
        self.expire(now_ms);
        let LearnState::Armed {
            candidate: Some(candidate),
            ..
        } = &self.state
        else {
            return Err(MidiLearnError::NoCandidate);
        };
        let candidate = candidate.clone();
        self.state = LearnState::Idle;
        Ok(candidate)
    }

    pub fn retry(&mut self, now_ms: u64) -> Result<(), MidiLearnError> {
        match self.state {
            LearnState::Armed { .. } | LearnState::TimedOut => {
                self.arm(now_ms);
                Ok(())
            }
            LearnState::Idle => Err(MidiLearnError::NotArmed),
        }
    }

    pub fn snapshot(&mut self, now_ms: u64) -> MidiLearnSnapshot {
        self.expire(now_ms);
        match &self.state {
            LearnState::Idle => MidiLearnSnapshot {
                phase: "idle".to_owned(),
                remaining_ms: 0,
                candidate: None,
            },
            LearnState::Armed {
                deadline_ms,
                candidate,
            } => MidiLearnSnapshot {
                phase: if candidate.is_some() {
                    "candidate".to_owned()
                } else {
                    "armed".to_owned()
                },
                remaining_ms: deadline_ms.saturating_sub(now_ms),
                candidate: candidate.clone(),
            },
            LearnState::TimedOut => MidiLearnSnapshot {
                phase: "timedOut".to_owned(),
                remaining_ms: 0,
                candidate: None,
            },
        }
    }

    fn expire(&mut self, now_ms: u64) {
        if matches!(
            self.state,
            LearnState::Armed {
                deadline_ms,
                ..
            } if now_ms >= deadline_ms
        ) {
            self.state = LearnState::TimedOut;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{MIDI_LEARN_DURATION_MS, MidiLearnMachine, MidiPortIdentity};
    use crate::integrations::midi::protocol::{MidiEvent, MidiMessageKind, parse_midi_message};

    fn port() -> MidiPortIdentity {
        MidiPortIdentity {
            id: "opaque-id".to_owned(),
            name: "Controller".to_owned(),
        }
    }

    fn event() -> MidiEvent {
        parse_midi_message(&[0xb0, 21, 64]).unwrap()
    }

    #[test]
    fn captures_first_eligible_message_and_suppresses_only_captured_event() {
        let mut learn = MidiLearnMachine::default();
        learn.arm(100);
        let first = learn.ingest(port(), event(), 101);
        assert!(first.captured);
        assert!(!first.forward_to_rules);

        let second = learn.ingest(port(), event(), 102);
        assert!(!second.captured);
        assert!(second.forward_to_rules);

        let confirmed = learn.confirm(103).unwrap();
        assert_eq!(confirmed.event.kind, MidiMessageKind::ControlChange);
        assert_eq!(confirmed.event.number, 21);
        assert_eq!(learn.snapshot(104).phase, "idle");
    }

    #[test]
    fn release_noise_and_realtime_cannot_become_candidate() {
        let mut learn = MidiLearnMachine::default();
        learn.arm(0);
        let note_off = parse_midi_message(&[0x90, 60, 0]).unwrap();
        let dispatch = learn.ingest(port(), note_off, 1);
        assert!(!dispatch.captured);
        assert!(dispatch.forward_to_rules);
        assert!(learn.snapshot(1).candidate.is_none());
    }

    #[test]
    fn timeout_is_exact_and_retry_rearms_full_window() {
        let mut learn = MidiLearnMachine::default();
        learn.arm(10);
        assert_eq!(
            learn.snapshot(10 + MIDI_LEARN_DURATION_MS - 1).phase,
            "armed"
        );
        assert_eq!(
            learn.snapshot(10 + MIDI_LEARN_DURATION_MS).phase,
            "timedOut"
        );
        learn.retry(20_000).unwrap();
        assert_eq!(learn.snapshot(20_000).remaining_ms, MIDI_LEARN_DURATION_MS);
    }
}
