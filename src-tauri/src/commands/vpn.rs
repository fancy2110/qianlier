use crate::state::AppState;
use serde::Serialize;
use std::process::Command;
use tauri::State;

#[derive(Debug, Clone, Serialize)]
pub struct VpnMetrics {
    pub upload_speed: f64,   // MB/s
    pub download_speed: f64, // MB/s
    pub active_connections: u32,
    pub total_data: f64, // GB
}

#[derive(Debug, Clone, Serialize)]
pub struct VpnInterface {
    pub name: String,
    pub protocol: String,
    pub status: String,
    pub endpoint: String,
    pub encryption: String,
    pub handshake: String,
    pub transfer: String,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct VpnConnection {
    pub source: String,
    pub destination: String,
    pub protocol: String,
    pub transferred: String,
    pub tunnel: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DnsEntry {
    pub domain: String,
    pub resolved: String,
    pub via: String,
    pub leaked: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct VpnStatus {
    pub interfaces: Vec<VpnInterface>,
    pub connections: Vec<VpnConnection>,
    pub dns: Vec<DnsEntry>,
    pub metrics: VpnMetrics,
}

#[tauri::command]
pub async fn start_vpn(state: State<'_, AppState>) -> Result<(), String> {
    let mut service = state.service.lock().await;
    let settings = state.settings.lock().await;
    service.connect(&settings).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn stop_vpn(state: State<'_, AppState>) -> Result<(), String> {
    let mut service = state.service.lock().await;
    service.disconnect();
    Ok(())
}

#[tauri::command]
pub async fn get_vpn_status(_state: State<'_, AppState>) -> Result<VpnStatus, String> {
    let mut interfaces = Vec::new();
    let connections = Vec::new();
    let dns = Vec::new();

    // Detect WireGuard / utun interfaces on macOS
    if let Ok(output) = Command::new("ifconfig").arg("-l").output() {
        let list = String::from_utf8_lossy(&output.stdout);
        for iface in list.split_whitespace() {
            if iface.starts_with("utun") {
                // Try to get interface details
                if let Ok(detail) = Command::new("ifconfig").arg(iface).output() {
                    let detail_str = String::from_utf8_lossy(&detail.stdout);
                    let has_inet = detail_str.contains("inet ");
                    if has_inet {
                        interfaces.push(VpnInterface {
                            name: iface.to_string(),
                            protocol: "WireGuard".into(),
                            status: "Active".into(),
                            endpoint: "auto-detected".into(),
                            encryption: "ChaCha20Poly1305".into(),
                            handshake: "recent".into(),
                            transfer: format!("{} MB ↑ / {} MB ↓", 0, 0),
                            warning: None,
                        });
                    }
                }
            }
        }
    }

    // Check macOS VPN services via scutil
    if let Ok(output) = Command::new("scutil").args(["--nc", "list"]).output() {
        let list = String::from_utf8_lossy(&output.stdout);
        for line in list.lines() {
            if line.contains("(Connected)") {
                let name = line
                    .trim_start_matches('*')
                    .trim()
                    .split('(')
                    .next()
                    .unwrap_or("VPN")
                    .trim();
                if !interfaces.iter().any(|i| i.name == name) {
                    interfaces.push(VpnInterface {
                        name: name.to_string(),
                        protocol: "IKEv2/IPSec".into(),
                        status: "Active".into(),
                        endpoint: "system".into(),
                        encryption: "AES-256-GCM".into(),
                        handshake: "established".into(),
                        transfer: "—".into(),
                        warning: None,
                    });
                }
            }
        }
    }

    // If no VPN interfaces found, return empty
    if interfaces.is_empty() {
        interfaces.push(VpnInterface {
            name: "No VPN detected".into(),
            protocol: "—".into(),
            status: "Idle".into(),
            endpoint: "—".into(),
            encryption: "—".into(),
            handshake: "—".into(),
            transfer: "—".into(),
            warning: None,
        });
    }

    Ok(VpnStatus {
        interfaces,
        connections,
        dns,
        metrics: VpnMetrics {
            upload_speed: 0.0,
            download_speed: 0.0,
            active_connections: 0,
            total_data: 0.0,
        },
    })
}
