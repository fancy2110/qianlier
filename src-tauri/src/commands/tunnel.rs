use serde::Serialize;
use std::sync::Arc;
use tauri::State;
use tunnel_core::types::DeviceId;
use tunnel_gateway::SessionManager;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TunnelDeviceDto {
    device_id: String,
    device_name: String,
    connected: bool,
    bytes_received: u64,
    bytes_sent: u64,
    active_streams: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TunnelGatewayStatus {
    state: &'static str,
    host: String,
    port: u16,
    devices: Vec<TunnelDeviceDto>,
}

#[tauri::command]
pub async fn get_tunnel_gateway_status(
    sessions: State<'_, Arc<SessionManager>>,
) -> Result<TunnelGatewayStatus, String> {
    let active = sessions.active_sessions();
    let devices = sessions
        .authorized_devices()
        .into_iter()
        .map(|device| {
            let session = active
                .iter()
                .find(|session| session.device_id == device.device_id.0);
            TunnelDeviceDto {
                device_id: device.device_id.0,
                device_name: device.device_name,
                connected: session.is_some(),
                bytes_received: session.map_or(0, |value| value.bytes_recv),
                bytes_sent: session.map_or(0, |value| value.bytes_sent),
                active_streams: session.map_or(0, |value| value.active_streams),
            }
        })
        .collect();

    Ok(TunnelGatewayStatus {
        state: "listening",
        host: local_gateway_address(),
        port: 9843,
        devices,
    })
}

#[tauri::command]
pub async fn revoke_tunnel_device(
    device_id: String,
    sessions: State<'_, Arc<SessionManager>>,
) -> Result<(), String> {
    let trimmed = device_id.trim();
    if trimmed.is_empty() {
        return Err("Device ID is required".to_string());
    }
    sessions.revoke_device(&DeviceId(trimmed.to_string()));
    Ok(())
}

fn local_gateway_address() -> String {
    std::net::UdpSocket::bind("0.0.0.0:0")
        .and_then(|socket| {
            socket.connect("1.1.1.1:80")?;
            socket.local_addr()
        })
        .map(|address| address.ip().to_string())
        .unwrap_or_else(|_| "127.0.0.1".to_string())
}
