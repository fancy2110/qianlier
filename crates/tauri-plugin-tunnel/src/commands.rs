use tauri::{AppHandle, Runtime, command};

use crate::{NetworkStatus, Result, TunnelExt, TunnelStatus};

// ── Original commands ──

#[command]
pub(crate) async fn start<R: Runtime>(app: AppHandle<R>) -> Result<TunnelStatus> {
    app.tunnel().start()
}

#[command]
pub(crate) async fn stop<R: Runtime>(app: AppHandle<R>) -> Result<TunnelStatus> {
    app.tunnel().stop()
}

#[command]
pub(crate) async fn status<R: Runtime>(app: AppHandle<R>) -> Result<TunnelStatus> {
    app.tunnel().status()
}

#[command]
pub(crate) async fn network_status<R: Runtime>(app: AppHandle<R>) -> Result<NetworkStatus> {
    tracing::debug!("tunnel: command network_status received");
    let result = app.tunnel().network_status();
    match &result {
        Ok(status) => tracing::info!(
            "tunnel: command network_status → {} IPs, {} networks",
            status.device_ips.len(),
            status.device_networks.len()
        ),
        Err(e) => tracing::error!("tunnel: command network_status failed: {}", e),
    }
    result
}

// ── New commands for mobile pairing ──

/// Pair a mobile device with the desktop gateway.
///
/// This authorises a device to connect via the tunnel. In P0 the device
/// is automatically authorised; P1 adds a pairing handshake.
#[command]
pub(crate) async fn pair<R: Runtime>(
    app: AppHandle<R>,
    params: crate::models::PairParams,
) -> Result<crate::models::PairResult> {
    app.tunnel().pair(params)
}

/// Connect the mobile tunnel to the desktop gateway.
///
/// Available on Android only; desktop returns unsupported.
#[command]
pub(crate) async fn connect_to_tunnel<R: Runtime>(
    app: AppHandle<R>,
    params: crate::models::ConnectParams,
) -> Result<TunnelStatus> {
    app.tunnel().connect_to_tunnel(params)
}

/// Disconnect the mobile tunnel.
#[command]
pub(crate) async fn disconnect<R: Runtime>(app: AppHandle<R>) -> Result<TunnelStatus> {
    app.tunnel().disconnect()
}

/// List paired devices.
#[command]
pub(crate) async fn list_devices<R: Runtime>(
    app: AppHandle<R>,
) -> Result<Vec<crate::models::DeviceInfo>> {
    app.tunnel().list_devices()
}

/// List active tunnel sessions.
#[command]
pub(crate) async fn list_sessions<R: Runtime>(
    app: AppHandle<R>,
) -> Result<Vec<crate::models::SessionInfo>> {
    app.tunnel().list_sessions()
}
