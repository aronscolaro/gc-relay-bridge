use std::collections::BTreeMap;

use super::protocol::{ArtDmxPacket, SourceKey};

const HTP_RETENTION_MS: u64 = 10_000;
pub const VISUAL_STALE_AFTER_MS: u64 = 2_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtNetSourcePolicy {
    AutoLock { signal_loss_timeout_ms: u64 },
    HtpMerge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceIngestOutcome {
    Applied,
    ChannelAbsent,
    IgnoredCompetingSource,
    IgnoredThirdSource,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EffectiveArtNetValue {
    pub value: Option<u8>,
    pub source_count: usize,
    pub next_loss_deadline_ms: Option<u64>,
}

#[derive(Debug, Clone, Copy)]
struct SourceSample {
    value: u8,
    last_sample_at_ms: u64,
}

#[derive(Debug)]
pub struct ArtNetRuleSources {
    channel_1_based: u16,
    policy: ArtNetSourcePolicy,
    locked_source: Option<SourceKey>,
    samples: BTreeMap<SourceKey, SourceSample>,
    ignored_competing_sources: u64,
    ignored_third_sources: u64,
}

impl ArtNetRuleSources {
    pub fn new(channel_1_based: u16, policy: ArtNetSourcePolicy) -> Self {
        debug_assert!((1..=512).contains(&channel_1_based));
        Self {
            channel_1_based,
            policy,
            locked_source: None,
            samples: BTreeMap::new(),
            ignored_competing_sources: 0,
            ignored_third_sources: 0,
        }
    }

    pub fn ingest(
        &mut self,
        source: SourceKey,
        packet: &ArtDmxPacket,
        now_ms: u64,
    ) -> SourceIngestOutcome {
        self.expire(now_ms);
        let Some(value) = packet.channel(self.channel_1_based) else {
            return SourceIngestOutcome::ChannelAbsent;
        };

        match self.policy {
            ArtNetSourcePolicy::AutoLock { .. } => {
                if let Some(locked) = self.locked_source
                    && locked != source
                {
                    self.ignored_competing_sources =
                        self.ignored_competing_sources.saturating_add(1);
                    return SourceIngestOutcome::IgnoredCompetingSource;
                }
                self.locked_source = Some(source);
                self.samples.clear();
                self.samples.insert(
                    source,
                    SourceSample {
                        value,
                        last_sample_at_ms: now_ms,
                    },
                );
            }
            ArtNetSourcePolicy::HtpMerge => {
                if !self.samples.contains_key(&source) && self.samples.len() >= 2 {
                    self.ignored_third_sources = self.ignored_third_sources.saturating_add(1);
                    return SourceIngestOutcome::IgnoredThirdSource;
                }
                self.samples.insert(
                    source,
                    SourceSample {
                        value,
                        last_sample_at_ms: now_ms,
                    },
                );
            }
        }
        SourceIngestOutcome::Applied
    }

    pub fn advance_time(&mut self, now_ms: u64) -> EffectiveArtNetValue {
        self.expire(now_ms);
        self.effective()
    }

    pub fn effective(&self) -> EffectiveArtNetValue {
        let value = self.samples.values().map(|sample| sample.value).max();
        EffectiveArtNetValue {
            value,
            source_count: self.samples.len(),
            next_loss_deadline_ms: self.next_loss_deadline(),
        }
    }

    pub fn selected_sources(&self) -> impl Iterator<Item = SourceKey> + '_ {
        self.samples.keys().copied()
    }

    pub fn is_visually_stale(&self, now_ms: u64) -> bool {
        self.samples
            .values()
            .all(|sample| now_ms.saturating_sub(sample.last_sample_at_ms) >= VISUAL_STALE_AFTER_MS)
    }

    pub fn ignored_competing_sources(&self) -> u64 {
        self.ignored_competing_sources
    }

    pub fn ignored_third_sources(&self) -> u64 {
        self.ignored_third_sources
    }

    fn expire(&mut self, now_ms: u64) {
        let retention_ms = match self.policy {
            ArtNetSourcePolicy::AutoLock {
                signal_loss_timeout_ms,
            } => signal_loss_timeout_ms,
            ArtNetSourcePolicy::HtpMerge => HTP_RETENTION_MS,
        };
        self.samples
            .retain(|_, sample| now_ms < sample.last_sample_at_ms.saturating_add(retention_ms));
        if self.samples.is_empty() {
            self.locked_source = None;
        }
    }

    fn next_loss_deadline(&self) -> Option<u64> {
        let retention_ms = match self.policy {
            ArtNetSourcePolicy::AutoLock {
                signal_loss_timeout_ms,
            } => signal_loss_timeout_ms,
            ArtNetSourcePolicy::HtpMerge => HTP_RETENTION_MS,
        };
        self.samples
            .values()
            .map(|sample| sample.last_sample_at_ms.saturating_add(retention_ms))
            .min()
    }
}

#[cfg(test)]
mod tests {
    use std::net::Ipv4Addr;

    use crate::integrations::artnet::protocol::{ArtDmxPacket, SourceKey};

    use super::{
        ArtNetRuleSources, ArtNetSourcePolicy, SourceIngestOutcome, VISUAL_STALE_AFTER_MS,
    };

    fn source(last_octet: u8) -> SourceKey {
        SourceKey {
            remote_ipv4: Ipv4Addr::new(192, 0, 2, last_octet),
            physical: 0,
            port_address: 1,
        }
    }

    fn packet(value: u8, payload_length: usize) -> ArtDmxPacket {
        let mut payload = vec![0; payload_length];
        if payload_length >= 42 {
            payload[41] = value;
        }
        ArtDmxPacket {
            protocol_version: 14,
            sequence: 1,
            physical: 0,
            port_address: 1,
            payload,
        }
    }

    #[test]
    fn auto_lock_expires_exactly_at_output_timeout() {
        let mut sources = ArtNetRuleSources::new(
            42,
            ArtNetSourcePolicy::AutoLock {
                signal_loss_timeout_ms: 5_000,
            },
        );
        assert_eq!(
            sources.ingest(source(10), &packet(100, 512), 0),
            SourceIngestOutcome::Applied
        );
        assert_eq!(
            sources.ingest(source(11), &packet(200, 512), 1),
            SourceIngestOutcome::IgnoredCompetingSource
        );
        assert_eq!(sources.advance_time(4_999).value, Some(100));
        assert_eq!(sources.advance_time(5_000).value, None);

        assert_eq!(
            sources.ingest(source(11), &packet(200, 512), 5_000),
            SourceIngestOutcome::Applied
        );
        assert_eq!(sources.effective().value, Some(200));
    }

    #[test]
    fn htp_keeps_two_sources_for_ten_seconds_and_ignores_third() {
        let mut sources = ArtNetRuleSources::new(42, ArtNetSourcePolicy::HtpMerge);
        assert_eq!(
            sources.ingest(source(10), &packet(100, 512), 0),
            SourceIngestOutcome::Applied
        );
        assert_eq!(
            sources.ingest(source(11), &packet(200, 512), 1),
            SourceIngestOutcome::Applied
        );
        assert_eq!(
            sources.ingest(source(12), &packet(255, 512), 2),
            SourceIngestOutcome::IgnoredThirdSource
        );
        assert_eq!(sources.effective().value, Some(200));
        assert_eq!(sources.advance_time(9_999).source_count, 2);
        assert_eq!(sources.advance_time(10_000).value, Some(200));
        assert_eq!(sources.advance_time(10_001).value, None);
    }

    #[test]
    fn short_packet_never_acquires_slot_or_refreshes_existing_value() {
        let mut sources = ArtNetRuleSources::new(42, ArtNetSourcePolicy::HtpMerge);
        assert_eq!(
            sources.ingest(source(10), &packet(0, 40), 0),
            SourceIngestOutcome::ChannelAbsent
        );
        assert_eq!(sources.effective().value, None);

        sources.ingest(source(10), &packet(123, 512), 1);
        assert_eq!(
            sources.ingest(source(10), &packet(0, 40), 9_999),
            SourceIngestOutcome::ChannelAbsent
        );
        assert_eq!(sources.advance_time(10_000).value, Some(123));
        assert_eq!(sources.advance_time(10_001).value, None);
    }

    #[test]
    fn visual_stale_is_independent_from_logical_deadline() {
        let mut sources = ArtNetRuleSources::new(
            42,
            ArtNetSourcePolicy::AutoLock {
                signal_loss_timeout_ms: 5_000,
            },
        );
        sources.ingest(source(10), &packet(123, 512), 0);

        assert!(!sources.is_visually_stale(VISUAL_STALE_AFTER_MS - 1));
        assert!(sources.is_visually_stale(VISUAL_STALE_AFTER_MS));
        assert_eq!(sources.effective().value, Some(123));
    }
}
