use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum GlobalMode {
    Disarmed,
    Commissioning,
    Armed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RuleState {
    Asserted,
    Deasserted,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ConnectionState {
    Connected,
    Disconnected,
    Waiting,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectivitySnapshot {
    pub artnet: ConnectionState,
    pub artnet_label: String,
    pub artnet_rate_hz: f32,
    pub midi: ConnectionState,
    pub midi_label: String,
    pub global_cache_online: usize,
    pub global_cache_total: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayOutputSnapshot {
    pub id: String,
    pub name: String,
    pub source_label: String,
    pub desired: Option<bool>,
    pub confirmed: Option<bool>,
    pub rule_state: RuleState,
    pub rule_state_label: String,
    pub last_transition_label: String,
    pub recovery_pending: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobalCacheRelaySnapshot {
    pub module: u16,
    pub port: u16,
    pub state: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobalCacheDeviceSnapshot {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub enabled: bool,
    pub connection: ConnectionState,
    pub status_label: String,
    pub version: Option<String>,
    pub relays: Vec<GlobalCacheRelaySnapshot>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ActivityLevel {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityEntry {
    pub id: String,
    pub time: String,
    pub level: ActivityLevel,
    pub source: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemSnapshot {
    pub product_version: String,
    pub mode: GlobalMode,
    pub mode_epoch: u64,
    pub config_generation: u64,
    pub runtime_label: String,
    pub network_interface_label: String,
    pub connectivity: ConnectivitySnapshot,
    pub devices: Vec<GlobalCacheDeviceSnapshot>,
    pub outputs: Vec<RelayOutputSnapshot>,
    pub activity: Vec<ActivityEntry>,
}

pub fn bootstrap_snapshot() -> SystemSnapshot {
    SystemSnapshot {
        product_version: env!("CARGO_PKG_VERSION").to_owned(),
        mode: GlobalMode::Disarmed,
        mode_epoch: 0,
        config_generation: 0,
        runtime_label: "Motor iniciado — monitoramento seguro".to_owned(),
        network_interface_label: "Interface ainda não selecionada".to_owned(),
        connectivity: ConnectivitySnapshot {
            artnet: ConnectionState::Waiting,
            artnet_label: "Aguardando interface".to_owned(),
            artnet_rate_hz: 0.0,
            midi: ConnectionState::Waiting,
            midi_label: "Nenhuma entrada aberta".to_owned(),
            global_cache_online: 0,
            global_cache_total: 0,
        },
        devices: Vec::new(),
        outputs: Vec::new(),
        activity: vec![ActivityEntry {
            id: "bootstrap".to_owned(),
            time: "agora".to_owned(),
            level: ActivityLevel::Info,
            source: "Sistema".to_owned(),
            message: "GC Relay Bridge iniciado em modo Desarmado".to_owned(),
        }],
    }
}

#[cfg(test)]
mod tests {
    use super::{GlobalMode, RuleState, bootstrap_snapshot};

    #[test]
    fn bootstrap_is_fail_safe_and_empty() {
        let snapshot = bootstrap_snapshot();

        assert_eq!(snapshot.mode, GlobalMode::Disarmed);
        assert!(snapshot.outputs.is_empty());
        assert_eq!(snapshot.mode_epoch, 0);
    }

    #[test]
    fn enum_contract_serializes_as_documented() {
        assert_eq!(
            serde_json::to_string(&RuleState::Unknown).unwrap(),
            "\"UNKNOWN\""
        );
        assert_eq!(
            serde_json::to_string(&GlobalMode::Commissioning).unwrap(),
            "\"COMMISSIONING\""
        );
    }
}
