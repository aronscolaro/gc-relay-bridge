use std::{collections::HashMap, net::Ipv4Addr};

use thiserror::Error;

pub const ARTNET_PORT: u16 = 6_454;
pub const ARTNET_PROTOCOL_VERSION: u16 = 14;
const ARTNET_ID: &[u8; 8] = b"Art-Net\0";
const OP_POLL: u16 = 0x2000;
const OP_DMX: u16 = 0x5000;
const SOURCE_SEQUENCE_RESET_MS: u64 = 5_000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtDmxPacket {
    pub protocol_version: u16,
    pub sequence: u8,
    pub physical: u8,
    pub port_address: u16,
    pub payload: Vec<u8>,
}

impl ArtDmxPacket {
    pub fn channel(&self, channel_1_based: u16) -> Option<u8> {
        channel_1_based
            .checked_sub(1)
            .and_then(|index| self.payload.get(usize::from(index)))
            .copied()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArtPollPacket {
    pub protocol_version: u16,
    pub flags: u8,
    pub diagnostic_priority: u8,
    pub target_top: u16,
    pub target_bottom: u16,
    pub esta_man: u16,
    pub oem_code: u16,
}

impl ArtPollPacket {
    pub fn targeted_mode(&self) -> bool {
        self.flags & 0x20 != 0
    }

    pub fn matches_any_port_address(&self, port_addresses: &[u16]) -> bool {
        !self.targeted_mode()
            || (self.target_bottom <= self.target_top
                && port_addresses
                    .iter()
                    .any(|address| (self.target_bottom..=self.target_top).contains(address)))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArtNetPacket {
    Dmx(ArtDmxPacket),
    Poll(ArtPollPacket),
    Unsupported { opcode: u16 },
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum ArtNetParseError {
    #[error("Art-Net packet is shorter than the common header")]
    ShortHeader,
    #[error("Art-Net signature is invalid")]
    InvalidSignature,
    #[error("Art-Net protocol version {0} is below 14")]
    UnsupportedProtocolVersion(u16),
    #[error("ArtDmx packet is shorter than 18 bytes")]
    ShortDmxHeader,
    #[error("ArtDmx payload length must be even and in 2..=512")]
    InvalidDmxLength,
    #[error("ArtDmx datagram does not contain its declared payload")]
    TruncatedDmxPayload,
    #[error("Art-Net Port-Address uses the reserved high bit")]
    InvalidPortAddress,
}

pub fn parse_packet(datagram: &[u8]) -> Result<ArtNetPacket, ArtNetParseError> {
    if datagram.len() < 10 {
        return Err(ArtNetParseError::ShortHeader);
    }
    if &datagram[..8] != ARTNET_ID {
        return Err(ArtNetParseError::InvalidSignature);
    }
    let opcode = u16::from_le_bytes([datagram[8], datagram[9]]);
    match opcode {
        OP_DMX => parse_artdmx(datagram).map(ArtNetPacket::Dmx),
        OP_POLL => parse_artpoll(datagram).map(ArtNetPacket::Poll),
        _ => Ok(ArtNetPacket::Unsupported { opcode }),
    }
}

pub fn parse_artdmx(datagram: &[u8]) -> Result<ArtDmxPacket, ArtNetParseError> {
    if datagram.len() < 18 {
        return Err(ArtNetParseError::ShortDmxHeader);
    }
    if &datagram[..8] != ARTNET_ID {
        return Err(ArtNetParseError::InvalidSignature);
    }
    let protocol_version = u16::from_be_bytes([datagram[10], datagram[11]]);
    if protocol_version < ARTNET_PROTOCOL_VERSION {
        return Err(ArtNetParseError::UnsupportedProtocolVersion(
            protocol_version,
        ));
    }
    if datagram[15] & 0x80 != 0 {
        return Err(ArtNetParseError::InvalidPortAddress);
    }
    let payload_length = usize::from(u16::from_be_bytes([datagram[16], datagram[17]]));
    if !(2..=512).contains(&payload_length) || payload_length % 2 != 0 {
        return Err(ArtNetParseError::InvalidDmxLength);
    }
    let payload_end = 18_usize.saturating_add(payload_length);
    if datagram.len() < payload_end {
        return Err(ArtNetParseError::TruncatedDmxPayload);
    }
    let port_address = (u16::from(datagram[15]) << 8) | u16::from(datagram[14]);

    Ok(ArtDmxPacket {
        protocol_version,
        sequence: datagram[12],
        physical: datagram[13],
        port_address,
        payload: datagram[18..payload_end].to_vec(),
    })
}

pub fn parse_artpoll(datagram: &[u8]) -> Result<ArtPollPacket, ArtNetParseError> {
    if datagram.len() < 14 {
        return Err(ArtNetParseError::ShortHeader);
    }
    if &datagram[..8] != ARTNET_ID {
        return Err(ArtNetParseError::InvalidSignature);
    }
    let protocol_version = u16::from_be_bytes([datagram[10], datagram[11]]);
    if protocol_version < ARTNET_PROTOCOL_VERSION {
        return Err(ArtNetParseError::UnsupportedProtocolVersion(
            protocol_version,
        ));
    }
    let byte = |index: usize| datagram.get(index).copied().unwrap_or_default();
    Ok(ArtPollPacket {
        protocol_version,
        flags: datagram[12],
        diagnostic_priority: datagram[13],
        target_top: u16::from_be_bytes([byte(14), byte(15)]) & 0x7fff,
        target_bottom: u16::from_be_bytes([byte(16), byte(17)]) & 0x7fff,
        esta_man: u16::from_be_bytes([byte(18), byte(19)]),
        oem_code: u16::from_be_bytes([byte(20), byte(21)]),
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SourceKey {
    pub remote_ipv4: Ipv4Addr,
    pub physical: u8,
    pub port_address: u16,
}

impl SourceKey {
    pub fn from_packet(remote_ipv4: Ipv4Addr, packet: &ArtDmxPacket) -> Self {
        Self {
            remote_ipv4,
            physical: packet.physical,
            port_address: packet.port_address,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SequenceDecision {
    AcceptedDisabled,
    AcceptedBaseline,
    AcceptedInOrder,
    AcceptedGap { missed: u8 },
    Duplicate,
    Old,
}

impl SequenceDecision {
    pub fn accepted(self) -> bool {
        matches!(
            self,
            Self::AcceptedDisabled
                | Self::AcceptedBaseline
                | Self::AcceptedInOrder
                | Self::AcceptedGap { .. }
        )
    }
}

#[derive(Debug, Clone, Copy)]
struct SequenceState {
    last_nonzero: Option<u8>,
    zero_mode: bool,
    last_valid_packet_at_ms: u64,
}

#[derive(Debug, Default)]
pub struct SequenceTracker {
    sources: HashMap<SourceKey, SequenceState>,
}

impl SequenceTracker {
    pub fn observe(&mut self, source: SourceKey, sequence: u8, now_ms: u64) -> SequenceDecision {
        let state = self.sources.entry(source).or_insert(SequenceState {
            last_nonzero: None,
            zero_mode: sequence == 0,
            last_valid_packet_at_ms: now_ms,
        });
        let expired_baseline =
            now_ms.saturating_sub(state.last_valid_packet_at_ms) >= SOURCE_SEQUENCE_RESET_MS;
        state.last_valid_packet_at_ms = now_ms;

        if sequence == 0 {
            state.zero_mode = true;
            state.last_nonzero = None;
            return SequenceDecision::AcceptedDisabled;
        }
        if state.zero_mode || expired_baseline || state.last_nonzero.is_none() {
            state.zero_mode = false;
            state.last_nonzero = Some(sequence);
            return SequenceDecision::AcceptedBaseline;
        }

        let last = state.last_nonzero.expect("checked above");
        let forward_distance = (u16::from(sequence) + 255 - u16::from(last)) % 255;
        match forward_distance {
            0 => SequenceDecision::Duplicate,
            1 => {
                state.last_nonzero = Some(sequence);
                SequenceDecision::AcceptedInOrder
            }
            2..=127 => {
                state.last_nonzero = Some(sequence);
                SequenceDecision::AcceptedGap {
                    missed: (forward_distance - 1) as u8,
                }
            }
            _ => SequenceDecision::Old,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use crate::simulators::artnet::build_artdmx;

    use super::{
        ArtNetPacket, ArtNetParseError, SequenceDecision, SequenceTracker, SourceKey, parse_artdmx,
        parse_artpoll, parse_packet,
    };

    #[test]
    fn parser_accepts_future_version_and_ignores_trailing_bytes() {
        let mut packet = build_artdmx(0x1234, 7, 1, &[10, 20]).unwrap();
        packet[11] = 15;
        packet.extend_from_slice(&[99, 100]);

        let parsed = parse_artdmx(&packet).unwrap();
        assert_eq!(parsed.protocol_version, 15);
        assert_eq!(parsed.port_address, 0x1234);
        assert_eq!(parsed.channel(1), Some(10));
        assert_eq!(parsed.channel(3), None);
        assert_eq!(parsed.payload, vec![10, 20]);
    }

    #[test]
    fn parser_rejects_old_version_odd_short_and_truncated_payloads() {
        let mut old = build_artdmx(1, 0, 1, &[0, 0]).unwrap();
        old[11] = 13;
        assert_eq!(
            parse_artdmx(&old).unwrap_err(),
            ArtNetParseError::UnsupportedProtocolVersion(13)
        );

        let mut odd = build_artdmx(1, 0, 1, &[0, 0]).unwrap();
        odd[17] = 3;
        assert_eq!(
            parse_artdmx(&odd).unwrap_err(),
            ArtNetParseError::InvalidDmxLength
        );

        let mut truncated = build_artdmx(1, 0, 1, &[0, 0, 0, 0]).unwrap();
        truncated.truncate(20);
        assert_eq!(
            parse_artdmx(&truncated).unwrap_err(),
            ArtNetParseError::TruncatedDmxPayload
        );
    }

    #[test]
    fn packet_parser_distinguishes_dmx_poll_and_unknown_opcode() {
        let dmx = build_artdmx(1, 0, 1, &[0, 0]).unwrap();
        assert!(matches!(parse_packet(&dmx).unwrap(), ArtNetPacket::Dmx(_)));

        let poll = [
            b'A', b'r', b't', b'-', b'N', b'e', b't', 0, 0, 0x20, 0, 14, 0, 0,
        ];
        assert!(matches!(
            parse_packet(&poll).unwrap(),
            ArtNetPacket::Poll(_)
        ));

        let mut unknown = poll;
        unknown[8] = 0x34;
        unknown[9] = 0x12;
        assert_eq!(
            parse_packet(&unknown).unwrap(),
            ArtNetPacket::Unsupported { opcode: 0x1234 }
        );
    }

    #[test]
    fn poll_minimum_packet_and_target_range_are_supported() {
        let minimum = [
            b'A', b'r', b't', b'-', b'N', b'e', b't', 0, 0, 0x20, 0, 14, 0, 0,
        ];
        let parsed = parse_artpoll(&minimum).unwrap();
        assert!(!parsed.targeted_mode());
        assert!(parsed.matches_any_port_address(&[0, 1]));

        let extended = [
            b'A', b'r', b't', b'-', b'N', b'e', b't', 0, 0, 0x20, 0, 14, 0x20, 0, 0, 10, 0, 5,
            0x12, 0x34, 0x56, 0x78,
        ];
        let targeted = parse_artpoll(&extended).unwrap();
        assert!(targeted.targeted_mode());
        assert!(targeted.matches_any_port_address(&[5]));
        assert!(targeted.matches_any_port_address(&[10]));
        assert!(!targeted.matches_any_port_address(&[4, 11]));
        assert_eq!(targeted.esta_man, 0x1234);
        assert_eq!(targeted.oem_code, 0x5678);
    }

    #[test]
    fn sequence_algorithm_handles_zero_wrap_gap_duplicates_old_and_reset() {
        let source = SourceKey {
            remote_ipv4: Ipv4Addr::new(192, 0, 2, 50),
            physical: 0,
            port_address: 1,
        };
        let mut tracker = SequenceTracker::default();

        assert_eq!(
            tracker.observe(source, 0, 0),
            SequenceDecision::AcceptedDisabled
        );
        assert_eq!(
            tracker.observe(source, 254, 1),
            SequenceDecision::AcceptedBaseline
        );
        assert_eq!(
            tracker.observe(source, 255, 2),
            SequenceDecision::AcceptedInOrder
        );
        assert_eq!(
            tracker.observe(source, 1, 3),
            SequenceDecision::AcceptedInOrder
        );
        assert_eq!(
            tracker.observe(source, 3, 4),
            SequenceDecision::AcceptedGap { missed: 1 }
        );
        assert_eq!(tracker.observe(source, 3, 5), SequenceDecision::Duplicate);
        assert_eq!(tracker.observe(source, 2, 6), SequenceDecision::Old);
        assert_eq!(
            tracker.observe(source, 200, 5_006),
            SequenceDecision::AcceptedBaseline
        );
    }
}
