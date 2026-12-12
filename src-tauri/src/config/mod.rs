use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use thiserror::Error;

pub mod repository;

pub const CONFIG_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppConfig {
    pub schema_version: u32,
    pub locale: String,
    pub network: NetworkConfig,
    pub artnet: ArtNetConfig,
    pub midi: MidiConfig,
    pub devices: Vec<GlobalCacheDeviceConfig>,
    pub outputs: Vec<RelayOutputConfig>,
    pub runtime_preferences: RuntimePreferences,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            schema_version: CONFIG_SCHEMA_VERSION,
            locale: "pt-BR".to_owned(),
            network: NetworkConfig::default(),
            artnet: ArtNetConfig::default(),
            midi: MidiConfig::default(),
            devices: Vec::new(),
            outputs: Vec::new(),
            runtime_preferences: RuntimePreferences::default(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkConfig {
    pub selected_ipv4_interface_id: Option<String>,
    pub artnet_source_allowlist: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtNetConfig {
    pub bind_port: u16,
    pub accept_legacy_directed_broadcast: bool,
    pub display_universe_one_based: bool,
}

impl Default for ArtNetConfig {
    fn default() -> Self {
        Self {
            bind_port: 6454,
            accept_legacy_directed_broadcast: true,
            display_universe_one_based: false,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MidiConfig {
    pub preferred_input_fingerprints: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobalCacheDeviceConfig {
    pub id: String,
    pub name: String,
    pub host: String,
    pub port: u16,
    pub enabled: bool,
    pub discovery_uuid: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum SignalLossPolicy {
    HoldLast,
    Off,
    On,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RecoveryPolicy {
    ReconcileImmediately,
    RequireManualRearm,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StartupPolicy {
    #[default]
    WaitForFirstEvent,
    AssumeInactive,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ArtNetSourcePolicyConfig {
    #[default]
    AutoLock,
    HtpMerge,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RelayOutputConfig {
    pub id: String,
    pub name: String,
    pub device_id: String,
    pub module: u16,
    pub port: u16,
    pub enabled: bool,
    pub signal_loss_policy: SignalLossPolicy,
    pub signal_loss_timeout_ms: u64,
    pub recovery_policy: RecoveryPolicy,
    pub minimum_dwell_ms: u64,
    pub commissioned: bool,
    pub rules: Vec<RuleConfig>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum RuleConfig {
    ArtNetLevel {
        id: String,
        enabled: bool,
        interface_id: String,
        port_address: u16,
        channel_1_based: u16,
        on_threshold: u8,
        off_threshold: u8,
        #[serde(default)]
        debounce_ms: u64,
        #[serde(default)]
        source_policy: ArtNetSourcePolicyConfig,
        #[serde(default)]
        startup_policy: StartupPolicy,
    },
    MidiCcLevel {
        id: String,
        enabled: bool,
        port_fingerprint: String,
        channel_1_based: u8,
        controller: u8,
        on_threshold: u8,
        off_threshold: u8,
        #[serde(default)]
        debounce_ms: u64,
        #[serde(default)]
        startup_policy: StartupPolicy,
    },
    MidiNoteLevel {
        id: String,
        enabled: bool,
        port_fingerprint: String,
        channel_1_based: u8,
        note: u8,
        #[serde(default)]
        startup_policy: StartupPolicy,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimePreferences {
    pub auto_arm: bool,
    pub start_with_user: bool,
    pub close_to_tray: bool,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum ConfigValidationError {
    #[error("unsupported configuration schema version {0}")]
    UnsupportedSchemaVersion(u32),
    #[error("duplicate Global Cache endpoint: {0}")]
    DuplicateEndpoint(String),
    #[error("duplicate discovery UUID: {0}")]
    DuplicateDiscoveryUuid(String),
    #[error("duplicate physical relay mapping: {0}")]
    DuplicateRelay(String),
    #[error("duplicate identifier: {0}")]
    DuplicateId(String),
    #[error("output {0} references an unknown Global Cache device")]
    UnknownDevice(String),
    #[error("invalid Global Cache endpoint: {0}")]
    InvalidEndpoint(String),
    #[error("invalid relay address in output {0}")]
    InvalidRelayAddress(String),
    #[error("invalid signal-loss timeout in output {0}")]
    InvalidSignalLossTimeout(String),
    #[error("invalid Art-Net Port-Address in rule {0}")]
    InvalidArtNetPortAddress(String),
    #[error("invalid Art-Net channel in rule {0}")]
    InvalidArtNetChannel(String),
    #[error("invalid MIDI channel in rule {0}")]
    InvalidMidiChannel(String),
    #[error("invalid threshold ordering in rule {0}")]
    InvalidThresholds(String),
    #[error("invalid debounce in rule {0}")]
    InvalidDebounce(String),
}

impl AppConfig {
    pub fn validate(&self) -> Result<(), ConfigValidationError> {
        if self.schema_version != CONFIG_SCHEMA_VERSION {
            return Err(ConfigValidationError::UnsupportedSchemaVersion(
                self.schema_version,
            ));
        }

        let mut endpoints = HashSet::new();
        let mut discovery_uuids = HashSet::new();
        let mut ids = HashSet::new();
        for device in &self.devices {
            if device.id.trim().is_empty() || !ids.insert(device.id.clone()) {
                return Err(ConfigValidationError::DuplicateId(device.id.clone()));
            }
            let normalized_host = device.host.trim().trim_end_matches('.').to_lowercase();
            if normalized_host.is_empty() || device.port == 0 {
                return Err(ConfigValidationError::InvalidEndpoint(device.id.clone()));
            }

            let endpoint = format!("{normalized_host}:{}", device.port);
            if !endpoints.insert(endpoint.clone()) {
                return Err(ConfigValidationError::DuplicateEndpoint(endpoint));
            }

            if let Some(uuid) = device
                .discovery_uuid
                .as_deref()
                .map(str::trim)
                .filter(|uuid| !uuid.is_empty())
            {
                let normalized_uuid = uuid.to_ascii_lowercase();
                if !discovery_uuids.insert(normalized_uuid.clone()) {
                    return Err(ConfigValidationError::DuplicateDiscoveryUuid(
                        normalized_uuid,
                    ));
                }
            }
        }

        let mut relays = HashSet::new();
        for output in &self.outputs {
            if output.id.trim().is_empty() || !ids.insert(output.id.clone()) {
                return Err(ConfigValidationError::DuplicateId(output.id.clone()));
            }
            if !self
                .devices
                .iter()
                .any(|device| device.id == output.device_id)
            {
                return Err(ConfigValidationError::UnknownDevice(output.id.clone()));
            }
            if output.module == 0 || output.port == 0 {
                return Err(ConfigValidationError::InvalidRelayAddress(
                    output.id.clone(),
                ));
            }
            if !(250..=120_000).contains(&output.signal_loss_timeout_ms) {
                return Err(ConfigValidationError::InvalidSignalLossTimeout(
                    output.id.clone(),
                ));
            }
            let relay_key = format!("{}:{}:{}", output.device_id, output.module, output.port);
            if !relays.insert(relay_key.clone()) {
                return Err(ConfigValidationError::DuplicateRelay(relay_key));
            }

            for rule in &output.rules {
                let rule_id = match rule {
                    RuleConfig::ArtNetLevel { id, .. }
                    | RuleConfig::MidiCcLevel { id, .. }
                    | RuleConfig::MidiNoteLevel { id, .. } => id,
                };
                if rule_id.trim().is_empty() || !ids.insert(rule_id.clone()) {
                    return Err(ConfigValidationError::DuplicateId(rule_id.clone()));
                }
                validate_rule(rule)?;
            }
        }

        Ok(())
    }
}

fn validate_rule(rule: &RuleConfig) -> Result<(), ConfigValidationError> {
    match rule {
        RuleConfig::ArtNetLevel {
            id,
            port_address,
            channel_1_based,
            on_threshold,
            off_threshold,
            debounce_ms,
            ..
        } => {
            if *port_address > 0x7fff {
                return Err(ConfigValidationError::InvalidArtNetPortAddress(id.clone()));
            }
            if !(1..=512).contains(channel_1_based) {
                return Err(ConfigValidationError::InvalidArtNetChannel(id.clone()));
            }
            validate_thresholds(id, *on_threshold, *off_threshold)?;
            validate_debounce(id, *debounce_ms)
        }
        RuleConfig::MidiCcLevel {
            id,
            channel_1_based,
            controller,
            on_threshold,
            off_threshold,
            debounce_ms,
            ..
        } => {
            if !(1..=16).contains(channel_1_based) || *controller > 119 {
                return Err(ConfigValidationError::InvalidMidiChannel(id.clone()));
            }
            validate_thresholds(id, *on_threshold, *off_threshold)?;
            validate_debounce(id, *debounce_ms)
        }
        RuleConfig::MidiNoteLevel {
            id,
            channel_1_based,
            note,
            ..
        } => {
            if !(1..=16).contains(channel_1_based) || *note > 127 {
                return Err(ConfigValidationError::InvalidMidiChannel(id.clone()));
            }
            Ok(())
        }
    }
}

fn validate_debounce(rule_id: &str, debounce_ms: u64) -> Result<(), ConfigValidationError> {
    if debounce_ms > 60_000 {
        return Err(ConfigValidationError::InvalidDebounce(rule_id.to_owned()));
    }
    Ok(())
}

fn validate_thresholds(
    rule_id: &str,
    on_threshold: u8,
    off_threshold: u8,
) -> Result<(), ConfigValidationError> {
    if off_threshold >= on_threshold {
        return Err(ConfigValidationError::InvalidThresholds(rule_id.to_owned()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        AppConfig, ArtNetSourcePolicyConfig, ConfigValidationError, GlobalCacheDeviceConfig,
        RecoveryPolicy, RelayOutputConfig, RuleConfig, SignalLossPolicy, StartupPolicy,
    };

    fn output(id: &str, port: u16) -> RelayOutputConfig {
        RelayOutputConfig {
            id: id.to_owned(),
            name: id.to_owned(),
            device_id: "device-1".to_owned(),
            module: 1,
            port,
            enabled: true,
            signal_loss_policy: SignalLossPolicy::HoldLast,
            signal_loss_timeout_ms: 5_000,
            recovery_policy: RecoveryPolicy::ReconcileImmediately,
            minimum_dwell_ms: 0,
            commissioned: false,
            rules: Vec::new(),
        }
    }

    fn device() -> GlobalCacheDeviceConfig {
        GlobalCacheDeviceConfig {
            id: "device-1".to_owned(),
            name: "Device".to_owned(),
            host: "192.0.2.20".to_owned(),
            port: 4998,
            enabled: true,
            discovery_uuid: None,
        }
    }

    #[test]
    fn defaults_are_safe_for_first_run() {
        let config = AppConfig::default();

        assert!(!config.runtime_preferences.auto_arm);
        assert!(config.outputs.is_empty());
        assert_eq!(config.artnet.bind_port, 6454);
        assert!(config.validate().is_ok());
    }

    #[test]
    fn duplicate_normalized_endpoints_are_rejected() {
        let config = AppConfig {
            devices: vec![
                GlobalCacheDeviceConfig {
                    id: "a".to_owned(),
                    name: "A".to_owned(),
                    host: "GC-DEVICE.local.".to_owned(),
                    port: 4998,
                    enabled: true,
                    discovery_uuid: None,
                },
                GlobalCacheDeviceConfig {
                    id: "b".to_owned(),
                    name: "B".to_owned(),
                    host: "gc-device.local".to_owned(),
                    port: 4998,
                    enabled: true,
                    discovery_uuid: None,
                },
            ],
            ..AppConfig::default()
        };

        assert!(matches!(
            config.validate(),
            Err(ConfigValidationError::DuplicateEndpoint(_))
        ));
    }

    #[test]
    fn duplicate_physical_relays_are_rejected() {
        let config = AppConfig {
            devices: vec![device()],
            outputs: vec![output("a", 1), output("b", 1)],
            ..AppConfig::default()
        };

        assert_eq!(
            config.validate(),
            Err(ConfigValidationError::DuplicateRelay(
                "device-1:1:1".to_owned()
            ))
        );
    }

    #[test]
    fn artnet_thresholds_and_channels_are_validated() {
        let mut invalid_threshold = output("a", 1);
        invalid_threshold.rules = vec![RuleConfig::ArtNetLevel {
            id: "rule-1".to_owned(),
            enabled: true,
            interface_id: "en0".to_owned(),
            port_address: 1,
            channel_1_based: 512,
            on_threshold: 127,
            off_threshold: 127,
            debounce_ms: 0,
            source_policy: ArtNetSourcePolicyConfig::AutoLock,
            startup_policy: StartupPolicy::WaitForFirstEvent,
        }];

        let config = AppConfig {
            devices: vec![device()],
            outputs: vec![invalid_threshold],
            ..AppConfig::default()
        };
        assert_eq!(
            config.validate(),
            Err(ConfigValidationError::InvalidThresholds(
                "rule-1".to_owned()
            ))
        );
    }
}
