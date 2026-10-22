#[cfg(desktop)]
mod commands;
#[cfg(desktop)]
mod logging;
#[cfg(desktop)]
mod method_perf;
#[cfg(desktop)]
mod model;
#[cfg(desktop)]
mod service;
#[cfg(desktop)]
pub mod settings;
#[cfg(desktop)]
mod setup;
#[cfg(desktop)]
mod startup_trace;
#[cfg(desktop)]
mod state;

#[cfg(desktop)]
use tauri::Emitter;
#[cfg(desktop)]
use tauri::Manager;
#[cfg(desktop)]
use tauri::menu::{MenuBuilder, MenuItemBuilder, SubmenuBuilder};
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
    let startup_timeline = startup_trace::StartupTimeline::new();
    startup_timeline.anchor();

    if let Err(error) = logging::init() {
        eprintln!("Qianlier logging already initialized or unavailable: {error}");
    }
    tracing::info!(
        target: "qianlier_runtime",
        version = env!("CARGO_PKG_VERSION"),
        "runtime.start desktop"
    );

    // Registered before build so webview IPC (on_page_load) can resolve the
    // state even though the setup hook has not run yet.
    let page_load_timeline = startup_timeline.clone();
    let app = tauri::Builder::default()
        .runtime(tauri_runtime_wry::Wry::default())
        .manage(startup_timeline.clone())
        .on_page_load(move |_webview, payload| {
            use tauri::webview::PageLoadEvent;
            match payload.event() {
                PageLoadEvent::Started => {
                    page_load_timeline.native("webview_load_started");
                }
                PageLoadEvent::Finished => {
                    page_load_timeline.native("webview_load_finished");
                }
            }
        })
        .plugin(tauri_plugin_tunnel::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_window_state::Builder::default().build())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .setup(move |app| {
            tracing::info!(target: "qianlier_runtime", "runtime.setup.start");
            startup_timeline.native("setup_start");
            setup::init_app(app, startup_timeline.clone())?;

            // Set native window title
            if let Some(window) = app.get_webview_window("main") {
                if let Err(e) = window.set_title("Qianlier — Traffic Inspector") {
                    tracing::warn!("Failed to set window title: {}", e);
                }
            }

            // ── System Tray ──
            // macOS menu bars render a monochrome *template* image: black
            // glyph + alpha, auto-tinted for light/dark mode at the standard
            // height. Ship a dedicated 22pt radar glyph (44px for Retina)
            // instead of the small colored app icon. Decode the PNG via
            // `from_bytes` (`Image::new` would expect raw RGBA pixels).
            let icon_bytes: &[u8] = include_bytes!("../icons/tray-template@2x.png");
            let show_hide = tauri::image::Image::from_bytes(icon_bytes)
                .map_err(|e| anyhow::anyhow!("failed to decode tray icon PNG: {e}"))?;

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
                // The shipped glyph is monochrome + alpha: let macOS tint it
                // for the active menu-bar appearance instead of rendering a
                // fixed black icon that disappears on dark menu bars.
                .icon_as_template(true)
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
            // Menu items carry accelerators and forward an `app-command` event
            // (or a mode/start/stop action) to the frontend; the frontend already
            // listens for `app-command` via the appCommands bridge.
            let file_clear = MenuItemBuilder::with_id("menu_clear", "Clear Sessions")
                .accelerator("CmdOrCtrl+L")
                .build(app)?;
            let file_export_har = MenuItemBuilder::with_id("menu_export_har", "Export HAR…")
                .accelerator("CmdOrCtrl+S")
                .build(app)?;
            let file_menu = SubmenuBuilder::new(app, "File")
                .item(&file_clear)
                .separator()
                .item(&file_export_har)
                .separator()
                .quit()
                .build()?;

            let capture_start = MenuItemBuilder::with_id("menu_start", "Start")
                .accelerator("CmdOrCtrl+Return")
                .build(app)?;
            let capture_stop = MenuItemBuilder::with_id("menu_stop", "Stop")
                .accelerator("CmdOrCtrl+.")
                .build(app)?;
            let mode_proxy = MenuItemBuilder::with_id("menu_mode_proxy", "Mode: Proxy")
                .accelerator("CmdOrCtrl+1")
                .build(app)?;
            let mode_capture = MenuItemBuilder::with_id("menu_mode_capture", "Mode: Capture")
                .accelerator("CmdOrCtrl+2")
                .build(app)?;
            let capture_menu = SubmenuBuilder::new(app, "Capture")
                .item(&capture_start)
                .item(&capture_stop)
                .separator()
                .item(&mode_proxy)
                .item(&mode_capture)
                .build()?;

            let view_search = MenuItemBuilder::with_id("menu_search", "Search…")
                .accelerator("CmdOrCtrl+F")
                .build(app)?;
            let view_toggle_tree = MenuItemBuilder::with_id("menu_toggle_tree", "Toggle Tree/List")
                .accelerator("CmdOrCtrl+T")
                .build(app)?;
            let view_clear_search = MenuItemBuilder::with_id("menu_clear_search", "Clear Search")
                .accelerator("CmdOrCtrl+K")
                .build(app)?;
            let view_replay = MenuItemBuilder::with_id("menu_replay", "Replay Selected")
                .accelerator("CmdOrCtrl+R")
                .build(app)?;
            let view_menu = SubmenuBuilder::new(app, "View")
                .item(&view_search)
                .item(&view_clear_search)
                .item(&view_toggle_tree)
                .item(&view_replay)
                .build()?;

            let cert_guide =
                MenuItemBuilder::with_id("menu_cert_guide", "Certificate Guide").build(app)?;
            let open_logs = MenuItemBuilder::with_id("menu_open_logs", "Open Logs").build(app)?;
            let help_menu = SubmenuBuilder::new(app, "Help")
                .item(&cert_guide)
                .item(&open_logs)
                .build()?;

            let menu = MenuBuilder::new(app)
                .item(&file_menu)
                .item(&capture_menu)
                .item(&view_menu)
                .item(&help_menu)
                .build()?;

            app.set_menu(menu)?;

            // Forward native menu activations to the frontend as events.
            app.on_menu_event(|app, event| {
                let id = event.id().as_ref();
                let emit = |payload: &str| {
                    if let Err(e) = app.emit("app-command", payload) {
                        tracing::debug!("Failed to emit app-command {payload}: {e}");
                    }
                };
                match id {
                    "menu_clear" => emit("clear-sessions"),
                    "menu_export_har" => emit("export-har"),
                    "menu_search" => emit("focus-search"),
                    "menu_clear_search" => emit("clear-search"),
                    "menu_toggle_tree" => emit("toggle-tree"),
                    "menu_replay" => emit("replay-selected"),
                    "menu_start" => emit("tray-action-start"),
                    "menu_stop" => emit("tray-action-stop"),
                    "menu_mode_proxy" => emit("mode-proxy"),
                    "menu_mode_capture" => emit("mode-capture"),
                    "menu_open_logs" => open_native_dir(
                        app,
                        crate::logging::log_directory(),
                        "Qianlier log directory is unavailable",
                    ),
                    // Navigate to the in-app CA actions (install / untrust /
                    // reset / export) instead of opening the raw CA folder.
                    "menu_cert_guide" => emit("cert-guide"),
                    _ => {}
                }
            });

            startup_timeline.native("setup_complete");
            tracing::info!(target: "qianlier_runtime", "runtime.setup.complete");
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::proxy::start_proxy,
            commands::proxy::stop_proxy,
            commands::proxy::get_proxy_status,
            commands::proxy::breakpoint_respond,
            commands::proxy::copy_cert_to_downloads,
            commands::proxy::save_text_file,
            commands::ca::get_ca_status,
            commands::ca::install_ca_trust,
            commands::ca::uninstall_ca_trust,
            commands::ca::reset_root_ca,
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
            commands::capture::start_capture,
            commands::capture::stop_capture,
            commands::capture::list_devices,
            commands::capture::activate_system_capture,
            commands::capture::get_system_capture_status,
            commands::vpn::start_vpn,
            commands::vpn::stop_vpn,
            commands::vpn::get_vpn_status,
            commands::system_proxy::get_system_proxy_status,
            commands::system_proxy::enable_system_proxy,
            commands::system_proxy::disable_system_proxy,
            commands::ssl_proxying::set_ssl_proxying_for_host,
            commands::tunnel::get_tunnel_gateway_status,
            commands::tunnel::get_local_lan_ip,
            commands::tunnel::start_tunnel_gateway,
            commands::tunnel::stop_tunnel_gateway,
            commands::tunnel::start_tunnel_pairing,
            commands::tunnel::confirm_tunnel_pairing,
            commands::tunnel::revoke_tunnel_device,
            commands::startup::startup_stage,
            commands::startup::get_perf_snapshot,
            commands::log::write_frontend_log,
        ])
        .build(tauri::generate_context!())
        .unwrap_or_else(|err| {
            tracing::error!(target: "qianlier_runtime", %err, "runtime.build_failed");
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

/// Open a directory in the platform file manager (Finder/Explorer). Used by
/// Help → Open Logs and Help → Certificate Guide.
#[cfg(desktop)]
fn open_native_dir(app: &tauri::AppHandle, path: Option<std::path::PathBuf>, unavailable: &str) {
    use tauri_plugin_notification::NotificationExt;
    use tauri_plugin_opener::OpenerExt;

    let Some(path) = path else {
        tracing::error!(target: "qianlier_runtime", "{unavailable}");
        let _ = app
            .notification()
            .builder()
            .title("Qianlier")
            .body(unavailable)
            .show();
        return;
    };
    if let Err(error) = app
        .opener()
        .open_path(path.to_string_lossy().into_owned(), None::<&str>)
    {
        let message = format!("Could not open {}: {error}", path.display());
        tracing::error!(target: "qianlier_runtime", %message, "runtime.open_dir_failed");
        let _ = app
            .notification()
            .builder()
            .title("Qianlier")
            .body(message)
            .show();
    }
}
