use serde::{Deserialize, Serialize};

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
    pub error: Option<String>,
}
