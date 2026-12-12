use serde::Serialize;
use tokio::net::lookup_host;

use crate::{
    app_state::{AppRuntime, ConfigImportPreview, ConfigurationSnapshot},
    config::AppConfig,
    domain::{ConnectionState, GlobalMode, SystemSnapshot},
    engine::output_coordinator::ManualOverride,
    integrations::artnet::{
        monitor::ArtNetMonitorSnapshot,
        runtime::{ArtNetNetworkInterface, ArtNetService, list_ipv4_interfaces},
    },
    integrations::global_cache::client::{GlobalCacheClient, GlobalCacheTimeouts},
    integrations::midi::{
        learn::MidiLearnCandidate,
        runtime::{MidiPortDescriptor, MidiRuntimeSnapshot, MidiService, list_midi_input_ports},
    },
};

#[tauri::command]
pub async fn set_output_override(
    state: tauri::State<'_, AppRuntime>,
    output_id: String,
    manual_override: ManualOverride,
) -> Result<SystemSnapshot, String> {
    state.set_output_override(output_id, manual_override).await
}

#[tauri::command]
pub async fn acknowledge_output_recovery(
    state: tauri::State<'_, AppRuntime>,
    output_id: String,
) -> Result<SystemSnapshot, String> {
    state.acknowledge_output_recovery(output_id).await
}

#[tauri::command]
pub async fn commissioning_set_output_state(
    state: tauri::State<'_, AppRuntime>,
    output_id: String,
    target: bool,
) -> Result<SystemSnapshot, String> {
    state
        .commissioning_set_output_state(output_id, target)
        .await
}

#[tauri::command]
pub async fn get_bootstrap_snapshot(
    state: tauri::State<'_, AppRuntime>,
    artnet: tauri::State<'_, ArtNetService>,
    midi: tauri::State<'_, MidiService>,
) -> Result<SystemSnapshot, String> {
    let mut snapshot = state.system_snapshot();
    let artnet = artnet.snapshot().await;
    snapshot.connectivity.artnet_rate_hz = artnet.rate_hz;
    snapshot.connectivity.artnet = if artnet.last_error.is_some() {
        ConnectionState::Error
    } else if artnet
        .source
        .as_ref()
        .is_some_and(|source| artnet.running && !source.stale)
    {
        ConnectionState::Connected
    } else {
        ConnectionState::Waiting
    };
    snapshot.connectivity.artnet_label = if let Some(error) = artnet.last_error {
        error
    } else if artnet.running {
        format!(
            "Monitorando {} · Port-Address {}",
            artnet.interface_ipv4.as_deref().unwrap_or("interface"),
            artnet.port_address
        )
    } else {
        "Interface Art-Net não iniciada".to_owned()
    };
    if let Some(interface) = artnet.interface_ipv4 {
        snapshot.network_interface_label = interface;
    }

    let midi = midi.snapshot();
    snapshot.connectivity.midi = match midi.connection_status.as_str() {
        "connected" => ConnectionState::Connected,
        "missing" => ConnectionState::Error,
        "disconnected" => ConnectionState::Disconnected,
        _ => ConnectionState::Waiting,
    };
    snapshot.connectivity.midi_label = midi
        .selected_port
        .map(|port| port.name)
        .or(midi.last_error)
        .unwrap_or_else(|| "Nenhuma entrada aberta".to_owned());
    Ok(snapshot)
}

#[tauri::command]
pub fn get_configuration_snapshot(state: tauri::State<'_, AppRuntime>) -> ConfigurationSnapshot {
    state.configuration_snapshot()
}

#[tauri::command]
pub async fn commit_configuration(
    state: tauri::State<'_, AppRuntime>,
    artnet: tauri::State<'_, ArtNetService>,
    app: tauri::AppHandle,
    config: AppConfig,
) -> Result<ConfigurationSnapshot, String> {
    let previous_start_with_user = state
        .configuration_snapshot()
        .config
        .runtime_preferences
        .start_with_user;
    let snapshot = state
        .commit_config(config)
        .map_err(|error| error.to_string())?;
    apply_artnet_configuration(&artnet, &snapshot.config).await;
    if previous_start_with_user != snapshot.config.runtime_preferences.start_with_user {
        apply_autostart_preference(&app, snapshot.config.runtime_preferences.start_with_user)?;
    }
    Ok(snapshot)
}

