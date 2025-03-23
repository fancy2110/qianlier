mod command;
mod connection;
mod context;
mod quic;
mod tcp;
mod tunnel;
mod udp;

use byte_pool::BytePool;
use context::Runtime;
use lazy_static::lazy_static;
use std::sync::Mutex;

use command::server::*;
use tauri::Manager;
use tracing::{debug, info};

lazy_static! {
    pub static ref RUNTIME: Mutex<Runtime> = Mutex::new(Runtime::new());
    static ref BUFFER_POOL: BytePool::<Vec<u8>> = BytePool::<Vec<u8>>::new();
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_window_state::Builder::new().build())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_store::Builder::new().build())
        .plugin(tauri_plugin_os::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let resolver = app.handle().path();
            info!(
                "app steup with resources path: {:?}",
                resolver.config_dir().unwrap()
            );

            let mut rt = RUNTIME.lock().unwrap();
            rt.init(app.handle());

            #[cfg(debug_assertions)] // only include this code on debug builds
            {
                let window = app.get_webview_window("main").unwrap();
                window.open_devtools();
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            save_config,
            connect,
            listen_to_channel
        ])
        .build(tauri::generate_context!());
    if let Ok(app) = app {
        app.run(|_, event| {
            debug!("app is running, handle event: {:?}", event);
        });
    } else {
        panic!("error while running tauri application")
    }
}
