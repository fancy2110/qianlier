use serde::{Deserialize, Serialize};
use std::net::{IpAddr, UdpSocket};
use std::sync::Arc;
use tauri::State;
use tracing::{debug, info, warn};
use tunnel_core::types::DeviceId;
use tunnel_gateway::SessionManager;

/// Best-effort primary LAN IPv4 address for this machine.
///
/// Opening a UDP socket and `connect`ing to a remote address does not send any
/// traffic; it only makes the OS pick the local interface that would route to
/// it, which we read back. Returns `None` when no suitable interface exists
/// (offline, loopback-only, unusual routing). No new dependency is required.
pub fn detect_lan_ipv4() -> Option<std::net::Ipv4Addr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("8.8.8.8:80").ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(v4) if !v4.is_loopback() && !v4.is_link_local() => Some(v4),
        _ => None,
    }
}

use crate::service::tunnel::{BindPolicy, TunnelGatewayState, TunnelService};

// ---------------------------------------------------------------------------
// DTOs
// ---------------------------------------------------------------------------

#[derive(Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/lib/types/generated/tunnel.ts")]
pub struct TunnelDeviceDto {
    device_id: String,
    device_name: String,
    connected: bool,
    // IPC serializes integers as JSON numbers (safe for byte/stream counts
    // well below 2^53); match the handwritten mirror's `number` type.
    #[ts(type = "number")]
    bytes_received: u64,
    #[ts(type = "number")]
    bytes_sent: u64,
    #[ts(type = "number")]
    active_streams: u64,
}

#[derive(Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/lib/types/generated/tunnel.ts")]
pub struct TunnelGatewayStatusDto {
    state: String,
    host: String,
    port: u16,
    devices: Vec<TunnelDeviceDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    error: Option<String>,
}

#[derive(Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
#[ts(export, export_to = "../../src/lib/types/generated/tunnel.ts")]
pub struct PairingSessionDto {
    code: String,
    #[ts(type = "number")]
    expires_in_secs: u64,
    #[ts(optional)]
    device_name: Option<String>,
}

#[derive(Deserialize, ts_rs::TS)]
#[ts(export, export_to = "../../src/lib/types/generated/tunnel.ts")]
pub struct StartTunnelGatewayInput {
    host: String,
    port: u16,
}

