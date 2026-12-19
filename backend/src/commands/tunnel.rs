use serde::{Deserialize, Serialize};
use std::net::{IpAddr, UdpSocket};

use tracing::{debug, info, warn};
use tunnel_core::types::DeviceId;
use tunnel_gateway::SessionManager;
pub use tunnel_gateway::session_manager::RegistryError;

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

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TunnelDeviceDto {
    #[serde(skip)]
    pub paired_at: String,
    #[serde(skip)]
    pub session_count: usize,
    pub device_id: String,
    pub device_name: String,
    pub connected: bool,
    // IPC serializes integers as JSON numbers (safe for byte/stream counts
    // well below 2^53); match the handwritten mirror's `number` type.
    pub bytes_received: u64,
    pub bytes_sent: u64,
    pub active_streams: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TunnelGatewayStatusDto {
    #[serde(skip)]
    pub unsaved_devices: bool,
    pub state: String,
    pub host: String,
    pub port: u16,
    pub devices: Vec<TunnelDeviceDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingSessionDto {
    /// Native views use the precise deadline for countdown and scoped cancellation.
    #[serde(skip)]
    pub expires_at: std::time::Instant,
    pub code: String,
    pub expires_in_secs: u64,
    pub device_name: Option<String>,
}

#[derive(Deserialize)]
pub struct StartTunnelGatewayInput {
    pub host: String,
    pub port: u16,
}

#[derive(Deserialize)]
pub struct ConfirmPairingInput {
    pub code: String,
    #[serde(rename = "deviceId")]
    pub device_id: String,
    #[serde(rename = "deviceName")]
    pub device_name: String,
    #[serde(rename = "publicKeyHex")]
    pub public_key_hex: Option<String>,
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn build_status_dto(service: &TunnelService, sessions: &SessionManager) -> TunnelGatewayStatusDto {
    let mut status = bound_gateway_status(service, sessions);
    status.host = display_host(status.host);
    status
}

/// Native views need the actual bind policy, independently of LAN discovery.
pub fn bound_gateway_status(
    service: &TunnelService,
    sessions: &SessionManager,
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
            let sessions = active
                .iter()
                .filter(|s| s.device_id == device.device_id.0)
                .collect::<Vec<_>>();
            let connected = !sessions.is_empty();
            let (bytes_received, bytes_sent, active_streams) =
                sessions
                    .iter()
                    .fold((0u64, 0u64, 0u64), |(recv, sent, streams), s| {
                        (
                            recv.saturating_add(s.bytes_recv),
                            sent.saturating_add(s.bytes_sent),
                            streams.saturating_add(s.active_streams),
                        )
                    });
            TunnelDeviceDto {
                paired_at: device.paired_at.to_rfc3339(),
                session_count: sessions.len(),
                device_id: device.device_id.0,
                device_name: device.device_name,
                connected,
                bytes_received,
                bytes_sent,
                active_streams,
            }
        })
        .collect();

    TunnelGatewayStatusDto {
        unsaved_devices: sessions.has_unsaved_devices(),
        state: display_state.as_str().to_string(),
        host: bind_policy.host,
        port: bind_policy.port,
        devices,
        error: (state == TunnelGatewayState::Failed)
            .then(|| "Gateway encountered an error".to_string()),
    }
}

fn display_host(host: String) -> String {
    if host != "0.0.0.0" {
        return host;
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

pub async fn get_tunnel_gateway_status(
    service: &TunnelService,
    sessions: &SessionManager,
) -> Result<TunnelGatewayStatusDto, String> {
    debug!(target: "qianlier_tunnel", "ipc.tunnel_gateway.status");
    Ok(build_status_dto(service, sessions))
}

pub async fn get_local_lan_ip() -> Option<String> {
    debug!(target: "qianlier_tunnel", "ipc.local_lan_ip");
    detect_lan_ipv4().map(|ip| ip.to_string())
}

pub async fn start_tunnel_gateway(
    input: StartTunnelGatewayInput,
    service: &TunnelService,
    sessions: &SessionManager,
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
    service.start_with_policy(bind_policy).await.map_err(|e| {
        warn!(target: "qianlier_ipc", command = "start_tunnel_gateway", error = %e, "ipc.command.failed");
        format!("Failed to start gateway: {}", e)
    })?;
    Ok(build_status_dto(service, sessions))
}

pub async fn stop_tunnel_gateway(
    service: &TunnelService,
    sessions: &SessionManager,
) -> Result<TunnelGatewayStatusDto, String> {
    info!(target: "qianlier_tunnel", "ipc.tunnel_gateway.stop");
    service.stop().await;
    Ok(build_status_dto(service, sessions))
}

pub async fn start_tunnel_pairing(
    service: &TunnelService,
    sessions: &SessionManager,
) -> Result<PairingSessionDto, String> {
    info!(target: "qianlier_tunnel", "ipc.tunnel_pairing.start");
    let session = service.begin_pairing(sessions)?;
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
        expires_at: session.expires_at,
        expires_in_secs: elapsed.as_secs(),
        device_name: session.device_name,
    })
}

pub async fn confirm_tunnel_pairing(
    input: ConfirmPairingInput,
    sessions: &SessionManager,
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
        paired_at: info.paired_at.to_rfc3339(),
        session_count: 0,
        device_id: info.device_id.0,
        device_name: info.device_name,
        connected: false,
        bytes_received: 0,
        bytes_sent: 0,
        active_streams: 0,
    })
}

