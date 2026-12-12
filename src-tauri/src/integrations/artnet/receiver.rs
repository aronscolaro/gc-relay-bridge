use std::{
    io,
    net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4},
};

use tokio::net::UdpSocket;

use super::protocol::{
    ARTNET_PORT, ArtDmxPacket, ArtNetPacket, ArtNetParseError, ArtPollPacket, SequenceDecision,
    SequenceTracker, SourceKey, parse_packet,
};

const MAX_ARTNET_DATAGRAM: usize = 1_500;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ArtNetMetrics {
    pub datagrams_total: u64,
    pub bytes_total: u64,
    pub accepted_dmx: u64,
    pub invalid_datagrams: u64,
    pub unsupported_packets: u64,
    pub polls: u64,
    pub duplicate_sequences: u64,
    pub old_sequences: u64,
    pub sequence_gaps: u64,
    pub missed_sequences: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArtNetIngressEvent {
    DmxAccepted {
        source: SourceKey,
        packet: ArtDmxPacket,
        sequence: SequenceDecision,
    },
    DmxSequenceRejected {
        source: SourceKey,
        packet: ArtDmxPacket,
        sequence: SequenceDecision,
    },
    Poll {
        remote: SocketAddrV4,
        packet: ArtPollPacket,
    },
    Unsupported {
        remote: SocketAddrV4,
        opcode: u16,
    },
    Invalid {
        remote: SocketAddr,
        error: ArtNetParseError,
    },
}

#[derive(Debug)]
pub struct ArtNetReceiver {
    socket: UdpSocket,
    sequence_tracker: SequenceTracker,
    metrics: ArtNetMetrics,
}

impl ArtNetReceiver {
    pub async fn bind(interface_ipv4: Ipv4Addr, port: u16) -> io::Result<Self> {
        let socket = UdpSocket::bind(SocketAddrV4::new(interface_ipv4, port)).await?;
        Ok(Self {
            socket,
            sequence_tracker: SequenceTracker::default(),
            metrics: ArtNetMetrics::default(),
        })
    }

    pub async fn bind_standard(interface_ipv4: Ipv4Addr) -> io::Result<Self> {
        Self::bind(interface_ipv4, ARTNET_PORT).await
    }

    pub fn local_addr(&self) -> io::Result<SocketAddr> {
        self.socket.local_addr()
    }

    pub fn metrics(&self) -> &ArtNetMetrics {
        &self.metrics
    }

    pub async fn receive(&mut self, now_ms: u64) -> io::Result<ArtNetIngressEvent> {
        let mut buffer = [0_u8; MAX_ARTNET_DATAGRAM];
        let (length, remote) = self.socket.recv_from(&mut buffer).await?;
        self.metrics.datagrams_total = self.metrics.datagrams_total.saturating_add(1);
        self.metrics.bytes_total = self.metrics.bytes_total.saturating_add(length as u64);

        let packet = match parse_packet(&buffer[..length]) {
            Ok(packet) => packet,
            Err(error) => {
                self.metrics.invalid_datagrams = self.metrics.invalid_datagrams.saturating_add(1);
                return Ok(ArtNetIngressEvent::Invalid { remote, error });
            }
        };
        let IpAddr::V4(remote_ipv4) = remote.ip() else {
            self.metrics.invalid_datagrams = self.metrics.invalid_datagrams.saturating_add(1);
            return Ok(ArtNetIngressEvent::Invalid {
                remote,
                error: ArtNetParseError::InvalidPortAddress,
            });
        };
        let remote_v4 = SocketAddrV4::new(remote_ipv4, remote.port());

        match packet {
            ArtNetPacket::Dmx(packet) => {
                let source = SourceKey::from_packet(remote_ipv4, &packet);
                let sequence = self
                    .sequence_tracker
                    .observe(source, packet.sequence, now_ms);
                match sequence {
                    SequenceDecision::Duplicate => {
                        self.metrics.duplicate_sequences =
                            self.metrics.duplicate_sequences.saturating_add(1);
                    }
                    SequenceDecision::Old => {
                        self.metrics.old_sequences = self.metrics.old_sequences.saturating_add(1);
                    }
                    SequenceDecision::AcceptedGap { missed } => {
                        self.metrics.sequence_gaps = self.metrics.sequence_gaps.saturating_add(1);
                        self.metrics.missed_sequences = self
                            .metrics
                            .missed_sequences
                            .saturating_add(u64::from(missed));
                    }
                    _ => {}
                }
                if sequence.accepted() {
                    self.metrics.accepted_dmx = self.metrics.accepted_dmx.saturating_add(1);
                    Ok(ArtNetIngressEvent::DmxAccepted {
                        source,
                        packet,
                        sequence,
                    })
                } else {
                    Ok(ArtNetIngressEvent::DmxSequenceRejected {
                        source,
                        packet,
                        sequence,
                    })
                }
            }
            ArtNetPacket::Poll(packet) => {
                self.metrics.polls = self.metrics.polls.saturating_add(1);
                Ok(ArtNetIngressEvent::Poll {
                    remote: remote_v4,
                    packet,
                })
            }
            ArtNetPacket::Unsupported { opcode } => {
                self.metrics.unsupported_packets =
                    self.metrics.unsupported_packets.saturating_add(1);
                Ok(ArtNetIngressEvent::Unsupported {
                    remote: remote_v4,
                    opcode,
                })
            }
        }
    }

    pub async fn send_unicast(&self, payload: &[u8], target: SocketAddrV4) -> io::Result<usize> {
        self.socket.send_to(payload, target).await
    }
}

#[cfg(test)]
mod tests {
    use std::{net::Ipv4Addr, time::Duration};

    use tokio::{net::UdpSocket, time::timeout};

    use crate::simulators::artnet::ArtNetGenerator;

    use super::{ArtNetIngressEvent, ArtNetReceiver};

    #[tokio::test]
    async fn receiver_accepts_unicast_and_rejects_duplicate_sequence() {
        let mut receiver = ArtNetReceiver::bind(Ipv4Addr::LOCALHOST, 0).await.unwrap();
        let mut generator = ArtNetGenerator::bind(receiver.local_addr().unwrap(), 1, 0, true)
            .await
            .unwrap();

        generator.send_level(42, 200).await.unwrap();
        let first = timeout(Duration::from_secs(1), receiver.receive(0))
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(first, ArtNetIngressEvent::DmxAccepted { .. }));

        generator.send_level(42, 201).await.unwrap();
        let second = receiver.receive(1).await.unwrap();
        assert!(matches!(second, ArtNetIngressEvent::DmxAccepted { .. }));

        let duplicate = crate::simulators::artnet::build_artdmx(1, 0, 2, &[0; 512]).unwrap();
        let sender = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        sender
            .send_to(&duplicate, receiver.local_addr().unwrap())
            .await
            .unwrap();
        let third = receiver.receive(2).await.unwrap();
        assert!(matches!(
            third,
            ArtNetIngressEvent::DmxSequenceRejected { .. }
        ));
        assert_eq!(receiver.metrics().accepted_dmx, 2);
        assert_eq!(receiver.metrics().duplicate_sequences, 1);
    }

    #[tokio::test]
    async fn invalid_datagram_is_counted_without_updating_dmx_metrics() {
        let mut receiver = ArtNetReceiver::bind(Ipv4Addr::LOCALHOST, 0).await.unwrap();
        let sender = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await.unwrap();
        sender
            .send_to(b"not-artnet", receiver.local_addr().unwrap())
            .await
            .unwrap();

        assert!(matches!(
            receiver.receive(0).await.unwrap(),
            ArtNetIngressEvent::Invalid { .. }
        ));
        assert_eq!(receiver.metrics().invalid_datagrams, 1);
        assert_eq!(receiver.metrics().accepted_dmx, 0);
    }
}
