use crate::domain::RuleState;
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum RuleError {
    #[error("off threshold must be lower than on threshold")]
    InvalidThresholdOrder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct PendingTransition {
    target: RuleState,
    deadline_ms: u64,
}

#[derive(Debug, Clone)]
pub struct LevelRule {
    id: String,
    on_threshold: u16,
    off_threshold: u16,
    debounce_ms: u64,
    state: RuleState,
    pending: Option<PendingTransition>,
}

impl LevelRule {
    pub fn new(
        id: impl Into<String>,
        on_threshold: u16,
        off_threshold: u16,
        debounce_ms: u64,
    ) -> Result<Self, RuleError> {
        if off_threshold >= on_threshold {
            return Err(RuleError::InvalidThresholdOrder);
        }

        Ok(Self {
            id: id.into(),
            on_threshold,
            off_threshold,
            debounce_ms,
            state: RuleState::Unknown,
            pending: None,
        })
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn state(&self) -> RuleState {
        self.state
    }

    pub fn apply_sample(&mut self, value: u16, now_ms: u64) -> RuleState {
        self.advance_time(now_ms);
        let candidate = self.candidate_for(value);

        if candidate == self.state {
            self.pending = None;
            return self.state;
        }

        if candidate == RuleState::Unknown {
            self.pending = None;
            return self.state;
        }

        if self.debounce_ms == 0 {
            self.state = candidate;
            self.pending = None;
            return self.state;
        }

        match self.pending {
            Some(pending) if pending.target == candidate => {}
            _ => {
                self.pending = Some(PendingTransition {
                    target: candidate,
                    deadline_ms: now_ms.saturating_add(self.debounce_ms),
                });
            }
        }

        self.state
    }

    pub fn advance_time(&mut self, now_ms: u64) -> RuleState {
        if let Some(pending) = self.pending
            && now_ms >= pending.deadline_ms
        {
            self.state = pending.target;
            self.pending = None;
        }
        self.state
    }

    pub fn mark_unknown(&mut self) {
        self.state = RuleState::Unknown;
        self.pending = None;
    }

    pub fn assume_inactive(&mut self) {
        self.state = RuleState::Deasserted;
        self.pending = None;
    }

    fn candidate_for(&self, value: u16) -> RuleState {
        match self.state {
            RuleState::Asserted => {
                if value <= self.off_threshold {
                    RuleState::Deasserted
                } else {
                    RuleState::Asserted
                }
            }
            RuleState::Deasserted => {
                if value >= self.on_threshold {
                    RuleState::Asserted
                } else {
                    RuleState::Deasserted
                }
            }
            RuleState::Unknown => {
                if value >= self.on_threshold {
                    RuleState::Asserted
                } else if value <= self.off_threshold {
                    RuleState::Deasserted
                } else {
                    RuleState::Unknown
                }
            }
        }
    }
}

pub fn aggregate_or<I>(states: I) -> Option<RuleState>
where
    I: IntoIterator<Item = (bool, RuleState)>,
{
    let mut enabled_count = 0usize;
    let mut has_unknown = false;

    for (enabled, state) in states {
        if !enabled {
            continue;
        }

        enabled_count += 1;
        match state {
            RuleState::Asserted => return Some(RuleState::Asserted),
            RuleState::Unknown => has_unknown = true,
            RuleState::Deasserted => {}
        }
    }

    if enabled_count == 0 {
        None
    } else if has_unknown {
        Some(RuleState::Unknown)
    } else {
        Some(RuleState::Deasserted)
    }
}

#[cfg(test)]
mod tests {
    use super::{LevelRule, RuleError, aggregate_or};
    use crate::domain::RuleState;

    #[test]
    fn exact_artnet_threshold_crosses_at_127_and_128() {
        let mut rule = LevelRule::new("artnet", 128, 127, 0).unwrap();

        assert_eq!(rule.apply_sample(127, 0), RuleState::Deasserted);
        assert_eq!(rule.apply_sample(128, 1), RuleState::Asserted);
        assert_eq!(rule.apply_sample(127, 2), RuleState::Deasserted);
    }

    #[test]
    fn exact_midi_cc_threshold_crosses_at_63_and_64() {
        let mut rule = LevelRule::new("midi", 64, 63, 0).unwrap();

        assert_eq!(rule.apply_sample(63, 0), RuleState::Deasserted);
        assert_eq!(rule.apply_sample(64, 1), RuleState::Asserted);
        assert_eq!(rule.apply_sample(63, 2), RuleState::Deasserted);
    }

    #[test]
    fn hysteresis_retains_previous_state_inside_band() {
        let mut rule = LevelRule::new("hysteresis", 140, 115, 0).unwrap();

        assert_eq!(rule.apply_sample(120, 0), RuleState::Unknown);
        assert_eq!(rule.apply_sample(140, 1), RuleState::Asserted);
        assert_eq!(rule.apply_sample(120, 2), RuleState::Asserted);
        assert_eq!(rule.apply_sample(115, 3), RuleState::Deasserted);
        assert_eq!(rule.apply_sample(130, 4), RuleState::Deasserted);
    }

    #[test]
    fn debounce_commits_once_after_deadline_and_cancels_on_reversal() {
        let mut rule = LevelRule::new("debounce", 128, 127, 100).unwrap();

        assert_eq!(rule.apply_sample(0, 0), RuleState::Unknown);
        assert_eq!(rule.advance_time(99), RuleState::Unknown);
        assert_eq!(rule.advance_time(100), RuleState::Deasserted);

        assert_eq!(rule.apply_sample(200, 101), RuleState::Deasserted);
        assert_eq!(rule.apply_sample(0, 150), RuleState::Deasserted);
        assert_eq!(rule.advance_time(201), RuleState::Deasserted);

        assert_eq!(rule.apply_sample(200, 202), RuleState::Deasserted);
        assert_eq!(rule.advance_time(301), RuleState::Deasserted);
        assert_eq!(rule.advance_time(302), RuleState::Asserted);
    }

    #[test]
    fn ternary_or_obeys_documented_table() {
        assert_eq!(aggregate_or([]), None);
        assert_eq!(
            aggregate_or([(true, RuleState::Deasserted)]),
            Some(RuleState::Deasserted)
        );
        assert_eq!(
            aggregate_or([(true, RuleState::Deasserted), (true, RuleState::Unknown)]),
            Some(RuleState::Unknown)
        );
        assert_eq!(
            aggregate_or([(true, RuleState::Unknown), (true, RuleState::Asserted)]),
            Some(RuleState::Asserted)
        );
        assert_eq!(
            aggregate_or([(false, RuleState::Asserted)]),
            None,
            "zero enabled rules are ineligible"
        );
    }

    #[test]
    fn invalid_threshold_order_is_rejected() {
        assert_eq!(
            LevelRule::new("bad", 127, 127, 0).unwrap_err(),
            RuleError::InvalidThresholdOrder
        );
    }
}
