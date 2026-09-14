use tauri::State;

use crate::service::system_proxy::SystemProxyStatus;
use crate::state::AppState;

/// Run the std-mutex-guarded manager off the async main thread: each manager
/// call shells out to `/usr/sbin/networksetup` several times, which would
/// otherwise freeze the UI (and the switch animation) for hundreds of ms.
async fn with_manager<T, F>(state: &State<'_, AppState>, action: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&mut crate::service::system_proxy::SystemProxyManager) -> Result<T, String>
        + Send
        + 'static,
{
    let manager = state.system_proxy.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut guard = manager.lock().map_err(|error| error.to_string())?;
        action(&mut guard)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn get_system_proxy_status(
    state: State<'_, AppState>,
) -> Result<SystemProxyStatus, String> {
    with_manager(&state, |manager| {
        manager.status().map_err(|error| error.to_string())
    })
    .await
}

#[tauri::command]
pub async fn enable_system_proxy(
    service: String,
    state: State<'_, AppState>,
) -> Result<SystemProxyStatus, String> {
    let (http_port, https_port) = {
        let settings = state.settings.lock().await.clone();
        (
            settings.http_port.unwrap_or(8080),
            settings.https_port.unwrap_or(8443),
        )
    };
    with_manager(&state, move |manager| {
        manager
            .enable(&service, "127.0.0.1", http_port, https_port)
            .map_err(|error| error.to_string())
    })
    .await
}

#[tauri::command]
pub async fn disable_system_proxy(state: State<'_, AppState>) -> Result<(), String> {
    with_manager(&state, |manager| {
        manager.restore().map_err(|error| error.to_string())
    })
    .await
}
