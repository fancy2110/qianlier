use serde::{Deserialize, Serialize};

// ── Start ──

/// Parameters for the default Android packet tunnel start command.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StartParams {
    pub desktop_host: String,
    pub desktop_port: u16,
    pub device_id: Option<String>,
}

impl Default for StartParams {
    fn default() -> Self {
        Self {
            desktop_host: String::new(),
            desktop_port: 9843,
            device_id: None,
        }
    }
}

// ── Status ──

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TunnelStatus {
    pub state: String,
    pub permission_granted: bool,
    pub packets: u64,
    pub bytes: u64,
    pub ipv4_packets: u64,
    pub ipv6_packets: u64,
    pub tcp_packets: u64,
    pub udp_packets: u64,
    pub last_protocol: Option<String>,
    pub last_source: Option<String>,
    pub last_destination: Option<String>,
    pub device_ips: Vec<String>,
    pub device_networks: Vec<DeviceNetworkInfo>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkStatus {
    pub device_ips: Vec<String>,
    pub device_networks: Vec<DeviceNetworkInfo>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceNetworkInfo {
    pub interface_name: String,
    pub display_name: String,
    pub address: String,
    pub prefix_length: i16,
    pub subnet: Option<String>,
}

// ── Pairing ──

/// Parameters for the pairing command.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairParams {
    /// Desktop gateway host address (shown in QR code / manual entry).
    pub gateway_host: String,
    /// Desktop gateway port.
    pub gateway_port: u16,
    /// The device's Ed25519 public key (hex-encoded) for Noise authentication.
    /// P0: optional; P1: required.
    pub device_public_key: Option<String>,
}

/// Result of a pairing operation.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairResult {
    pub success: bool,
    pub device_id: String,
    pub session_id: String,
    pub message: String,
}

// ── Connect ──

/// Parameters for the tunnel connect command.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectParams {
    pub desktop_host: String,
    pub desktop_port: u16,
    pub device_id: String,
    /// P1: Noise static key for the desktop (hex-encoded).
    pub desktop_public_key: Option<String>,
}

// ── Device info ──

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceInfo {
    pub device_id: String,
    pub device_name: String,
    pub connected: bool,
    pub session_id: Option<String>,
    pub bytes_recv: u64,
    pub bytes_sent: u64,
    pub active_streams: u64,
    pub connected_at: Option<String>,
}

// ── Session info ──

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionInfo {
    pub session_id: String,
    pub device_id: String,
    pub state: String,
    pub bytes_recv: u64,
    pub bytes_sent: u64,
    pub active_streams: u64,
    pub elapsed_secs: u64,
}
