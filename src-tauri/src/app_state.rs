use std::{
    fs::{self, File},
    io::{Read, Write},
    path::PathBuf,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

use serde::Serialize;
use thiserror::Error;

use crate::{
    config::{
        AppConfig, RuleConfig,
        repository::{ConfigRepository, ConfigRepositoryError, RecoverySource},
    },
    domain::{
        ActivityEntry, ActivityLevel, ConnectionState, ConnectivitySnapshot,
        GlobalCacheDeviceSnapshot, GlobalCacheRelaySnapshot, GlobalMode, RelayOutputSnapshot,
        RuleState, SystemSnapshot,
    },
    engine::automation_runtime::AutomationHandle,
    engine::automation_runtime::AutomationInput,
    integrations::global_cache::session::GlobalCacheSessionStatus,
};

#[derive(Debug)]
struct RuntimeData {
    config: AppConfig,
    mode: GlobalMode,
    mode_epoch: u64,
    config_generation: u64,
    config_source: RecoverySource,
    safety_source: RecoverySource,
}

#[derive(Debug)]
pub struct AppRuntime {
    repository: ConfigRepository,
    automation: AutomationHandle,
    data: Mutex<RuntimeData>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfigurationSnapshot {
    pub config: AppConfig,
    pub mode: GlobalMode,
    pub mode_epoch: u64,
    pub config_generation: u64,
    pub data_directory: String,
    pub config_recovery_source: String,
    pub safety_recovery_source: String,
    pub recovery_pending_output_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConfigImportPreview {
    pub devices_before: usize,
    pub devices_after: usize,
    pub outputs_before: usize,
    pub outputs_after: usize,
    pub rules_before: usize,
    pub rules_after: usize,
    pub requires_disarmed_commit: bool,
}

#[derive(Debug, Error)]
pub enum AppRuntimeError {
    #[error("{0}")]
    Repository(#[from] ConfigRepositoryError),
    #[error("alterações de atuação só podem ser aplicadas em modo DISARMED")]
    ConfigurationRequiresDisarmed,
    #[error("a mudança de modo exige confirmação explícita")]
    ModeConfirmationRequired,
    #[error("saia de COMMISSIONING para DISARMED antes de escolher outro modo")]
    CommissioningMustDisarm,
    #[error(
        "a saída {0} possui recuperação pendente; reconheça ou remova a saída antes de alterar a política"
    )]
    PendingRecoveryPolicyChange(String),
}

impl AppRuntime {
    pub fn load(data_dir: PathBuf) -> Result<Self, AppRuntimeError> {
        let repository = ConfigRepository::new(data_dir);
        let loaded = repository.load_or_initialize()?;
        let automation = AutomationHandle::start(
            loaded.config.clone(),
            loaded.safety.clone(),
            repository.clone(),
            GlobalMode::Disarmed,
        )
        .map_err(|error| AppRuntimeError::Repository(ConfigRepositoryError::Validation(error)))?;
        Ok(Self {
            repository,
            automation,
            data: Mutex::new(RuntimeData {
                config: loaded.config,
                mode: GlobalMode::Disarmed,
                mode_epoch: 0,
                config_generation: 0,
                config_source: loaded.config_source,
                safety_source: loaded.safety_source,
            }),
        })
    }

    pub fn configuration_snapshot(&self) -> ConfigurationSnapshot {
        let data = self.data.lock().expect("application state mutex poisoned");
        let safety = self.automation.safety_snapshot();
        ConfigurationSnapshot {
            config: data.config.clone(),
            mode: data.mode,
            mode_epoch: data.mode_epoch,
            config_generation: data.config_generation,
            data_directory: self.repository.data_dir().display().to_string(),
            config_recovery_source: recovery_source_label(data.config_source).to_owned(),
            safety_recovery_source: recovery_source_label(data.safety_source).to_owned(),
            recovery_pending_output_ids: safety.recovery_pending_output_ids,
        }
    }

    pub fn automation_input_sender(&self) -> tokio::sync::mpsc::UnboundedSender<AutomationInput> {
        self.automation.input_sender()
    }

    pub fn mode(&self) -> GlobalMode {
        self.data
            .lock()
            .expect("application state mutex poisoned")
            .mode
    }

    pub fn should_hide_on_close(&self) -> bool {
        let data = self.data.lock().expect("application state mutex poisoned");
        data.mode == GlobalMode::Armed || data.config.runtime_preferences.close_to_tray
    }

    pub async fn set_output_override(
        &self,
        output_id: String,
        manual_override: crate::engine::output_coordinator::ManualOverride,
    ) -> Result<SystemSnapshot, String> {
        self.automation
            .set_override(output_id, manual_override)
            .await?;
        Ok(self.system_snapshot())
    }

    pub async fn acknowledge_output_recovery(
        &self,
        output_id: String,
    ) -> Result<SystemSnapshot, String> {
        self.automation.acknowledge_recovery(output_id).await?;
        Ok(self.system_snapshot())
    }

    pub async fn commissioning_set_output_state(
        &self,
        output_id: String,
        target: bool,
    ) -> Result<SystemSnapshot, String> {
        if self.mode() != GlobalMode::Commissioning {
            return Err("entre em COMISSIONAMENTO antes de testar um relé".to_owned());
        }
        self.automation
            .commissioning_set_state(output_id, target)
            .await?;
        Ok(self.system_snapshot())
    }

    pub fn system_snapshot(&self) -> SystemSnapshot {
        let data = self.data.lock().expect("application state mutex poisoned");
        let automation = self.automation.snapshot();
        let safety = self.automation.safety_snapshot();
        let network_interface_label = data
            .config
            .network
            .selected_ipv4_interface_id
            .clone()
            .unwrap_or_else(|| "Interface ainda não selecionada".to_owned());
        let outputs = data
            .config
            .outputs
            .iter()
            .map(|output| {
                let live = automation
                    .outputs
                    .iter()
                    .find(|snapshot| snapshot.output_id == output.id);
                let rule_state = live
                    .map(|snapshot| snapshot.aggregate)
                    .unwrap_or(RuleState::Unknown);
                RelayOutputSnapshot {
                    id: output.id.clone(),
                    name: output.name.clone(),
                    source_label: output
                        .rules
                        .iter()
                        .map(rule_label)
                        .collect::<Vec<_>>()
                        .join(" · "),
                    desired: live.and_then(|snapshot| snapshot.desired),
                    confirmed: live.and_then(|snapshot| snapshot.observed),
                    rule_state,
                    rule_state_label: match rule_state {
                        RuleState::Asserted => "Ativa".to_owned(),
                        RuleState::Deasserted => "Inativa".to_owned(),
                        RuleState::Unknown if output.rules.is_empty() => "Sem regra".to_owned(),
                        RuleState::Unknown => "Aguardando evento ou sinal".to_owned(),
                    },
                    last_transition_label: "Estado em tempo real".to_owned(),
                    recovery_pending: safety.recovery_pending_output_ids.contains(&output.id),
                }
            })
            .collect();
        let recovery_message = match (data.config_source, data.safety_source) {
            (RecoverySource::Primary, RecoverySource::Primary) => {
                "Configuração carregada e motor iniciado em modo Desarmado".to_owned()
            }
            _ => format!(
                "Recuperação aplicada: configuração={}, segurança={}",
                recovery_source_label(data.config_source),
                recovery_source_label(data.safety_source)
            ),
        };
        let devices = data
            .config
            .devices
            .iter()
            .map(|device| {
                let status = automation.device_statuses.get(&device.id);
                let (connection, status_label, version) =
                    device_status_summary(status, device.enabled);
                let mut relays = automation
                    .device_relays
                    .get(&device.id)
                    .into_iter()
                    .flatten()
                    .map(|(module, port, state)| GlobalCacheRelaySnapshot {
                        module: *module,
                        port: *port,
                        state: Some(*state),
                    })
                    .collect::<Vec<_>>();
                relays.sort_unstable_by_key(|relay| (relay.module, relay.port));
                GlobalCacheDeviceSnapshot {
                    id: device.id.clone(),
                    name: device.name.clone(),
                    host: device.host.clone(),
                    port: device.port,
                    enabled: device.enabled,
                    connection,
                    status_label,
                    version,
                    relays,
                }
            })
            .collect();

        SystemSnapshot {
            product_version: env!("CARGO_PKG_VERSION").to_owned(),
            mode: data.mode,
            mode_epoch: data.mode_epoch,
            config_generation: data.config_generation,
            runtime_label: "Motor iniciado — monitoramento seguro".to_owned(),
            network_interface_label,
            connectivity: ConnectivitySnapshot {
                artnet: ConnectionState::Waiting,
                artnet_label: "Abra Art-Net para selecionar a interface".to_owned(),
                artnet_rate_hz: 0.0,
                midi: ConnectionState::Waiting,
                midi_label: "Nenhuma entrada aberta".to_owned(),
                global_cache_online: automation
                    .device_statuses
                    .values()
                    .filter(|status| matches!(status, GlobalCacheSessionStatus::Ready { .. }))
                    .count(),
                global_cache_total: data.config.devices.len(),
            },
            devices,
            outputs,
            activity: if automation.activity.is_empty() {
                vec![ActivityEntry {
                    id: "startup".to_owned(),
                    time: "agora".to_owned(),
                    level: if data.config_source == RecoverySource::Primary
                        && data.safety_source == RecoverySource::Primary
                    {
                        ActivityLevel::Info
                    } else {
                        ActivityLevel::Warning
                    },
                    source: "Sistema".to_owned(),
                    message: recovery_message,
                }]
            } else {
                automation.activity
            },
        }
    }

    pub fn set_mode(
        &self,
        mode: GlobalMode,
        confirmed: bool,
    ) -> Result<SystemSnapshot, AppRuntimeError> {
        let mut data = self.data.lock().expect("application state mutex poisoned");
        if data.mode == mode {
            return Ok(drop_guard_and_snapshot(data, self));
        }
        if mode != GlobalMode::Disarmed && !confirmed {
            return Err(AppRuntimeError::ModeConfirmationRequired);
        }
        if data.mode == GlobalMode::Commissioning && mode != GlobalMode::Disarmed {
            return Err(AppRuntimeError::CommissioningMustDisarm);
        }
        data.mode = mode;
        data.mode_epoch = data.mode_epoch.saturating_add(1);
        drop(data);
        self.automation.set_mode(mode);
        Ok(self.system_snapshot())
    }

    pub fn commit_config(
        &self,
        config: AppConfig,
    ) -> Result<ConfigurationSnapshot, AppRuntimeError> {
        config.validate().map_err(|error| {
            AppRuntimeError::Repository(ConfigRepositoryError::Validation(error.to_string()))
        })?;
        let mut data = self.data.lock().expect("application state mutex poisoned");
        if data.mode != GlobalMode::Disarmed {
            return Err(AppRuntimeError::ConfigurationRequiresDisarmed);
        }
        let mut safety = self.automation.safety_snapshot();
        for output_id in &safety.recovery_pending_output_ids {
            let previous = data
                .config
                .outputs
                .iter()
                .find(|output| &output.id == output_id);
            let next = config.outputs.iter().find(|output| &output.id == output_id);
            if let (Some(previous), Some(next)) = (previous, next)
                && (previous.signal_loss_policy != next.signal_loss_policy
                    || previous.recovery_policy != next.recovery_policy)
            {
                return Err(AppRuntimeError::PendingRecoveryPolicyChange(
                    output_id.clone(),
                ));
            }
        }

        self.repository.save_config(&config)?;
        let retained_ids = config
            .outputs
            .iter()
            .map(|output| &output.id)
            .collect::<Vec<_>>();
        safety
            .recovery_pending_output_ids
            .retain(|id| retained_ids.contains(&id));
        self.repository.save_safety(&safety)?;
        data.config = config;
        data.config_generation = data.config_generation.saturating_add(1);
        data.config_source = RecoverySource::Primary;
        data.safety_source = RecoverySource::Primary;
        let applied_config = data.config.clone();
        drop(data);
        self.automation.replace_safety(safety);
        self.automation.update_configuration(applied_config);
        Ok(self.configuration_snapshot())
    }

    pub fn export_config(&self) -> Result<String, AppRuntimeError> {
        let data = self.data.lock().expect("application state mutex poisoned");
        Ok(ConfigRepository::export_pretty(&data.config)?)
    }

    pub fn create_support_package(&self, include_config: bool) -> Result<String, String> {
        let configuration = self.configuration_snapshot();
        let automation = self.automation.snapshot();
        let support_dir = self.repository.data_dir().join("support");
        fs::create_dir_all(&support_dir).map_err(|error| error.to_string())?;
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_secs();
        let package_path = support_dir.join(format!("gc-relay-bridge-support-{timestamp}.zip"));
        let package = File::create(&package_path).map_err(|error| error.to_string())?;
        let mut archive = zip::ZipWriter::new(package);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);

        let health = serde_json::json!({
            "productVersion": env!("CARGO_PKG_VERSION"),
            "os": std::env::consts::OS,
            "architecture": std::env::consts::ARCH,
            "mode": configuration.mode,
            "modeEpoch": configuration.mode_epoch,
            "configGeneration": configuration.config_generation,
            "configRecoverySource": configuration.config_recovery_source,
            "safetyRecoverySource": configuration.safety_recovery_source,
            "recoveryPendingOutputIds": configuration.recovery_pending_output_ids,
            "automationMetrics": automation.metrics,
            "deviceStatuses": automation.device_statuses.iter().map(|(id, status)| {
                (id.clone(), format!("{status:?}"))
            }).collect::<std::collections::BTreeMap<_, _>>(),
            "outputs": automation.outputs,
        });
        archive
            .start_file("health.json", options)
            .map_err(|error| error.to_string())?;
        archive
            .write_all(
                serde_json::to_string_pretty(&health)
                    .map_err(|error| error.to_string())?
                    .as_bytes(),
            )
            .map_err(|error| error.to_string())?;

        if include_config {
            archive
                .start_file("config.json", options)
                .map_err(|error| error.to_string())?;
            archive
                .write_all(
                    ConfigRepository::export_pretty(&configuration.config)
                        .map_err(|error| error.to_string())?
                        .as_bytes(),
                )
                .map_err(|error| error.to_string())?;
        }

        let logs_dir = self.repository.data_dir().join("logs");
        if let Ok(entries) = fs::read_dir(logs_dir) {
            for entry in entries.flatten().take(10) {
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
                    continue;
                };
                let mut bytes = Vec::new();
                File::open(&path)
                    .and_then(|mut file| {
                        std::io::Read::by_ref(&mut file)
                            .take(2_000_000)
                            .read_to_end(&mut bytes)
                    })
                    .map_err(|error| error.to_string())?;
                archive
                    .start_file(format!("logs/{name}"), options)
                    .map_err(|error| error.to_string())?;
                archive
                    .write_all(&bytes)
                    .map_err(|error| error.to_string())?;
            }
        }

        archive.finish().map_err(|error| error.to_string())?;
        Ok(package_path.display().to_string())
    }

    pub fn preview_import(&self, raw: &str) -> Result<ConfigImportPreview, AppRuntimeError> {
        let imported = ConfigRepository::parse_import(raw)?;
        let data = self.data.lock().expect("application state mutex poisoned");
        Ok(ConfigImportPreview {
            devices_before: data.config.devices.len(),
            devices_after: imported.devices.len(),
            outputs_before: data.config.outputs.len(),
            outputs_after: imported.outputs.len(),
            rules_before: rule_count(&data.config),
            rules_after: rule_count(&imported),
            requires_disarmed_commit: true,
        })
    }

    pub fn commit_import(&self, raw: &str) -> Result<ConfigurationSnapshot, AppRuntimeError> {
        self.commit_config(ConfigRepository::parse_import(raw)?)
    }
}

