#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MidiMockMessage {
    ControlChange {
        channel_1_based: u8,
        controller: u8,
        value: u8,
    },
    NoteOn {
        channel_1_based: u8,
        note: u8,
        velocity: u8,
    },
    NoteOff {
        channel_1_based: u8,
        note: u8,
        velocity: u8,
    },
    Clock,
    ActiveSensing,
}

impl MidiMockMessage {
    pub fn to_bytes(self) -> [u8; 3] {
        match self {
            Self::ControlChange {
                channel_1_based,
                controller,
                value,
            } => [0xb0 | channel_nibble(channel_1_based), controller, value],
            Self::NoteOn {
                channel_1_based,
                note,
                velocity,
            } => [0x90 | channel_nibble(channel_1_based), note, velocity],
            Self::NoteOff {
                channel_1_based,
                note,
                velocity,
            } => [0x80 | channel_nibble(channel_1_based), note, velocity],
            Self::Clock => [0xf8, 0, 0],
            Self::ActiveSensing => [0xfe, 0, 0],
        }
    }

    pub fn trigger_value(self) -> Option<u16> {
        match self {
            Self::ControlChange { value, .. } => Some(value.into()),
            Self::NoteOn { velocity, .. } => Some(velocity.into()),
            Self::NoteOff { .. } => Some(0),
            Self::Clock | Self::ActiveSensing => None,
        }
    }
}

fn channel_nibble(channel_1_based: u8) -> u8 {
    channel_1_based.saturating_sub(1).min(15)
}

#[cfg(test)]
mod tests {
    use super::MidiMockMessage;

    #[test]
    fn midi_mock_encodes_cc_note_and_realtime_messages() {
        assert_eq!(
            MidiMockMessage::ControlChange {
                channel_1_based: 1,
                controller: 21,
                value: 64,
            }
            .to_bytes(),
            [0xb0, 21, 64]
        );
        assert_eq!(
            MidiMockMessage::NoteOn {
                channel_1_based: 16,
                note: 60,
                velocity: 0,
            }
            .to_bytes(),
            [0x9f, 60, 0]
        );
        assert_eq!(MidiMockMessage::Clock.to_bytes(), [0xf8, 0, 0]);
        assert_eq!(MidiMockMessage::Clock.trigger_value(), None);
        assert_eq!(
            MidiMockMessage::NoteOn {
                channel_1_based: 1,
                note: 60,
                velocity: 0,
            }
            .trigger_value(),
            Some(0)
        );
        assert_eq!(
            MidiMockMessage::NoteOff {
                channel_1_based: 1,
                note: 60,
                velocity: 127,
            }
            .trigger_value(),
            Some(0)
        );
    }
}