#[derive(Deserialize, ts_rs::TS)]
#[ts(export, export_to = "../../src/lib/types/generated/tunnel.ts")]
pub struct ConfirmPairingInput {
    code: String,
    #[serde(rename = "deviceId")]
    #[ts(rename = "deviceId")]
    device_id: String,
    #[serde(rename = "deviceName")]
    #[ts(rename = "deviceName")]
    device_name: String,
    #[serde(rename = "publicKeyHex")]
    #[ts(rename = "publicKeyHex", optional)]
    public_key_hex: Option<String>,
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn build_status_dto(
    service: &TunnelService,
    sessions: &Arc<SessionManager>,
) -> TunnelGatewayStatusDto {
    let state = service.state();
    let active = sessions.active_sessions();
    let pairings = sessions.active_pairings();
    let display_state = match state {
        TunnelGatewayState::Listening
        | TunnelGatewayState::Pairing
        | TunnelGatewayState::Connected
            if !active.is_empty() =>
        {
            TunnelGatewayState::Connected
        }
        TunnelGatewayState::Listening | TunnelGatewayState::Pairing if !pairings.is_empty() => {
            TunnelGatewayState::Pairing
        }
        _ => state,
    };
    let bind_policy = service.bind_policy();
    let devices = sessions
        .authorized_devices()
        .into_iter()
        .map(|device| {
            let session = active.iter().find(|s| s.device_id == device.device_id.0);
            TunnelDeviceDto {
                device_id: device.device_id.0,
                device_name: device.device_name,
                connected: session.is_some(),
                bytes_received: session.map_or(0, |v| v.bytes_recv),
                bytes_sent: session.map_or(0, |v| v.bytes_sent),
                active_streams: session.map_or(0, |v| v.active_streams),
            }
        })
        .collect();

    TunnelGatewayStatusDto {
        state: display_state.as_str().to_string(),
        host: display_host(&bind_policy),
        port: bind_policy.port,
        devices,
        error: (state == TunnelGatewayState::Failed)
            .then(|| "Gateway encountered an error".to_string()),
    }
}

fn display_host(bind_policy: &BindPolicy) -> String {
    if bind_policy.host != "0.0.0.0" {
        return bind_policy.host.clone();
    }

    std::net::UdpSocket::bind("0.0.0.0:0")
        .and_then(|socket| {
            socket.connect("1.1.1.1:80")?;
            socket.local_addr()
        })
        .map(|address| address.ip().to_string())
        .unwrap_or_else(|_| "127.0.0.1".to_string())
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn get_tunnel_gateway_status(
    service: State<'_, Arc<TunnelService>>,
    sessions: State<'_, Arc<SessionManager>>,
) -> Result<TunnelGatewayStatusDto, String> {
    debug!(target: "qianlier_tunnel", "ipc.tunnel_gateway.status");
    Ok(build_status_dto(&service, &sessions))
}

#[tauri::command]
pub async fn get_local_lan_ip() -> Option<String> {
    debug!(target: "qianlier_tunnel", "ipc.local_lan_ip");
    detect_lan_ipv4().map(|ip| ip.to_string())
}

#[tauri::command]
pub async fn start_tunnel_gateway(
    input: StartTunnelGatewayInput,
    service: State<'_, Arc<TunnelService>>,
    sessions: State<'_, Arc<SessionManager>>,
) -> Result<TunnelGatewayStatusDto, String> {
    info!(
        target: "qianlier_tunnel",
        host = %input.host,
        port = input.port,
        "ipc.tunnel_gateway.start"
    );
    let bind_policy = BindPolicy {
        host: input.host.trim().to_string(),
        port: input.port,
    };
    service.set_bind_policy(bind_policy).map_err(|e| {
        warn!(target: "qianlier_ipc", command = "start_tunnel_gateway", error = %e, "ipc.command.failed");
        format!("Invalid gateway bind address: {}", e)
    })?;
    service.start().await.map_err(|e| {
        warn!(target: "qianlier_ipc", command = "start_tunnel_gateway", error = %e, "ipc.command.failed");
        format!("Failed to start gateway: {}", e)
    })?;
    Ok(build_status_dto(&service, &sessions))
}

#[tauri::command]
pub async fn stop_tunnel_gateway(
    service: State<'_, Arc<TunnelService>>,
    sessions: State<'_, Arc<SessionManager>>,
) -> Result<TunnelGatewayStatusDto, String> {
    info!(target: "qianlier_tunnel", "ipc.tunnel_gateway.stop");
    service.stop().await;
    Ok(build_status_dto(&service, &sessions))
}

#[tauri::command]
pub async fn start_tunnel_pairing(
    service: State<'_, Arc<TunnelService>>,
    sessions: State<'_, Arc<SessionManager>>,
) -> Result<PairingSessionDto, String> {
    info!(target: "qianlier_tunnel", "ipc.tunnel_pairing.start");
    match service.state() {
        TunnelGatewayState::Listening
        | TunnelGatewayState::Pairing
        | TunnelGatewayState::Connected => {}
        state => {
            warn!(
                target: "qianlier_tunnel",
                state = state.as_str(),
                "ipc.tunnel_pairing.rejected_gateway_not_listening"
            );
            return Err(format!(
                "Gateway must be listening before pairing (current: {})",
                state.as_str()
            ));
        }
    }
    let session = sessions.start_pairing();
    let elapsed = session
        .expires_at
        .checked_duration_since(std::time::Instant::now())
        .unwrap_or_default();
    info!(
        target: "qianlier_tunnel",
        expires_in_secs = elapsed.as_secs(),
        "ipc.tunnel_pairing.created"
    );
    Ok(PairingSessionDto {
        code: session.code,
        expires_in_secs: elapsed.as_secs(),
        device_name: session.device_name,
    })
}

#[tauri::command]
pub async fn confirm_tunnel_pairing(
    input: ConfirmPairingInput,
    sessions: State<'_, Arc<SessionManager>>,
) -> Result<TunnelDeviceDto, String> {
    info!(
        target: "qianlier_tunnel",
        device_id = %input.device_id,
        device_name = %input.device_name,
        has_public_key = input.public_key_hex.as_ref().is_some_and(|value| !value.is_empty()),
        "ipc.tunnel_pairing.confirm"
    );
    let device_id = DeviceId(input.device_id.clone());
    let info = sessions
        .confirm_pairing(
            &input.code,
            device_id.clone(),
            input.device_name.clone(),
            input.public_key_hex.clone(),
        )
        .map_err(|e| {
            warn!(target: "qianlier_ipc", command = "confirm_tunnel_pairing", device_id = %input.device_id, error = %e, "ipc.command.failed");
            format!("Pairing failed: {}", e)
        })?;

    Ok(TunnelDeviceDto {
        device_id: info.device_id.0,
        device_name: info.device_name,
        connected: false,
        bytes_received: 0,
        bytes_sent: 0,
        active_streams: 0,
    })
}

#[tauri::command]
pub async fn revoke_tunnel_device(
    device_id: String,
    sessions: State<'_, Arc<SessionManager>>,
) -> Result<(), String> {
    let trimmed = device_id.trim();
    if trimmed.is_empty() {
        warn!(target: "qianlier_tunnel", "ipc.tunnel_device.revoke.rejected_empty_id");
        return Err("Device ID is required".to_string());
    }
    info!(
        target: "qianlier_tunnel",
        device_id = %trimmed,
        "ipc.tunnel_device.revoke"
    );
    sessions.revoke_device(&DeviceId(trimmed.to_string()));
    Ok(())
}
