use serde::{Deserialize, Serialize};

pub const SAFETY_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SafetyState {
    pub schema_version: u32,
    pub recovery_pending_output_ids: Vec<String>,
}

impl Default for SafetyState {
    fn default() -> Self {
        Self {
            schema_version: SAFETY_SCHEMA_VERSION,
            recovery_pending_output_ids: Vec::new(),
        }
    }
}

impl SafetyState {
    pub fn mark_recovery_pending(&mut self, output_id: &str) {
        if !self
            .recovery_pending_output_ids
            .iter()
            .any(|id| id == output_id)
        {
            self.recovery_pending_output_ids.push(output_id.to_owned());
            self.recovery_pending_output_ids.sort();
        }
    }

    pub fn acknowledge(&mut self, output_id: &str) -> bool {
        let previous_len = self.recovery_pending_output_ids.len();
        self.recovery_pending_output_ids
            .retain(|id| id != output_id);
        self.recovery_pending_output_ids.len() != previous_len
    }
}

#[cfg(test)]
mod tests {
    use super::SafetyState;

    #[test]
    fn pending_latch_is_unique_and_requires_explicit_acknowledgement() {
        let mut state = SafetyState::default();
        state.mark_recovery_pending("output-b");
        state.mark_recovery_pending("output-a");
        state.mark_recovery_pending("output-b");

        assert_eq!(
            state.recovery_pending_output_ids,
            vec!["output-a".to_owned(), "output-b".to_owned()]
        );
        assert!(state.acknowledge("output-a"));
        assert!(!state.acknowledge("missing"));
        assert_eq!(
            state.recovery_pending_output_ids,
            vec!["output-b".to_owned()]
        );
    }
}