fn device_status_summary(
    status: Option<&GlobalCacheSessionStatus>,
    enabled: bool,
) -> (ConnectionState, String, Option<String>) {
    if !enabled {
        return (
            ConnectionState::Disconnected,
            "Desabilitado".to_owned(),
            None,
        );
    }
    match status {
        Some(GlobalCacheSessionStatus::Ready {
            version,
            relay_count,
        }) => (
            ConnectionState::Connected,
            format!("Online · firmware {version} · {relay_count} relés"),
            Some(version.clone()),
        ),
        Some(GlobalCacheSessionStatus::Connecting) => {
            (ConnectionState::Waiting, "Conectando…".to_owned(), None)
        }
        Some(GlobalCacheSessionStatus::BackingOff {
            retry_in_ms,
            last_error,
            ..
        }) => (
            ConnectionState::Error,
            format!("Reconectando em {retry_in_ms} ms · {last_error}"),
            None,
        ),
        Some(GlobalCacheSessionStatus::Incompatible { reason })
        | Some(GlobalCacheSessionStatus::RevalidationRequired { reason }) => {
            (ConnectionState::Error, reason.clone(), None)
        }
        Some(GlobalCacheSessionStatus::Stopped)
        | Some(GlobalCacheSessionStatus::Disconnected)
        | None => (ConnectionState::Disconnected, "Offline".to_owned(), None),
    }
}

