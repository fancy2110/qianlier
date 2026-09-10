#[cfg(desktop)]
mod commands;
#[cfg(desktop)]
mod logging;
#[cfg(desktop)]
mod model;
#[cfg(desktop)]
mod service;
#[cfg(desktop)]
pub mod settings;
#[cfg(desktop)]
mod setup;
#[cfg(desktop)]
mod state;

#[cfg(desktop)]
use tauri::Emitter;
#[cfg(desktop)]
use tauri::Manager;
#[cfg(desktop)]
use tauri::menu::{MenuBuilder, SubmenuBuilder};
#[cfg(desktop)]
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};

#[cfg(mobile)]
#[tauri::mobile_entry_point]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_tunnel::init())
        .run(tauri::generate_context!())
        .unwrap_or_else(|err| {
            eprintln!("Fatal: failed to build Qianlier mobile client: {err}");
            std::process::exit(1);
        });
}

#[cfg(desktop)]
pub fn run() {
    if let Err(error) = logging::init() {
        eprintln!("Qianlier logging already initialized or unavailable: {error}");
    }
    tracing::info!(
        target: "qianlier_runtime",
        version = env!("CARGO_PKG_VERSION"),
        "runtime.start desktop"
    );

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_tunnel::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(|app| {
            tracing::info!(target: "qianlier_runtime", "runtime.setup.start");
            setup::init_app(app)?;

            // Set native window title
            if let Some(window) = app.get_webview_window("main") {
                if let Err(e) = window.set_title("Qianlier — Traffic Inspector") {
                    tracing::warn!("Failed to set window title: {}", e);
                }
            }

            // ── System Tray ──
            let icon_bytes: &[u8] = include_bytes!("../icons/icon.png");
            let show_hide = tauri::image::Image::new(icon_bytes, 32, 32);

            let tray_menu = SubmenuBuilder::new(app, "Qianlier")
                .text("show_hide", "Show/Hide")
                .separator()
                .text("tray_start", "Start Capture")
                .text("tray_stop", "Stop Capture")
                .separator()
                .text("tray_settings", "Settings")
                .text("tray_quit", "Quit")
                .build()?;

            let _tray = TrayIconBuilder::new()
                .icon(show_hide)
                .menu(&tray_menu)
                .tooltip("Qianlier — Traffic Inspector")
                .on_menu_event(|app, event| {
                    let id = event.id().as_ref();
                    match id {
                        "show_hide" => {
                            if let Some(window) = app.get_webview_window("main") {
                                if let Err(e) = if window.is_visible().unwrap_or(true) {
                                    window.hide()
                                } else {
                                    window.show()
                                } {
                                    tracing::warn!("Failed to toggle window visibility: {}", e);
                                }
                            }
                        }
                        "tray_start" => {
                            if let Err(e) = app.emit("tray-action", "start") {
                                tracing::debug!("Failed to emit tray-action: {}", e);
                            }
                        }
                        "tray_stop" => {
                            if let Err(e) = app.emit("tray-action", "stop") {
                                tracing::debug!("Failed to emit tray-action: {}", e);
                            }
                        }
                        "tray_settings" => {
                            if let Err(e) = app.emit("tray-action", "settings") {
                                tracing::debug!("Failed to emit tray-action: {}", e);
                            }
                        }
                        "tray_quit" => {
                            app.exit(0);
                        }
                        _ => {}
                    }
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        if let Some(window) = tray.app_handle().get_webview_window("main") {
                            if let Err(e) = window.show() {
                                tracing::warn!("Failed to show window: {}", e);
                            }
                            if let Err(e) = window.set_focus() {
                                tracing::warn!("Failed to focus window: {}", e);
                            }
                        }
                    }
                })
                .build(app)?;

            // ── Native Window Menu ──
            let file_menu = SubmenuBuilder::new(app, "File")
                .text("clear", "Clear Sessions")
                .separator()
                .text("import_pcap", "Import PCAP…")
                .text("export_har", "Export HAR…")
                .separator()
                .quit()
                .build()?;

            let capture_menu = SubmenuBuilder::new(app, "Capture")
                .text("start", "Start")
                .text("stop", "Stop")
                .separator()
                .text("mode_proxy", "Mode: Proxy")
                .text("mode_pcap", "Mode: PCAP")
                .text("mode_vpn", "Mode: VPN")
                .build()?;

            let view_menu = SubmenuBuilder::new(app, "View")
                .text("search", "Search…")
                .text("toggle_tree", "Toggle Tree/List")
                .text("clear_search", "Clear Search")
                .build()?;

            let help_menu = SubmenuBuilder::new(app, "Help")
                .text("cert_guide", "Certificate Guide")
                .text("open_logs", "Open Logs")
                .build()?;

            let menu = MenuBuilder::new(app)
                .item(&file_menu)
                .item(&capture_menu)
                .item(&view_menu)
                .item(&help_menu)
                .build()?;

            app.set_menu(menu)?;

            tracing::info!(target: "qianlier_runtime", "runtime.setup.complete");
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::proxy::start_proxy,
            commands::proxy::stop_proxy,
            commands::proxy::get_proxy_status,
            commands::proxy::breakpoint_respond,
            commands::proxy::copy_cert_to_downloads,
            commands::proxy::install_ca_trust,
            commands::proxy::replay_request,
            commands::traffic::get_traffic_records,
            commands::traffic::get_traffic_detail,
            commands::traffic::clear_traffic,
            commands::traffic::update_traffic_notes,
            commands::traffic::filter_traffic,
            commands::traffic::export_traffic_har,
            commands::traffic::import_traffic_har,
            commands::settings::get_settings,
            commands::settings::update_settings,
            commands::settings::set_network_mode,
            commands::pcap::start_capture,
            commands::pcap::stop_capture,
            commands::pcap::list_devices,
            commands::vpn::start_vpn,
            commands::vpn::stop_vpn,
            commands::vpn::get_vpn_status,
            commands::system_proxy::get_system_proxy_status,
            commands::system_proxy::enable_system_proxy,
            commands::system_proxy::disable_system_proxy,
            commands::tunnel::get_tunnel_gateway_status,
            commands::tunnel::start_tunnel_gateway,
            commands::tunnel::stop_tunnel_gateway,
            commands::tunnel::start_tunnel_pairing,
            commands::tunnel::confirm_tunnel_pairing,
            commands::tunnel::revoke_tunnel_device,
        ])
        .build(tauri::generate_context!())
        .unwrap_or_else(|err| {
            eprintln!("Fatal: failed to build Qianlier: {}", err);
            std::process::exit(1);
        });

    app.run(|app_handle, event| {
        if matches!(
            event,
            tauri::RunEvent::Exit | tauri::RunEvent::ExitRequested { .. }
        ) {
            tracing::info!(target: "qianlier_runtime", "runtime.exit.requested");
            if let Some(state) = app_handle.try_state::<crate::state::AppState>() {
                match state.system_proxy.lock() {
                    Ok(mut manager) => {
                        if let Err(error) = manager.restore() {
                            tracing::error!(
                                "Failed to restore system proxy during exit: {}",
                                error
                            );
                        }
                    }
                    Err(error) => {
                        tracing::error!("Failed to lock system proxy during exit: {}", error)
                    }
                }
            }
        }
    });
}
