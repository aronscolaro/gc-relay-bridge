use std::collections::VecDeque;

use serde::Serialize;

use super::{
    protocol::{ArtDmxPacket, SequenceDecision, SourceKey},
    receiver::ArtNetMetrics,
};

const CHANNEL_COUNT: usize = 512;
const RATE_WINDOW_MS: u64 = 1_000;
const MOVEMENT_WINDOW_MS: u64 = 5_000;
const SOURCE_STALE_MS: u64 = 2_000;

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ArtNetChannelSnapshot {
    pub channel: u16,
    pub value: Option<u8>,
    pub last_delta: u8,
    pub changed_ago_ms: Option<u64>,
    pub sampled_ago_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ArtNetSourceSnapshot {
    pub ipv4: String,
    pub physical: u8,
    pub sequence: u8,
    pub packet_age_ms: u64,
    pub stale: bool,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ArtNetMonitorSnapshot {
    pub running: bool,
    pub interface_ipv4: Option<String>,
    pub port_address: u16,
    pub net: u8,
    pub sub_net: u8,
    pub universe: u8,
    pub rate_hz: f32,
    pub channels: Vec<ArtNetChannelSnapshot>,
    pub moving_channels: Vec<u16>,
    pub source: Option<ArtNetSourceSnapshot>,
    pub metrics: ArtNetMonitorMetricsSnapshot,
    pub last_error: Option<String>,
    pub poll_reply_status: String,
}

#[derive(Debug, Clone, Serialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ArtNetMonitorMetricsSnapshot {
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

impl From<&ArtNetMetrics> for ArtNetMonitorMetricsSnapshot {
    fn from(value: &ArtNetMetrics) -> Self {
        Self {
            datagrams_total: value.datagrams_total,
            bytes_total: value.bytes_total,
            accepted_dmx: value.accepted_dmx,
            invalid_datagrams: value.invalid_datagrams,
            unsupported_packets: value.unsupported_packets,
            polls: value.polls,
            duplicate_sequences: value.duplicate_sequences,
            old_sequences: value.old_sequences,
            sequence_gaps: value.sequence_gaps,
            missed_sequences: value.missed_sequences,
        }
    }
}

#[derive(Debug, Clone, Default)]
struct ChannelState {
    value: Option<u8>,
    last_delta: u8,
    changed_at_ms: Option<u64>,
    sampled_at_ms: Option<u64>,
}

#[derive(Debug, Clone)]
struct SourceState {
    key: SourceKey,
    sequence: u8,
    last_packet_at_ms: u64,
}

#[derive(Debug, Clone)]
pub struct ArtNetMonitor {
    interface_ipv4: Option<String>,
    port_address: u16,
    running: bool,
    channels: Vec<ChannelState>,
    source: Option<SourceState>,
    accepted_packet_times_ms: VecDeque<u64>,
    metrics: ArtNetMetrics,
    last_error: Option<String>,
    highlight_epoch_ms: u64,
    poll_reply_status: String,
}

impl ArtNetMonitor {
    pub fn stopped() -> Self {
        Self {
            interface_ipv4: None,
            port_address: 0,
            running: false,
            channels: vec![ChannelState::default(); CHANNEL_COUNT],
            source: None,
            accepted_packet_times_ms: VecDeque::new(),
            metrics: ArtNetMetrics::default(),
            last_error: None,
            highlight_epoch_ms: 0,
            poll_reply_status: "disabledMissingOemCode".to_owned(),
        }
    }

    pub fn start(&mut self, interface_ipv4: String, port_address: u16, now_ms: u64) {
        self.interface_ipv4 = Some(interface_ipv4);
        self.port_address = port_address;
        self.running = true;
        self.channels.fill(ChannelState::default());
        self.source = None;
        self.accepted_packet_times_ms.clear();
        self.metrics = ArtNetMetrics::default();
        self.last_error = None;
        self.highlight_epoch_ms = now_ms;
    }

    pub fn ingest(
        &mut self,
        source: SourceKey,
        packet: &ArtDmxPacket,
        sequence: SequenceDecision,
        now_ms: u64,
    ) {
        if packet.port_address != self.port_address || !sequence.accepted() {
            return;
        }

        for (index, value) in packet.payload.iter().copied().enumerate() {
            let channel = &mut self.channels[index];
            let prior = channel.value;
            channel.sampled_at_ms = Some(now_ms);
            channel.value = Some(value);
            if prior != Some(value) {
                channel.last_delta = prior.map_or(value, |previous| previous.abs_diff(value));
                channel.changed_at_ms = Some(now_ms);
            }
        }

        self.source = Some(SourceState {
            key: source,
            sequence: packet.sequence,
            last_packet_at_ms: now_ms,
        });
        self.accepted_packet_times_ms.push_back(now_ms);
        self.trim_rate_window(now_ms);
    }

    pub fn update_metrics(&mut self, metrics: &ArtNetMetrics) {
        self.metrics = metrics.clone();
    }

    pub fn stop(&mut self) {
        self.running = false;
    }

    pub fn fail(&mut self, error: String) {
        self.running = false;
        self.last_error = Some(error);
    }

    pub fn clear_highlights(&mut self, now_ms: u64) {
        self.highlight_epoch_ms = now_ms;
    }

    pub fn snapshot(&mut self, now_ms: u64) -> ArtNetMonitorSnapshot {
        self.trim_rate_window(now_ms);
        let mut moving = self
            .channels
            .iter()
            .enumerate()
            .filter_map(|(index, channel)| {
                let changed_at = channel.changed_at_ms?;
                if changed_at < self.highlight_epoch_ms
                    || now_ms.saturating_sub(changed_at) > MOVEMENT_WINDOW_MS
                {
                    return None;
                }
                Some((index as u16 + 1, changed_at, channel.last_delta))
            })
            .collect::<Vec<_>>();
        moving.sort_unstable_by(|left, right| {
            right
                .1
                .cmp(&left.1)
                .then_with(|| right.2.cmp(&left.2))
                .then_with(|| left.0.cmp(&right.0))
        });

        let source = self.source.as_ref().map(|source| {
            let packet_age_ms = now_ms.saturating_sub(source.last_packet_at_ms);
            ArtNetSourceSnapshot {
                ipv4: source.key.remote_ipv4.to_string(),
                physical: source.key.physical,
                sequence: source.sequence,
                packet_age_ms,
                stale: packet_age_ms >= SOURCE_STALE_MS,
            }
        });
        let rate_hz = self.accepted_packet_times_ms.len() as f32;

        ArtNetMonitorSnapshot {
            running: self.running,
            interface_ipv4: self.interface_ipv4.clone(),
            port_address: self.port_address,
            net: ((self.port_address >> 8) & 0x7f) as u8,
            sub_net: ((self.port_address >> 4) & 0x0f) as u8,
            universe: (self.port_address & 0x0f) as u8,
            rate_hz,
            channels: self
                .channels
                .iter()
                .enumerate()
                .map(|(index, channel)| ArtNetChannelSnapshot {
                    channel: index as u16 + 1,
                    value: channel.value,
                    last_delta: channel.last_delta,
                    changed_ago_ms: channel
                        .changed_at_ms
                        .map(|changed| now_ms.saturating_sub(changed)),
                    sampled_ago_ms: channel
                        .sampled_at_ms
                        .map(|sampled| now_ms.saturating_sub(sampled)),
                })
                .collect(),
            moving_channels: moving.into_iter().map(|entry| entry.0).take(12).collect(),
            source,
            metrics: ArtNetMonitorMetricsSnapshot::from(&self.metrics),
            last_error: self.last_error.clone(),
            poll_reply_status: self.poll_reply_status.clone(),
        }
    }

    fn trim_rate_window(&mut self, now_ms: u64) {
        while self
            .accepted_packet_times_ms
            .front()
            .is_some_and(|timestamp| now_ms.saturating_sub(*timestamp) >= RATE_WINDOW_MS)
        {
            self.accepted_packet_times_ms.pop_front();
        }
    }
}

impl Default for ArtNetMonitor {
    fn default() -> Self {
        Self::stopped()
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use super::ArtNetMonitor;
    use crate::integrations::artnet::protocol::{ArtDmxPacket, SequenceDecision, SourceKey};

    fn packet(payload: Vec<u8>) -> ArtDmxPacket {
        ArtDmxPacket {
            protocol_version: 14,
            sequence: 7,
            physical: 0,
            port_address: 1,
            payload,
        }
    }

    fn source() -> SourceKey {
        SourceKey {
            remote_ipv4: Ipv4Addr::new(192, 0, 2, 100),
            physical: 0,
            port_address: 1,
        }
    }

    #[test]
    fn snapshot_has_512_channels_and_short_packets_do_not_zero_absent_channels() {
        let mut monitor = ArtNetMonitor::default();
        monitor.start("192.0.2.50".to_owned(), 1, 0);
        let mut full = vec![0; 512];
        full[511] = 200;
        monitor.ingest(
            source(),
            &packet(full),
            SequenceDecision::AcceptedBaseline,
            1,
        );
        monitor.ingest(
            source(),
            &packet(vec![10, 20]),
            SequenceDecision::AcceptedInOrder,
            2,
        );

        let snapshot = monitor.snapshot(3);
        assert_eq!(snapshot.channels.len(), 512);
        assert_eq!(snapshot.channels[0].value, Some(10));
        assert_eq!(snapshot.channels[1].value, Some(20));
        assert_eq!(snapshot.channels[511].value, Some(200));
        assert_eq!(snapshot.channels[511].sampled_ago_ms, Some(2));
    }

    #[test]
    fn movement_clear_rate_and_stale_are_independent() {
        let mut monitor = ArtNetMonitor::default();
        monitor.start("127.0.0.1".to_owned(), 1, 0);
        monitor.ingest(
            source(),
            &packet(vec![0, 0]),
            SequenceDecision::AcceptedBaseline,
            1,
        );
        monitor.ingest(
            source(),
            &packet(vec![255, 0]),
            SequenceDecision::AcceptedInOrder,
            10,
        );
        assert_eq!(monitor.snapshot(10).moving_channels[0], 1);
        assert_eq!(monitor.snapshot(10).rate_hz, 2.0);

        monitor.clear_highlights(11);
        assert!(monitor.snapshot(11).moving_channels.is_empty());
        assert_eq!(monitor.snapshot(1_010).rate_hz, 0.0);
        assert!(monitor.snapshot(2_010).source.unwrap().stale);
    }
}