fn drop_guard_and_snapshot(
    guard: std::sync::MutexGuard<'_, RuntimeData>,
    runtime: &AppRuntime,
) -> SystemSnapshot {
    drop(guard);
    runtime.system_snapshot()
}

fn rule_count(config: &AppConfig) -> usize {
    config.outputs.iter().map(|output| output.rules.len()).sum()
}

fn rule_label(rule: &RuleConfig) -> String {
    match rule {
        RuleConfig::ArtNetLevel {
            port_address,
            channel_1_based,
            ..
        } => format!("Art-Net PA {port_address} · CH {channel_1_based}"),
        RuleConfig::MidiCcLevel {
            channel_1_based,
            controller,
            ..
        } => format!("MIDI CH {channel_1_based} · CC {controller}"),
        RuleConfig::MidiNoteLevel {
            channel_1_based,
            note,
            ..
        } => format!("MIDI CH {channel_1_based} · Note {note}"),
    }
}

fn recovery_source_label(source: RecoverySource) -> &'static str {
    match source {
        RecoverySource::Primary => "primary",
        RecoverySource::Backup => "backup",
        RecoverySource::Default => "default",
        RecoverySource::FailClosed => "failClosed",
    }
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use crate::{
        config::{GlobalCacheDeviceConfig, RecoveryPolicy, RelayOutputConfig, SignalLossPolicy},
        domain::GlobalMode,
    };

    use super::{AppRuntime, AppRuntimeError};

    fn runtime() -> AppRuntime {
        AppRuntime::load(std::env::temp_dir().join(format!(
            "gc-relay-runtime-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        )))
        .unwrap()
    }

    #[test]
    fn mode_changes_require_confirmation_and_commissioning_exits_via_disarmed() {
        let runtime = runtime();
        assert!(matches!(
            runtime.set_mode(GlobalMode::Armed, false),
            Err(AppRuntimeError::ModeConfirmationRequired)
        ));
        assert_eq!(
            runtime
                .set_mode(GlobalMode::Commissioning, true)
                .unwrap()
                .mode,
            GlobalMode::Commissioning
        );
        assert!(matches!(
            runtime.set_mode(GlobalMode::Armed, true),
            Err(AppRuntimeError::CommissioningMustDisarm)
        ));
        assert_eq!(
            runtime.set_mode(GlobalMode::Disarmed, false).unwrap().mode,
            GlobalMode::Disarmed
        );
    }

    #[test]
    fn config_commit_requires_disarmed_and_survives_new_runtime() {
        let runtime = runtime();
        let mut config = runtime.configuration_snapshot().config;
        config.devices.push(GlobalCacheDeviceConfig {
            id: "gc-1".to_owned(),
            name: "GC".to_owned(),
            host: "192.0.2.20".to_owned(),
            port: 4998,
            enabled: true,
            discovery_uuid: None,
        });
        config.outputs.push(RelayOutputConfig {
            id: "relay-1".to_owned(),
            name: "Relay".to_owned(),
            device_id: "gc-1".to_owned(),
            module: 1,
            port: 1,
            enabled: true,
            signal_loss_policy: SignalLossPolicy::Off,
            signal_loss_timeout_ms: 5_000,
            recovery_policy: RecoveryPolicy::ReconcileImmediately,
            minimum_dwell_ms: 0,
            commissioned: false,
            rules: Vec::new(),
        });
        let committed = runtime.commit_config(config.clone()).unwrap();
        assert_eq!(committed.config_generation, 1);
        runtime.set_mode(GlobalMode::Armed, true).unwrap();
        assert!(matches!(
            runtime.commit_config(config),
            Err(AppRuntimeError::ConfigurationRequiresDisarmed)
        ));
    }
}
