use tauri::State;

use crate::service::system_proxy::SystemProxyStatus;
use crate::state::AppState;

/// Run the std-mutex-guarded manager off the async main thread: each manager
/// call shells out to `/usr/sbin/networksetup` several times, which would
/// otherwise freeze the UI (and the switch animation) for hundreds of ms.
async fn with_manager<T, F>(state: &State<'_, AppState>, action: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(
            &mut crate::service::system_proxy::SystemProxyManager,
            crate::settings::DaoSettings,
        ) -> Result<T, String>
        + Send
        + 'static,
{
    let manager = state.system_proxy.clone();
    let settings = state.settings.lock().await.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut guard = manager.lock().map_err(|error| error.to_string())?;
        action(&mut guard, settings)
    })
    .await
    .map_err(|error| error.to_string())?
}

#[tauri::command]
pub async fn get_system_proxy_status(
    state: State<'_, AppState>,
) -> Result<SystemProxyStatus, String> {
    with_manager(&state, |manager, settings| {
        let endpoint = crate::service::system_proxy::AppliedProxyEndpoint {
            host: "127.0.0.1".to_string(),
            http_port: settings.http_port.unwrap_or(8080),
            https_port: settings.https_port.unwrap_or(8443),
        };
        manager
            .status_for(Some(&endpoint))
            .map_err(|error| error.to_string())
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
    with_manager(&state, move |manager, _settings| {
        manager
            .enable(&service, "127.0.0.1", http_port, https_port)
            .map_err(|error| error.to_string())
    })
    .await
}

#[tauri::command]
pub async fn disable_system_proxy(state: State<'_, AppState>) -> Result<(), String> {
    with_manager(&state, |manager, _settings| {
        manager.restore().map_err(|error| error.to_string())
    })
    .await
}
