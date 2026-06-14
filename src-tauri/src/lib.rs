mod commands;
mod state;
mod model;
mod service;
mod setup;
pub mod settings;

use tauri::Manager;

pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            setup::init_app(app)?;
            // Set native window title via Tauri API
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.set_title("Qianlier — Traffic Inspector");
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::proxy::start_proxy,
            commands::proxy::stop_proxy,
            commands::proxy::get_proxy_status,
            commands::proxy::breakpoint_respond,
            commands::proxy::copy_cert_to_downloads,
            commands::proxy::replay_request,
            commands::traffic::get_traffic_records,
            commands::traffic::get_traffic_detail,
            commands::traffic::clear_traffic,
            commands::traffic::filter_traffic,
            commands::settings::get_settings,
            commands::settings::update_settings,
            commands::pcap::start_capture,
            commands::pcap::stop_capture,
            commands::pcap::list_devices,
            commands::vpn::start_vpn,
            commands::vpn::stop_vpn,
            commands::vpn::get_vpn_status,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
