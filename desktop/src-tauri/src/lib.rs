mod connection;
mod context;
mod quic;
mod server;
mod tcp;
mod tunnel;
mod udp;

use anyhow::Result;
use byte_pool::BytePool;
use lazy_static::lazy_static;
use std::sync::Mutex;

use context::Runtime;
use server::{
    config::{Config, ServiceMode, DEFAULT_CERT_FILE, DEFAULT_KEY_FILE},
    event::ConnectEvent,
    Server,
};
use tauri::{ipc::Channel, path::BaseDirectory, AppHandle, Manager, WindowEvent};
use tracing::{debug, error, event, info, Level};

// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
struct AppState {
    // 应用状态
    isConnecting: bool,
}

static RUNTIME: Mutex<Runtime> = Mutex::new(Runtime::new());

lazy_static! {
    static ref BUFFER_POOL: BytePool::<Vec<u8>> = BytePool::<Vec<u8>>::new();
}

/**
 * start proxy server
 */
#[tauri::command]
fn connect(app: AppHandle, address: &str, port: u16) {
    debug!("connect to, {}", address);

    let mut rt = RUNTIME.lock().unwrap();
    let observer = match &rt.events {
        Some(flow) => flow,
        None => {
            error!("server is not prepared");
            return;
        }
    };

    let ip_addr = match address.parse::<std::net::IpAddr>() {
        Ok(ip) => ip,
        Err(e) => {
            error!("invalid ip address: {}", e);
            observer
                .send(ConnectEvent::Failed {
                    msg: "invalid ip address".to_string(),
                })
                .unwrap();
            return;
        }
    };

    let resolver = app.path();
    info!("resources path: {:?}", resolver.config_dir().unwrap());
    let crt_path = resolver
        .resolve(DEFAULT_CERT_FILE, BaseDirectory::Resource)
        .unwrap();
    let key_path = resolver
        .resolve(DEFAULT_KEY_FILE, BaseDirectory::Resource)
        .unwrap();

    let config = Config::new(ip_addr, port, crt_path, key_path, ServiceMode::Tcp);
    let mut server = Server::new(config);
    match server.start() {
        Ok(_) => {
            rt.server = Some(server);
        }
        Err(_err) => {
            observer
                .send(ConnectEvent::Failed {
                    msg: format!("failed to start server, {:?}", _err),
                })
                .unwrap();
        }
    }
}

#[tauri::command]
async fn listen_to_channel(app: AppHandle, on_event: Channel<ConnectEvent>) {
    // 处理 Channel 监听逻辑
    // 这里可以根据需求实现具体的逻辑
    event!(Level::INFO, "something happened");
    let mut rt = RUNTIME.lock().unwrap();
    rt.events = Some(on_event);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            app.manage(AppState {
                isConnecting: false,
            });

            #[cfg(debug_assertions)] // only include this code on debug builds
            {
                let window = app.get_webview_window("main").unwrap();
                window.open_devtools();
            }
            Ok(())
        })
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![connect, listen_to_channel])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
