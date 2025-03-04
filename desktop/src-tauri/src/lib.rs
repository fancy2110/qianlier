mod connection;
mod context;
mod quic;
mod server;
mod tcp;
mod tunnel;
mod udp;

use byte_pool::BytePool;
use lazy_static::lazy_static;
use std::sync::Mutex;

use context::Runtime;
use server::{
    config::{Config, ServiceMode},
    event::ConnectEvent,
    Server,
};
use tauri::{ipc::Channel, AppHandle, Manager, WindowEvent};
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
fn connect(address: &str, port: u16) {
    debug!("connect to, {}", address);

    let mut rt = RUNTIME.lock().unwrap();
    let observer = match &rt.events {
        Some(flow) => flow,
        None => {
            error!("server not started");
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

    let config = Config::new(ip_addr, port, ServiceMode::Tcp);
    let mut server = Server::new(config);
    server.start().unwrap();

    rt.server = Some(server);
}

#[tauri::command]
async fn listen_to_channel(app: AppHandle, onEvent: Channel<ConnectEvent>) {
    // 处理 Channel 监听逻辑
    // 这里可以根据需求实现具体的逻辑
    event!(Level::INFO, "something happened");
    let mut rt = RUNTIME.lock().unwrap();
    rt.events = Some(onEvent);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            app.manage(AppState {
                isConnecting: false,
            });
            Ok(())
        })
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![connect, listen_to_channel])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