pub async fn revoke_tunnel_device(
    device_id: String,
    sessions: &SessionManager,
) -> Result<(), String> {
    if device_id.trim().is_empty() {
        return Err("Device ID is required".into());
    }
    sessions
        .revoke_device(&DeviceId(device_id.trim().to_owned()))
        .map_err(|error| error.to_string())
}

/// A delayed confirmation must not revoke a newer pairing of the same device.
pub fn revoke_current_device(
    device_id: String,
    paired_at: Option<&str>,
    sessions: &SessionManager,
) -> Result<(), RegistryError> {
    if device_id.trim().is_empty() {
        return Err(RegistryError::Changed);
    }
    sessions.revoke_if_current(&DeviceId(device_id), paired_at)
}

/// Retrying a failed write must never revoke by ID a second time.
pub fn retry_device_save(sessions: &SessionManager) -> Result<(), RegistryError> {
    sessions.retry_device_save()
}

/// Native-only snapshot. A valid file says nothing about trust or a matching key.
#[derive(Clone, PartialEq, Eq)]
pub enum Certificate {
    Missing,
    Unavailable,
    Ready {
        pem: std::sync::Arc<[u8]>,
        url: Option<String>,
    },
}

pub async fn device_certificate(
    state: &crate::state::AppState,
    lan: Option<std::net::Ipv4Addr>,
) -> Certificate {
    use proxy::ca::{RootCa, read_public_cert};
    let port = state.service.lock().await.running_http_port();
    let pem = match read_public_cert(&RootCa::default_cert_path()) {
        Ok(pem) => pem,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Certificate::Missing,
        Err(_) => return Certificate::Unavailable,
    };
    let url = lan
        .filter(|ip| {
            !ip.is_loopback()
                && !ip.is_unspecified()
                && !ip.is_link_local()
                && !ip.is_multicast()
                && !ip.is_broadcast()
        })
        .zip(port)
        .map(|(ip, port)| format!("http://{ip}:{port}/cert"));
    Certificate::Ready {
        pem: pem.into(),
        url,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ExportError {
    Changed,
    Exists,
    Write,
}

/// Validate after path selection. Never truncate a pre-existing destination.
pub fn export_device_certificate(
    displayed: &[u8],
    path: &std::path::Path,
) -> Result<(), ExportError> {
    use std::io::Write;
    let current = proxy::ca::read_public_cert(&proxy::ca::RootCa::default_cert_path())
        .map_err(|_| ExportError::Changed)?;
    if current != displayed {
        return Err(ExportError::Changed);
    }
    let mut file = std::fs::File::create_new(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => ExportError::Exists,
        _ => ExportError::Write,
    })?;
    if file
        .write_all(&current)
        .and_then(|()| file.sync_all())
        .is_err()
    {
        if let Err(e) = std::fs::remove_file(path) {
            warn!(kind=?e.kind(),"Failed to clean incomplete public certificate export");
        }
        return Err(ExportError::Write);
    }
    Ok(())
}
