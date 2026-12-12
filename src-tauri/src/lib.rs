pub mod app_state;
mod commands;
pub mod config;
pub mod domain;
pub mod engine;
pub mod integrations;
pub mod safety;
pub mod simulators;

use tauri::{
    Manager,
    menu::{Menu, MenuItem},
    tray::TrayIconBuilder,
};
use tracing_subscriber::EnvFilter;

fn init_logging(data_dir: &std::path::Path) -> tracing_appender::non_blocking::WorkerGuard {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("gc_relay_bridge=info,tauri=warn"));
    let file_appender =
        tracing_appender::rolling::daily(data_dir.join("logs"), "gc-relay-bridge.log");
    let (writer, guard) = tracing_appender::non_blocking(file_appender);

    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(writer)
        .with_target(true)
        .compact()
        .try_init();
    guard
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .setup(|app| {
            use tauri_plugin_autostart::{MacosLauncher, ManagerExt};

            let data_dir = app.path().app_data_dir()?;
            let log_guard = init_logging(&data_dir);
            app.handle().plugin(tauri_plugin_autostart::init(
                MacosLauncher::LaunchAgent,
                None,
            ))?;
            let runtime = app_state::AppRuntime::load(data_dir)
                .map_err(|error| Box::<dyn std::error::Error>::from(error.to_string()))?;
            let initial_config = runtime.configuration_snapshot().config;
            if initial_config.runtime_preferences.start_with_user {
                let _ = app.autolaunch().enable();
            } else {
                let _ = app.autolaunch().disable();
            }
            let automation_tx = runtime.automation_input_sender();
            let artnet_service = integrations::artnet::runtime::ArtNetService::with_automation(
                automation_tx.clone(),
            );
            tauri::async_runtime::block_on(commands::apply_artnet_configuration(
                &artnet_service,
                &initial_config,
            ));
            app.manage(artnet_service);
            app.manage(integrations::midi::runtime::MidiService::with_automation(
                automation_tx,
            ));
            app.manage(log_guard);
            app.manage(runtime);

            let show = MenuItem::with_id(app, "show", "Mostrar", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &quit])?;
            TrayIconBuilder::with_id("main-tray")
                .icon(
                    app.default_window_icon()
                        .ok_or("default icon is unavailable")?
                        .clone(),
                )
                .tooltip("GC Relay Bridge")
                .menu(&menu)
                .show_menu_on_left_click(true)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        if let Some(window) = app.get_webview_window("main") {
                            let _ = window.unminimize();
                            let _ = window.show();
                            let _ = window.set_focus();
                        }
                    }
                    "quit" => {
                        let runtime = app.state::<app_state::AppRuntime>();
                        if runtime.mode() == domain::GlobalMode::Armed {
                            if let Some(window) = app.get_webview_window("main") {
                                let _ = window.show();
                                let _ = window.set_focus();
                            }
                        } else {
                            app.exit(0);
                        }
                    }
                    _ => {}
                })
                .build(app)?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let runtime = window.state::<app_state::AppRuntime>();
                if runtime.should_hide_on_close() {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_bootstrap_snapshot,
            commands::get_configuration_snapshot,
            commands::commit_configuration,
            commands::set_global_mode,
            commands::set_output_override,
            commands::acknowledge_output_recovery,
            commands::commissioning_set_output_state,
            commands::export_configuration,
            commands::create_support_package,
            commands::preview_configuration_import,
            commands::commit_configuration_import,
            commands::test_global_cache_endpoint,
            commands::list_artnet_interfaces,
            commands::start_artnet_monitor,
            commands::get_artnet_monitor_snapshot,
            commands::clear_artnet_monitor_highlights,
            commands::list_midi_ports,
            commands::connect_midi_port,
            commands::disconnect_midi_port,
            commands::get_midi_snapshot,
            commands::arm_midi_learn,
            commands::retry_midi_learn,
            commands::cancel_midi_learn,
            commands::confirm_midi_learn
        ])
        .run(tauri::generate_context!())
        .expect("failed to run GC Relay Bridge");
}
