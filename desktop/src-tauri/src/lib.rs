mod server;

use server::ConnectEvent;
use tauri::{ipc::Channel, AppHandle};

// Learn more about Tauri commands at https://tauri.app/develop/calling-rust/

#[tauri::command]
fn greet(name: &str) -> String {
    format!("Hello, {}! You've been greeted from Rust!", name)
}

#[tauri::command]
async fn listen_to_channel(app: AppHandle, onEvent: Channel<ConnectEvent<'_>>) {
    // 处理 Channel 监听逻辑
    // 这里可以根据需求实现具体的逻辑
    println!("Listening to channel...");
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![greet, listen_to_channel])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
