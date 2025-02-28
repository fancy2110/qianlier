mod server;

use std::sync::Mutex;

use server::ConnectEvent;
use tauri::{ipc::Channel, AppHandle, Manager, WindowEvent};
use tracing::{debug, error, event, info, Level};

// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/
struct AppState {
    // 应用状态
    isConnecting: bool,
}

struct Runtime {
    serverEventChannel: Option<Channel<ConnectEvent>>,
}

static runtime: Mutex<Runtime> = Mutex::new(Runtime {
    serverEventChannel: None,
});

#[tauri::command]
fn connect(name: &str, port: u32) {
    debug!("connect to, {}:{}", name, port);
    let rt = runtime.lock().unwrap();
    if let Some(flow) = &rt.serverEventChannel {
        flow.send(ConnectEvent::Started {
            host: name.to_string(),
            port: port,
        })
        .unwrap();
    } else {
        error!("server not started");
    }
}

// In an event handler:
fn on_window_event(event: WindowEvent) {
    // Get a handle to the app so we can get the global state.
    // let app_handle = event.app_handle();
    // let state = app_handle.state::<Mutex<AppState>>();

    // // Lock the mutex to mutably access the state.
    // let mut state = state.lock().unwrap();
    // state.counter += 1;
}

#[tauri::command]
async fn listen_to_channel(app: AppHandle, onEvent: Channel<ConnectEvent>) {
    // 处理 Channel 监听逻辑
    // 这里可以根据需求实现具体的逻辑
    event!(Level::INFO, "something happened");
    let mut rt = runtime.lock().unwrap();
    rt.serverEventChannel = Some(onEvent);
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
