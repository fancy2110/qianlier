use tauri::State;

use crate::service::system_proxy::SystemProxyStatus;
use crate::state::AppState;

#[tauri::command]
pub fn get_system_proxy_status(state: State<'_, AppState>) -> Result<SystemProxyStatus, String> {
    state
        .system_proxy
        .lock()
        .map_err(|error| error.to_string())?
        .status()
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn enable_system_proxy(
    service: String,
    state: State<'_, AppState>,
) -> Result<SystemProxyStatus, String> {
    let settings = state.settings.lock().await.clone();
    let http_port = settings.http_port.unwrap_or(8080);
    let https_port = settings.https_port.unwrap_or(8443);
    state
        .system_proxy
        .lock()
        .map_err(|error| error.to_string())?
        .enable(&service, "127.0.0.1", http_port, https_port)
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub fn disable_system_proxy(state: State<'_, AppState>) -> Result<(), String> {
    state
        .system_proxy
        .lock()
        .map_err(|error| error.to_string())?
        .restore()
        .map_err(|error| error.to_string())
}
