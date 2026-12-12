use std::{collections::BTreeSet, net::Ipv4Addr};

use thiserror::Error;

use super::protocol::ARTNET_PORT;

const ARTNET_ID: &[u8; 8] = b"Art-Net\0";
const OP_POLL_REPLY: u16 = 0x2100;
const POLL_REPLY_LENGTH: usize = 239;
const MAX_ANNOUNCED_PORT_ADDRESSES: usize = 255;

#[derive(Debug, Clone)]
pub struct ArtPollReplyConfig {
    pub bind_ipv4: Ipv4Addr,
    pub oem_code: u16,
    pub esta_man: u16,
    pub firmware_version: u16,
    pub mac_address: [u8; 6],
    pub short_name: String,
    pub long_name: String,
    pub node_report_counter: u16,
    pub port_addresses: Vec<u16>,
}

impl ArtPollReplyConfig {
    pub fn nova_xd(
        bind_ipv4: Ipv4Addr,
        oem_code: u16,
        esta_man: u16,
        mac_address: [u8; 6],
        port_addresses: Vec<u16>,
    ) -> Self {
        Self {
            bind_ipv4,
            oem_code,
            esta_man,
            firmware_version: 1,
            mac_address,
            short_name: "GC Relay Bridge".to_owned(),
            long_name: "NOVA XD GC Relay Bridge".to_owned(),
            node_report_counter: 0,
            port_addresses,
        }
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ArtPollReplyError {
    #[error("ArtPollReply requires an official non-zero OEM Code")]
    MissingOemCode,
    #[error("ArtPollReply supports at most 255 unique Port-Addresses")]
    TooManyPortAddresses,
    #[error("Port-Address must be in 0..=32767")]
    InvalidPortAddress,
    #[error("ArtPollReply names must be ASCII")]
    NonAsciiName,
}

pub fn build_artpoll_replies(
    config: &ArtPollReplyConfig,
) -> Result<Vec<Vec<u8>>, ArtPollReplyError> {
    if config.oem_code == 0 {
        return Err(ArtPollReplyError::MissingOemCode);
    }
    if !config.short_name.is_ascii() || !config.long_name.is_ascii() {
        return Err(ArtPollReplyError::NonAsciiName);
    }

    let addresses = config
        .port_addresses
        .iter()
        .copied()
        .collect::<BTreeSet<_>>();
    if addresses.len() > MAX_ANNOUNCED_PORT_ADDRESSES {
        return Err(ArtPollReplyError::TooManyPortAddresses);
    }
    if addresses.iter().any(|address| *address > 0x7fff) {
        return Err(ArtPollReplyError::InvalidPortAddress);
    }

    addresses
        .into_iter()
        .enumerate()
        .map(|(index, port_address)| build_single_reply(config, port_address, (index + 1) as u8))
        .collect()
}

fn build_single_reply(
    config: &ArtPollReplyConfig,
    port_address: u16,
    bind_index: u8,
) -> Result<Vec<u8>, ArtPollReplyError> {
    let mut packet = vec![0_u8; POLL_REPLY_LENGTH];
    packet[0..8].copy_from_slice(ARTNET_ID);
    packet[8..10].copy_from_slice(&OP_POLL_REPLY.to_le_bytes());
    packet[10..14].copy_from_slice(&config.bind_ipv4.octets());
    packet[14..16].copy_from_slice(&ARTNET_PORT.to_le_bytes());
    packet[16..18].copy_from_slice(&config.firmware_version.to_be_bytes());
    packet[18] = ((port_address >> 8) & 0x7f) as u8;
    packet[19] = ((port_address >> 4) & 0x0f) as u8;
    packet[20..22].copy_from_slice(&config.oem_code.to_be_bytes());
    packet[23] = 0xc0;
    let esta_bytes = config.esta_man.to_be_bytes();
    packet[24] = esta_bytes[1];
    packet[25] = esta_bytes[0];
    write_fixed_ascii(&mut packet[26..44], &config.short_name)?;
    write_fixed_ascii(&mut packet[44..108], &config.long_name)?;
    write_fixed_ascii(
        &mut packet[108..172],
        &format!(
            "#0001 [{:04}] Power On Tests successful",
            config.node_report_counter % 10_000
        ),
    )?;
    packet[172] = 0;
    packet[173] = 1;
    packet[174] = 0x80;
    packet[182] = 0x00;
    packet[190] = (port_address & 0x0f) as u8;
    packet[194] = 100;
    packet[200] = 0x00;
    packet[201..207].copy_from_slice(&config.mac_address);
    packet[207..211].copy_from_slice(&config.bind_ipv4.octets());
    packet[211] = bind_index;
    packet[212] = 0x08;
    packet[213] = 0xb0;
    packet[226..228].copy_from_slice(&44_u16.to_be_bytes());
    packet[228] = 4;
    Ok(packet)
}

fn write_fixed_ascii(destination: &mut [u8], value: &str) -> Result<(), ArtPollReplyError> {
    if !value.is_ascii() {
        return Err(ArtPollReplyError::NonAsciiName);
    }
    let bytes = value.as_bytes();
    let copy_length = bytes.len().min(destination.len().saturating_sub(1));
    destination[..copy_length].copy_from_slice(&bytes[..copy_length]);
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::{ArtPollReplyConfig, ArtPollReplyError, POLL_REPLY_LENGTH, build_artpoll_replies};

    fn config(addresses: Vec<u16>) -> ArtPollReplyConfig {
        ArtPollReplyConfig::nova_xd(
            Ipv4Addr::new(192, 0, 2, 50),
            0x1234,
            0x4e58,
            [0x02, 0, 0, 0, 0, 1],
            addresses,
        )
    }

    #[test]
    fn one_universe_fixture_matches_official_offsets_byte_for_byte() {
        let packet = build_artpoll_replies(&config(vec![0x1234]))
            .unwrap()
            .remove(0);
        let mut expected = vec![0_u8; POLL_REPLY_LENGTH];
        expected[0..8].copy_from_slice(b"Art-Net\0");
        expected[8..10].copy_from_slice(&[0x00, 0x21]);
        expected[10..14].copy_from_slice(&[192, 0, 2, 50]);
        expected[14..16].copy_from_slice(&[0x36, 0x19]);
        expected[16..18].copy_from_slice(&[0, 1]);
        expected[18] = 0x12;
        expected[19] = 0x03;
        expected[20..22].copy_from_slice(&[0x12, 0x34]);
        expected[23] = 0xc0;
        expected[24..26].copy_from_slice(&[0x58, 0x4e]);
        expected[26..41].copy_from_slice(b"GC Relay Bridge");
        expected[44..67].copy_from_slice(b"NOVA XD GC Relay Bridge");
        expected[108..146].copy_from_slice(b"#0001 [0000] Power On Tests successful");
        expected[173] = 1;
        expected[174] = 0x80;
        expected[190] = 4;
        expected[194] = 100;
        expected[201..207].copy_from_slice(&[0x02, 0, 0, 0, 0, 1]);
        expected[207..211].copy_from_slice(&[192, 0, 2, 50]);
        expected[211] = 1;
        expected[212] = 0x08;
        expected[213] = 0xb0;
        expected[227] = 44;
        expected[228] = 4;

        assert_eq!(packet, expected);
    }

    #[test]
    fn fixtures_cover_four_five_and_255_sorted_unique_bindings() {
        for count in [4_usize, 5, 255] {
            let addresses = (0..count as u16).rev().collect::<Vec<_>>();
            let replies = build_artpoll_replies(&config(addresses)).unwrap();
            assert_eq!(replies.len(), count);
            for (index, reply) in replies.iter().enumerate() {
                assert_eq!(reply.len(), POLL_REPLY_LENGTH);
                assert_eq!(reply[211], (index + 1) as u8);
                assert_eq!(reply[18], ((index as u16 >> 8) & 0x7f) as u8);
                assert_eq!(reply[19], ((index as u16 >> 4) & 0x0f) as u8);
                assert_eq!(reply[190], (index as u16 & 0x0f) as u8);
            }
        }
        assert_eq!(
            build_artpoll_replies(&config(vec![1, 1, 2])).unwrap().len(),
            2
        );
    }

    #[test]
    fn rejects_256_universes_invalid_address_and_missing_oem() {
        assert_eq!(
            build_artpoll_replies(&config((0..256).collect())).unwrap_err(),
            ArtPollReplyError::TooManyPortAddresses
        );
        assert_eq!(
            build_artpoll_replies(&config(vec![0x8000])).unwrap_err(),
            ArtPollReplyError::InvalidPortAddress
        );
        let mut missing_oem = config(vec![1]);
        missing_oem.oem_code = 0;
        assert_eq!(
            build_artpoll_replies(&missing_oem).unwrap_err(),
            ArtPollReplyError::MissingOemCode
        );
    }
}
