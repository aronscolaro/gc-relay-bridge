use std::{
    io,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
};

use thiserror::Error;
use tokio::net::UdpSocket;

const ARTNET_ID: &[u8; 8] = b"Art-Net\0";
const ARTDMX_OPCODE: u16 = 0x5000;
const PROTOCOL_VERSION: u16 = 14;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ArtNetGeneratorError {
    #[error("Port-Address must be in 0..=32767")]
    InvalidPortAddress,
    #[error("ArtDmx payload length must be even and in 2..=512")]
    InvalidPayloadLength,
    #[error("Art-Net channel must be in 1..=512")]
    InvalidChannel,
    #[error("Art-Net generator I/O error: {0}")]
    Io(String),
}

impl From<io::Error> for ArtNetGeneratorError {
    fn from(error: io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

#[derive(Debug)]
pub struct ArtNetGenerator {
    socket: UdpSocket,
    target: SocketAddr,
    port_address: u16,
    physical: u8,
    next_sequence: u8,
    sequence_enabled: bool,
}

impl ArtNetGenerator {
    pub async fn bind(
        target: SocketAddr,
        port_address: u16,
        physical: u8,
        sequence_enabled: bool,
    ) -> Result<Self, ArtNetGeneratorError> {
        if port_address > 0x7fff {
            return Err(ArtNetGeneratorError::InvalidPortAddress);
        }
        let bind_addr = match target.ip() {
            IpAddr::V4(_) => SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0),
            IpAddr::V6(_) => SocketAddr::new(IpAddr::V6(Ipv6Addr::UNSPECIFIED), 0),
        };
        let socket = UdpSocket::bind(bind_addr).await?;
        if target.ip().is_ipv4() {
            socket.set_broadcast(true)?;
        }

        Ok(Self {
            socket,
            target,
            port_address,
            physical,
            next_sequence: 1,
            sequence_enabled,
        })
    }

    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.socket.local_addr()
    }

    pub async fn send_payload(&mut self, payload: &[u8]) -> Result<usize, ArtNetGeneratorError> {
        let sequence = self.take_sequence();
        let datagram = build_artdmx(self.port_address, self.physical, sequence, payload)?;
        Ok(self.socket.send_to(&datagram, self.target).await?)
    }

    pub async fn send_level(
        &mut self,
        channel_1_based: u16,
        value: u8,
    ) -> Result<usize, ArtNetGeneratorError> {
        if !(1..=512).contains(&channel_1_based) {
            return Err(ArtNetGeneratorError::InvalidChannel);
        }
        let mut payload = [0_u8; 512];
        payload[usize::from(channel_1_based - 1)] = value;
        self.send_payload(&payload).await
    }

    fn take_sequence(&mut self) -> u8 {
        if !self.sequence_enabled {
            return 0;
        }
        let sequence = self.next_sequence;
        self.next_sequence = if sequence == u8::MAX { 1 } else { sequence + 1 };
        sequence
    }
}

pub fn build_artdmx(
    port_address: u16,
    physical: u8,
    sequence: u8,
    payload: &[u8],
) -> Result<Vec<u8>, ArtNetGeneratorError> {
    if port_address > 0x7fff {
        return Err(ArtNetGeneratorError::InvalidPortAddress);
    }
    if !(2..=512).contains(&payload.len()) || payload.len() % 2 != 0 {
        return Err(ArtNetGeneratorError::InvalidPayloadLength);
    }

    let mut datagram = Vec::with_capacity(18 + payload.len());
    datagram.extend_from_slice(ARTNET_ID);
    datagram.extend_from_slice(&ARTDMX_OPCODE.to_le_bytes());
    datagram.extend_from_slice(&PROTOCOL_VERSION.to_be_bytes());
    datagram.push(sequence);
    datagram.push(physical);
    datagram.push((port_address & 0xff) as u8);
    datagram.push(((port_address >> 8) & 0x7f) as u8);
    datagram.extend_from_slice(&(payload.len() as u16).to_be_bytes());
    datagram.extend_from_slice(payload);
    Ok(datagram)
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr, SocketAddr};

    use tokio::net::UdpSocket;

    use super::{ArtNetGenerator, ArtNetGeneratorError, build_artdmx};

    #[test]
    fn generator_encodes_documented_endianness_and_address() {
        let datagram = build_artdmx(0x1234, 7, 255, &[1, 2]).unwrap();

        assert_eq!(&datagram[0..8], b"Art-Net\0");
        assert_eq!(&datagram[8..10], &[0x00, 0x50]);
        assert_eq!(&datagram[10..12], &[0x00, 0x0e]);
        assert_eq!(datagram[12], 255);
        assert_eq!(datagram[13], 7);
        assert_eq!(datagram[14], 0x34);
        assert_eq!(datagram[15], 0x12);
        assert_eq!(&datagram[16..18], &[0, 2]);
        assert_eq!(&datagram[18..], &[1, 2]);
    }

    #[test]
    fn generator_rejects_odd_short_and_oversized_payloads() {
        assert_eq!(
            build_artdmx(1, 0, 0, &[1]).unwrap_err(),
            ArtNetGeneratorError::InvalidPayloadLength
        );
        assert_eq!(
            build_artdmx(1, 0, 0, &[0; 513]).unwrap_err(),
            ArtNetGeneratorError::InvalidPayloadLength
        );
    }

    #[tokio::test]
    async fn generator_sends_udp_and_places_selected_channel() {
        let receiver = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        let target = receiver.local_addr().unwrap();
        let mut generator = ArtNetGenerator::bind(target, 0x1234, 7, true)
            .await
            .unwrap();

        assert_eq!(generator.send_level(42, 200).await.unwrap(), 530);
        let mut datagram = [0_u8; 530];
        let (length, source) = receiver.recv_from(&mut datagram).await.unwrap();

        assert_eq!(length, 530);
        assert_eq!(source.port(), generator.local_addr().unwrap().port());
        assert_eq!(source.ip(), IpAddr::V4(Ipv4Addr::LOCALHOST));
        assert_eq!(datagram[12], 1);
        assert_eq!(datagram[18 + 41], 200);
        assert_eq!(datagram[18 + 40], 0);
        assert_eq!(datagram[18 + 42], 0);
    }

    #[tokio::test]
    async fn generator_supports_sequence_zero_and_rejects_bad_channel() {
        let target = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 64_54);
        let mut generator = ArtNetGenerator::bind(target, 0, 0, false).await.unwrap();

        assert_eq!(
            generator.send_level(0, 1).await.unwrap_err(),
            ArtNetGeneratorError::InvalidChannel
        );
        assert_eq!(generator.take_sequence(), 0);
        assert_eq!(generator.take_sequence(), 0);
    }

    #[tokio::test]
    async fn generator_sequence_wraps_from_255_to_1() {
        let mut generator = ArtNetGenerator::bind(
            SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 64_54),
            0,
            0,
            true,
        )
        .await
        .unwrap();
        generator.next_sequence = 255;

        assert_eq!(generator.take_sequence(), 255);
        assert_eq!(generator.take_sequence(), 1);
    }
}
