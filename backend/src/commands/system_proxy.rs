use tracing::warn;

use crate::service::system_proxy::SystemProxyStatus;
use crate::state::AppState;

/// Run the std-mutex-guarded manager off the async main thread: each manager
/// call shells out to `/usr/sbin/networksetup` several times, which would
/// otherwise freeze the UI (and the switch animation) for hundreds of ms.
async fn with_manager<T, F>(state: &AppState, action: F) -> Result<T, String>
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
    tokio::task::spawn_blocking(move || {
        let mut guard = manager
            .lock()
            .inspect_err(|error| {
                warn!(target: "qianlier_ipc", command = "system_proxy", %error, "ipc.lock_poisoned");
            })
            .map_err(|error| error.to_string())?;
        action(&mut guard, settings)
    })
    .await
    .map_err(|error| error.to_string())?
}

pub async fn get_system_proxy_status(state: &AppState) -> Result<SystemProxyStatus, String> {
    selected_status(None, state).await
}

pub async fn get_system_proxy_status_for_service(
    service: String,
    state: &AppState,
) -> Result<SystemProxyStatus, String> {
    selected_status(Some(service), state).await
}

async fn selected_status(
    service: Option<String>,
    state: &AppState,
) -> Result<SystemProxyStatus, String> {
    with_manager(state, move |manager, settings| {
        let endpoint = crate::service::system_proxy::AppliedProxyEndpoint {
            host: "127.0.0.1".to_string(),
            http_port: settings.http_port.unwrap_or(8080),
        };
        manager.status_for_service(service.as_deref(), Some(&endpoint)).map_err(|error| {
            warn!(target: "qianlier_ipc", command = "get_system_proxy_status", %error, "ipc.command.failed");
            error.to_string()
        })
    })
    .await
}

pub async fn enable_system_proxy(
    service: String,
    state: &AppState,
) -> Result<SystemProxyStatus, String> {
    with_manager(state, move |manager, settings| {
        let http_port = settings.http_port.unwrap_or(8080);
        manager.enable(&service, "127.0.0.1", http_port).map_err(|error| {
            warn!(target: "qianlier_ipc", command = "enable_system_proxy", %service, %error, "ipc.command.failed");
            error.to_string()
        })
    })
    .await
}

pub async fn disable_system_proxy(state: &AppState) -> Result<(), String> {
    with_manager(state, |manager, _settings| {
        manager.restore().map_err(|error| {
            warn!(target: "qianlier_ipc", command = "disable_system_proxy", %error, "ipc.command.failed");
            error.to_string()
        })
    })
    .await
}
