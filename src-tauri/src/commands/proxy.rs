use tauri::State;
use crate::state::AppState;

#[tauri::command]
pub async fn start_proxy(state: State<'_, AppState>) -> Result<(), String> {
    let mut service = state.service.lock().await;
    service.connect().map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn stop_proxy(state: State<'_, AppState>) -> Result<(), String> {
    let mut service = state.service.lock().await;
    service.disconnect();
    Ok(())
}

#[tauri::command]
pub async fn get_proxy_status(state: State<'_, AppState>) -> Result<String, String> {
    let service = state.service.lock().await;
    Ok(format!("{:?}", service.status()))
}

#[tauri::command]
pub async fn copy_cert_to_downloads(state: State<'_, AppState>) -> Result<String, String> {
    // TODO: 实现 CA 证书复制逻辑
    Ok("CA cert path placeholder".to_string())
}
