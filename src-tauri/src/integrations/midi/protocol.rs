use serde::Serialize;

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum MidiMessageKind {
    ControlChange,
    NoteOn,
    NoteOff,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct MidiEvent {
    pub kind: MidiMessageKind,
    pub channel: u8,
    pub number: u8,
    pub value: u8,
    pub active: bool,
    pub learn_eligible: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MidiIgnoredReason {
    Empty,
    Malformed,
    SystemExclusive,
    RealtimeOrTransport,
    ChannelMode,
    Unsupported,
}

pub fn parse_midi_message(message: &[u8]) -> Result<MidiEvent, MidiIgnoredReason> {
    let Some(status) = message.first().copied() else {
        return Err(MidiIgnoredReason::Empty);
    };
    if status < 0x80 {
        return Err(MidiIgnoredReason::Malformed);
    }
    if status == 0xf0 || status == 0xf7 {
        return Err(MidiIgnoredReason::SystemExclusive);
    }
    if status >= 0xf8 || matches!(status, 0xf1..=0xf6) {
        return Err(MidiIgnoredReason::RealtimeOrTransport);
    }
    if message.len() < 3 || message[1] >= 0x80 || message[2] >= 0x80 {
        return Err(MidiIgnoredReason::Malformed);
    }

    let channel = (status & 0x0f) + 1;
    let number = message[1];
    let value = message[2];
    match status & 0xf0 {
        0xb0 if number <= 119 => Ok(MidiEvent {
            kind: MidiMessageKind::ControlChange,
            channel,
            number,
            value,
            active: value >= 64,
            learn_eligible: true,
        }),
        0xb0 => Err(MidiIgnoredReason::ChannelMode),
        0x90 if value > 0 => Ok(MidiEvent {
            kind: MidiMessageKind::NoteOn,
            channel,
            number,
            value,
            active: true,
            learn_eligible: true,
        }),
        0x90 => Ok(MidiEvent {
            kind: MidiMessageKind::NoteOff,
            channel,
            number,
            value: 0,
            active: false,
            learn_eligible: false,
        }),
        0x80 => Ok(MidiEvent {
            kind: MidiMessageKind::NoteOff,
            channel,
            number,
            value,
            active: false,
            learn_eligible: false,
        }),
        _ => Err(MidiIgnoredReason::Unsupported),
    }
}

#[cfg(test)]
mod tests {
    use super::{MidiEvent, MidiIgnoredReason, MidiMessageKind, parse_midi_message};

    #[test]
    fn parses_cc_and_threshold_at_63_64() {
        assert_eq!(
            parse_midi_message(&[0xb0, 21, 63]).unwrap(),
            MidiEvent {
                kind: MidiMessageKind::ControlChange,
                channel: 1,
                number: 21,
                value: 63,
                active: false,
                learn_eligible: true,
            }
        );
        assert!(parse_midi_message(&[0xbf, 21, 64]).unwrap().active);
        assert_eq!(parse_midi_message(&[0xbf, 21, 64]).unwrap().channel, 16);
    }

    #[test]
    fn note_on_zero_is_note_off_and_only_positive_note_on_can_be_learned() {
        let off = parse_midi_message(&[0x90, 60, 0]).unwrap();
        assert_eq!(off.kind, MidiMessageKind::NoteOff);
        assert!(!off.active);
        assert!(!off.learn_eligible);

        let on = parse_midi_message(&[0x9f, 60, 1]).unwrap();
        assert_eq!(on.kind, MidiMessageKind::NoteOn);
        assert!(on.active);
        assert!(on.learn_eligible);

        let explicit_off = parse_midi_message(&[0x80, 60, 127]).unwrap();
        assert_eq!(explicit_off.kind, MidiMessageKind::NoteOff);
        assert_eq!(explicit_off.value, 127);
        assert!(!explicit_off.learn_eligible);
    }

    #[test]
    fn ignores_noise_channel_mode_unsupported_and_malformed_messages() {
        assert_eq!(
            parse_midi_message(&[0xf8]),
            Err(MidiIgnoredReason::RealtimeOrTransport)
        );
        assert_eq!(
            parse_midi_message(&[0xfe]),
            Err(MidiIgnoredReason::RealtimeOrTransport)
        );
        assert_eq!(
            parse_midi_message(&[0xfa]),
            Err(MidiIgnoredReason::RealtimeOrTransport)
        );
        assert_eq!(
            parse_midi_message(&[0xf0, 1, 2, 0xf7]),
            Err(MidiIgnoredReason::SystemExclusive)
        );
        assert_eq!(
            parse_midi_message(&[0xb0, 120, 0]),
            Err(MidiIgnoredReason::ChannelMode)
        );
        assert_eq!(
            parse_midi_message(&[0xc0, 5]),
            Err(MidiIgnoredReason::Malformed)
        );
        assert_eq!(
            parse_midi_message(&[0xb0, 5, 200]),
            Err(MidiIgnoredReason::Malformed)
        );
    }
}