#[tauri::command]
pub fn set_global_mode(
    state: tauri::State<'_, AppRuntime>,
    mode: GlobalMode,
    confirmed: bool,
) -> Result<SystemSnapshot, String> {
    state
        .set_mode(mode, confirmed)
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn export_configuration(state: tauri::State<'_, AppRuntime>) -> Result<String, String> {
    state.export_config().map_err(|error| error.to_string())
}

#[tauri::command]
pub fn create_support_package(
    state: tauri::State<'_, AppRuntime>,
    include_config: bool,
) -> Result<String, String> {
    state.create_support_package(include_config)
}

#[tauri::command]
pub fn preview_configuration_import(
    state: tauri::State<'_, AppRuntime>,
    raw: String,
) -> Result<ConfigImportPreview, String> {
    state
        .preview_import(&raw)
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn commit_configuration_import(
    state: tauri::State<'_, AppRuntime>,
    artnet: tauri::State<'_, ArtNetService>,
    app: tauri::AppHandle,
    raw: String,
) -> Result<ConfigurationSnapshot, String> {
    let previous_start_with_user = state
        .configuration_snapshot()
        .config
        .runtime_preferences
        .start_with_user;
    let snapshot = state
        .commit_import(&raw)
        .map_err(|error| error.to_string())?;
    apply_artnet_configuration(&artnet, &snapshot.config).await;
    if previous_start_with_user != snapshot.config.runtime_preferences.start_with_user {
        apply_autostart_preference(&app, snapshot.config.runtime_preferences.start_with_user)?;
    }
    Ok(snapshot)
}

fn apply_autostart_preference(app: &tauri::AppHandle, enabled: bool) -> Result<(), String> {
    use tauri_plugin_autostart::ManagerExt;

    if enabled {
        app.autolaunch().enable()
    } else {
        app.autolaunch().disable()
    }
    .map_err(|error| format!("não foi possível atualizar a inicialização automática: {error}"))
}

pub async fn apply_artnet_configuration(service: &ArtNetService, config: &AppConfig) {
    let Some(interface_id) = config.network.selected_ipv4_interface_id.as_deref() else {
        service.stop().await;
        return;
    };
    let Ok(interfaces) = list_ipv4_interfaces() else {
        return;
    };
    let Some(interface) = interfaces
        .into_iter()
        .find(|interface| interface.id == interface_id)
    else {
        return;
    };
    let port_address = config
        .outputs
        .iter()
        .flat_map(|output| &output.rules)
        .find_map(|rule| match rule {
            crate::config::RuleConfig::ArtNetLevel { port_address, .. } => Some(*port_address),
            _ => None,
        })
        .unwrap_or(0);
    if let Err(error) = service
        .start_on_interface(&interface.id, &interface.ipv4, port_address)
        .await
    {
        tracing::error!(%error, "failed to apply persisted Art-Net interface");
    }
}

#[tauri::command]
pub fn list_artnet_interfaces() -> Result<Vec<ArtNetNetworkInterface>, String> {
    list_ipv4_interfaces()
}

#[tauri::command]
pub async fn start_artnet_monitor(
    state: tauri::State<'_, ArtNetService>,
    interface_ipv4: String,
    port_address: u16,
) -> Result<ArtNetMonitorSnapshot, String> {
    let interface_id = list_ipv4_interfaces()?
        .into_iter()
        .find(|interface| interface.ipv4 == interface_ipv4)
        .map(|interface| interface.id)
        .ok_or_else(|| "a interface selecionada não está mais disponível".to_owned())?;
    state
        .start_on_interface(&interface_id, &interface_ipv4, port_address)
        .await?;
    Ok(state.snapshot().await)
}

#[tauri::command]
pub async fn get_artnet_monitor_snapshot(
    state: tauri::State<'_, ArtNetService>,
) -> Result<ArtNetMonitorSnapshot, String> {
    Ok(state.snapshot().await)
}

#[tauri::command]
pub async fn clear_artnet_monitor_highlights(
    state: tauri::State<'_, ArtNetService>,
) -> Result<ArtNetMonitorSnapshot, String> {
    state.clear_highlights().await;
    Ok(state.snapshot().await)
}

#[tauri::command]
pub fn list_midi_ports() -> Result<Vec<MidiPortDescriptor>, String> {
    list_midi_input_ports()
}

#[tauri::command]
pub fn connect_midi_port(
    state: tauri::State<'_, MidiService>,
    port_id: String,
) -> Result<MidiRuntimeSnapshot, String> {
    state.connect(&port_id)?;
    Ok(state.snapshot())
}

#[tauri::command]
pub fn disconnect_midi_port(state: tauri::State<'_, MidiService>) -> MidiRuntimeSnapshot {
    state.disconnect();
    state.snapshot()
}

#[tauri::command]
pub fn get_midi_snapshot(state: tauri::State<'_, MidiService>) -> MidiRuntimeSnapshot {
    state.snapshot()
}

#[tauri::command]
pub fn arm_midi_learn(state: tauri::State<'_, MidiService>) -> Result<MidiRuntimeSnapshot, String> {
    state.arm_learn()?;
    Ok(state.snapshot())
}

#[tauri::command]
pub fn retry_midi_learn(
    state: tauri::State<'_, MidiService>,
) -> Result<MidiRuntimeSnapshot, String> {
    state.retry_learn()?;
    Ok(state.snapshot())
}

#[tauri::command]
pub fn cancel_midi_learn(state: tauri::State<'_, MidiService>) -> MidiRuntimeSnapshot {
    state.cancel_learn();
    state.snapshot()
}

#[tauri::command]
pub fn confirm_midi_learn(
    state: tauri::State<'_, MidiService>,
) -> Result<MidiLearnCandidate, String> {
    state.confirm_learn()
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobalCacheTestResult {
    pub resolved_address: String,
    pub version: String,
    pub modules: Vec<GlobalCacheModuleResult>,
    pub relays: Vec<GlobalCacheRelayResult>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobalCacheModuleResult {
    pub module: u16,
    pub ports: u16,
    pub device_type: String,
    pub subtype: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GlobalCacheRelayResult {
    pub module: u16,
    pub port: u16,
    pub state: bool,
}

#[tauri::command]
pub async fn test_global_cache_endpoint(
    host: String,
    port: u16,
) -> Result<GlobalCacheTestResult, String> {
    let host = validate_host(&host)?;
    if port == 0 {
        return Err("A porta TCP deve estar entre 1 e 65535.".to_owned());
    }

    let endpoint = lookup_host((host.as_str(), port))
        .await
        .map_err(|_| "Não foi possível resolver o endereço informado.".to_owned())?
        .find(|endpoint| endpoint.is_ipv4())
        .ok_or_else(|| "O endereço não resolveu para uma interface IPv4.".to_owned())?;

    let mut client = GlobalCacheClient::connect(endpoint, GlobalCacheTimeouts::default())
        .await
        .map_err(|error| error.to_string())?;
    let inspection = client.inspect().await.map_err(|error| error.to_string())?;
    let _ = client.close().await;

    let modules = inspection
        .devices
        .into_iter()
        .map(|device| GlobalCacheModuleResult {
            module: device.module,
            ports: device.ports,
            device_type: device.device_type,
            subtype: device.subtype,
        })
        .collect();
    let relays = inspection
        .relay_states
        .into_iter()
        .map(|(connector, state)| GlobalCacheRelayResult {
            module: connector.module,
            port: connector.port,
            state,
        })
        .collect();

    Ok(GlobalCacheTestResult {
        resolved_address: endpoint.to_string(),
        version: inspection.version.version,
        modules,
        relays,
    })
}

fn validate_host(raw: &str) -> Result<String, String> {
    let host = raw.trim().trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty()
        || host.len() > 253
        || !host
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
    {
        return Err(
            "Informe apenas um IPv4 ou hostname válido, sem protocolo ou caminho.".to_owned(),
        );
    }
    Ok(host)
}

#[cfg(test)]
mod tests {
    use crate::simulators::global_cache::{
        FakeGlobalCacheProfile, FakeGlobalCacheServer, FakeGlobalCacheServerConfig,
    };

    use super::{list_artnet_interfaces, test_global_cache_endpoint, validate_host};

    #[test]
    fn endpoint_host_rejects_urls_commands_and_empty_values() {
        assert_eq!(
            validate_host(" GC-DEVICE.local. ").unwrap(),
            "gc-device.local"
        );
        assert!(validate_host("http://192.0.2.20").is_err());
        assert!(validate_host("192.0.2.20\rsetstate,1:1,1").is_err());
        assert!(validate_host(" ").is_err());
    }

    #[test]
    fn artnet_interfaces_are_ipv4_and_have_stable_ids() {
        let interfaces = list_artnet_interfaces().unwrap();
        assert!(!interfaces.is_empty());
        assert!(
            interfaces
                .iter()
                .all(|interface| interface.id.contains('@') && !interface.ipv4.is_empty())
        );
    }

    #[tokio::test]
    async fn safe_endpoint_test_reads_identity_and_three_relays() {
        let server = FakeGlobalCacheServer::start(
            FakeGlobalCacheProfile::Ip2Cc,
            FakeGlobalCacheServerConfig::default(),
        )
        .await
        .unwrap();

        let result = test_global_cache_endpoint("127.0.0.1".to_owned(), server.addr().port())
            .await
            .unwrap();
        assert_eq!(result.version, "710-1001-05");
        assert_eq!(result.relays.len(), 3);
        assert!(result.relays.iter().all(|relay| !relay.state));
        assert_eq!(server.device().lock().await.setstate_count(), 0);
        server.stop().await.unwrap();
    }
}
