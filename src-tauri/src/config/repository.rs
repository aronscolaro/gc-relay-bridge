use std::{
    fs::{self, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

#[cfg(unix)]
use std::fs::File;

use serde::{Serialize, de::DeserializeOwned};
use thiserror::Error;

use crate::{
    config::{AppConfig, RecoveryPolicy},
    safety::SafetyState,
};

const CONFIG_FILE: &str = "config.json";
const CONFIG_BACKUP_FILE: &str = "config.json.bak";
const SAFETY_FILE: &str = "safety-state.json";
const SAFETY_BACKUP_FILE: &str = "safety-state.json.bak";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoverySource {
    Primary,
    Backup,
    Default,
    FailClosed,
}

#[derive(Debug, Clone)]
pub struct RepositoryLoad {
    pub config: AppConfig,
    pub safety: SafetyState,
    pub config_source: RecoverySource,
    pub safety_source: RecoverySource,
}

#[derive(Debug, Error)]
pub enum ConfigRepositoryError {
    #[error("configuration storage I/O failed: {0}")]
    Io(#[from] io::Error),
    #[error("configuration JSON is invalid: {0}")]
    Json(#[from] serde_json::Error),
    #[error("configuration validation failed: {0}")]
    Validation(String),
}

#[derive(Debug, Clone)]
pub struct ConfigRepository {
    data_dir: PathBuf,
}

impl ConfigRepository {
    pub fn new(data_dir: PathBuf) -> Self {
        Self { data_dir }
    }

    pub fn data_dir(&self) -> &Path {
        &self.data_dir
    }

    pub fn load_or_initialize(&self) -> Result<RepositoryLoad, ConfigRepositoryError> {
        fs::create_dir_all(&self.data_dir)?;
        let (config, config_source) = self
            .load_config_with_backup()?
            .unwrap_or((AppConfig::default(), RecoverySource::Default));
        config
            .validate()
            .map_err(|error| ConfigRepositoryError::Validation(error.to_string()))?;
        if config_source != RecoverySource::Primary {
            self.save_config(&config)?;
        }

        let safety_storage_existed = self.data_dir.join(SAFETY_FILE).exists()
            || self.data_dir.join(SAFETY_BACKUP_FILE).exists();
        let (safety, safety_source) = match self.load_safety_with_backup()? {
            Some(value) => value,
            None if safety_storage_existed => {
                (fail_closed_safety(&config), RecoverySource::FailClosed)
            }
            None => (SafetyState::default(), RecoverySource::Default),
        };
        let (safety, safety_source) =
            if safety.schema_version != crate::safety::SAFETY_SCHEMA_VERSION {
                (fail_closed_safety(&config), RecoverySource::FailClosed)
            } else {
                (safety, safety_source)
            };
        if safety_source != RecoverySource::Primary {
            self.save_safety(&safety)?;
        }

        Ok(RepositoryLoad {
            config,
            safety,
            config_source,
            safety_source,
        })
    }

    pub fn save_config(&self, config: &AppConfig) -> Result<(), ConfigRepositoryError> {
        config
            .validate()
            .map_err(|error| ConfigRepositoryError::Validation(error.to_string()))?;
        atomic_write_json(
            &self.data_dir.join(CONFIG_FILE),
            &self.data_dir.join(CONFIG_BACKUP_FILE),
            config,
        )
    }

    pub fn save_safety(&self, safety: &SafetyState) -> Result<(), ConfigRepositoryError> {
        atomic_write_json(
            &self.data_dir.join(SAFETY_FILE),
            &self.data_dir.join(SAFETY_BACKUP_FILE),
            safety,
        )
    }

    pub fn export_pretty(config: &AppConfig) -> Result<String, ConfigRepositoryError> {
        Ok(serde_json::to_string_pretty(config)?)
    }

    pub fn parse_import(raw: &str) -> Result<AppConfig, ConfigRepositoryError> {
        let config: AppConfig = serde_json::from_str(raw)?;
        config
            .validate()
            .map_err(|error| ConfigRepositoryError::Validation(error.to_string()))?;
        Ok(config)
    }

    fn load_config_with_backup(
        &self,
    ) -> Result<Option<(AppConfig, RecoverySource)>, ConfigRepositoryError> {
        load_validated::<AppConfig>(&self.data_dir.join(CONFIG_FILE), |value| {
            value.validate().is_ok()
        })?
        .map(|value| (value, RecoverySource::Primary))
        .or_else(|| {
            load_validated::<AppConfig>(&self.data_dir.join(CONFIG_BACKUP_FILE), |value| {
                value.validate().is_ok()
            })
            .ok()
            .flatten()
            .map(|value| (value, RecoverySource::Backup))
        })
        .pipe(Ok)
    }

    fn load_safety_with_backup(
        &self,
    ) -> Result<Option<(SafetyState, RecoverySource)>, ConfigRepositoryError> {
        load_validated::<SafetyState>(&self.data_dir.join(SAFETY_FILE), |_| true)?
            .map(|value| (value, RecoverySource::Primary))
            .or_else(|| {
                load_validated::<SafetyState>(&self.data_dir.join(SAFETY_BACKUP_FILE), |_| true)
                    .ok()
                    .flatten()
                    .map(|value| (value, RecoverySource::Backup))
            })
            .pipe(Ok)
    }
}

trait Pipe: Sized {
    fn pipe<T>(self, function: impl FnOnce(Self) -> T) -> T {
        function(self)
    }
}
impl<T> Pipe for T {}

fn load_validated<T: DeserializeOwned>(
    path: &Path,
    validate: impl FnOnce(&T) -> bool,
) -> Result<Option<T>, ConfigRepositoryError> {
    if !path.exists() {
        return Ok(None);
    }
    let raw = match fs::read_to_string(path) {
        Ok(raw) => raw,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let value = match serde_json::from_str::<T>(&raw) {
        Ok(value) if validate(&value) => value,
        Ok(_) | Err(_) => return Ok(None),
    };
    Ok(Some(value))
}

fn atomic_write_json<T: Serialize>(
    target: &Path,
    backup: &Path,
    value: &T,
) -> Result<(), ConfigRepositoryError> {
    let parent = target
        .parent()
        .ok_or_else(|| io::Error::other("configuration path has no parent"))?;
    fs::create_dir_all(parent)?;
    let temporary = target.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(value)?;

    {
        let mut file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&temporary)?;
        file.write_all(&bytes)?;
        file.write_all(b"\n")?;
        file.flush()?;
        file.sync_all()?;
    }

    if target.exists() {
        fs::copy(target, backup)?;
        // FlushFileBuffers requires a handle opened for writing on Windows.
        // File::open creates a read-only handle there and returns os error 5.
        OpenOptions::new()
            .read(true)
            .write(true)
            .open(backup)?
            .sync_all()?;
    }
    replace_file(&temporary, target)?;
    sync_parent_directory(parent);
    Ok(())
}

fn replace_file(temporary: &Path, target: &Path) -> io::Result<()> {
    #[cfg(windows)]
    if target.exists() {
        fs::remove_file(target)?;
    }
    fs::rename(temporary, target)
}

#[cfg(unix)]
fn sync_parent_directory(parent: &Path) {
    if let Ok(directory) = File::open(parent) {
        let _ = directory.sync_all();
    }
}

#[cfg(not(unix))]
fn sync_parent_directory(_parent: &Path) {}

fn fail_closed_safety(config: &AppConfig) -> SafetyState {
    let mut safety = SafetyState::default();
    for output in &config.outputs {
        if output.recovery_policy == RecoveryPolicy::RequireManualRearm {
            safety.mark_recovery_pending(&output.id);
        }
    }
    safety
}

#[cfg(test)]
mod tests {
    use std::{
        fs,
        time::{SystemTime, UNIX_EPOCH},
    };

    use crate::config::{
        AppConfig, GlobalCacheDeviceConfig, RecoveryPolicy, RelayOutputConfig, SignalLossPolicy,
    };

    use super::{ConfigRepository, RecoverySource};

    fn temporary_directory(test_name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "gc-relay-bridge-{test_name}-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ))
    }

    fn config_with_manual_recovery() -> AppConfig {
        let mut config = AppConfig::default();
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
            recovery_policy: RecoveryPolicy::RequireManualRearm,
            minimum_dwell_ms: 0,
            commissioned: false,
            rules: Vec::new(),
        });
        config
    }

    #[test]
    fn atomic_config_survives_restart_and_backup_recovers_corruption() {
        let directory = temporary_directory("backup");
        let repository = ConfigRepository::new(directory.clone());
        let first = AppConfig {
            locale: "en-US".to_owned(),
            ..AppConfig::default()
        };
        repository.save_config(&first).unwrap();
        let mut second = first.clone();
        second.locale = "en".to_owned();
        repository.save_config(&second).unwrap();
        assert!(!directory.join("config.json.tmp").exists());
        fs::write(directory.join("config.json"), b"{corrupted").unwrap();

        let loaded = repository.load_or_initialize().unwrap();
        assert_eq!(loaded.config.locale, "en-US");
        assert_eq!(loaded.config_source, RecoverySource::Backup);
        let reparsed = ConfigRepository::parse_import(
            &fs::read_to_string(directory.join("config.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(reparsed.locale, "en-US");
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn corrupted_safety_without_backup_fails_closed() {
        let directory = temporary_directory("safety");
        let repository = ConfigRepository::new(directory.clone());
        repository
            .save_config(&config_with_manual_recovery())
            .unwrap();
        fs::write(directory.join("safety-state.json"), b"invalid").unwrap();

        let loaded = repository.load_or_initialize().unwrap();
        assert_eq!(
            loaded.safety.recovery_pending_output_ids,
            vec!["relay-1".to_owned()]
        );
        assert_eq!(loaded.safety_source, RecoverySource::FailClosed);
        let _ = fs::remove_dir_all(directory);
    }

    #[test]
    fn export_never_contains_safety_state() {
        let raw = ConfigRepository::export_pretty(&config_with_manual_recovery()).unwrap();
        assert!(!raw.contains("recoveryPendingOutputIds"));
        assert!(ConfigRepository::parse_import(&raw).is_ok());
    }
}
