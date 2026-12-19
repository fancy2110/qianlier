use tracing::warn;

use crate::service::system_proxy::SystemProxyStatus;
use crate::state::AppState;

/// Run the std-mutex-guarded manager off the async main thread: each manager
/// call shells out to `/usr/sbin/networksetup` several times, which would
/// otherwise freeze the UI (and the switch animation) for hundreds of ms.
async fn with_manager<T, F>(state: &AppState, action: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(&mut crate::service::system_proxy::SystemProxyManager) -> Result<T, String>
        + Send
        + 'static,
{
    let manager = state.system_proxy.clone();
    tokio::task::spawn_blocking(move || {
        let mut guard = manager
            .lock()
            .inspect_err(|error| {
                warn!(target: "qianlier_ipc", command = "system_proxy", %error, "ipc.lock_poisoned");
            })
            .map_err(|error| error.to_string())?;
        action(&mut guard)
    })
    .await
    .map_err(|error| error.to_string())?
}

pub async fn get_system_proxy_status(state: &AppState) -> Result<SystemProxyStatus, String> {
    system_proxy_snapshot(None, state).await.map(|v| v.0)
}

pub async fn get_system_proxy_status_for_service(
    service: String,
    state: &AppState,
) -> Result<SystemProxyStatus, String> {
    system_proxy_snapshot(Some(service), state)
        .await
        .map(|v| v.0)
}

/// Keep the diagnosed port and status from the same service generation.
pub async fn system_proxy_snapshot(
    service: Option<String>,
    state: &AppState,
) -> Result<(SystemProxyStatus, Option<u16>), String> {
    let owner = state.service.clone().lock_owned().await;
    with_manager(state, move |manager| {
        let port = owner.running_http_port();
        let endpoint = port.map(
            |http_port| crate::service::system_proxy::AppliedProxyEndpoint {
                host: "127.0.0.1".to_string(),
                http_port,
            },
        );
        let mut status = manager
            .status_for_service(service.as_deref(), endpoint.as_ref())
            .map_err(|error| error.to_string())?;
        status.diagnostics.endpoint_ready &= port.is_some_and(|p| {
            status
                .managed
                .as_ref()
                .is_none_or(|m| m.web.port == p && m.secure_web.port == p)
        });
        Ok((status, port))
    })
    .await
}

pub async fn enable_system_proxy(
    service: String,
    state: &AppState,
) -> Result<SystemProxyStatus, String> {
    enable_for_listener(service, None, state).await
}

/// Revalidate the port the user saw and keep the service alive during the
/// blocking transaction, even if the UI drops its async command.
pub async fn enable_for_listener(
    service: String,
    expected: Option<u16>,
    state: &AppState,
) -> Result<SystemProxyStatus, String> {
    let owner = state.service.clone().lock_owned().await;
    with_manager(state, move |manager| {
        let port = owner.running_http_port().ok_or("Start the HTTP proxy first")?;
        if expected.is_some_and(|expected| expected != port) {
            return Err("The running proxy port changed. Refresh and retry.".into());
        }
        manager.enable(&service, "127.0.0.1", port).map_err(|error| {
            warn!(target: "qianlier_ipc", command = "enable_system_proxy", %service, %error, "ipc.command.failed");
            error.to_string()
        })
    })
    .await
}

pub async fn disable_system_proxy(state: &AppState) -> Result<(), String> {
    with_manager(state, |manager| {
        manager.restore().map_err(|error| {
            warn!(target: "qianlier_ipc", command = "disable_system_proxy", %error, "ipc.command.failed");
            error.to_string()
        })
    })
    .await
}
