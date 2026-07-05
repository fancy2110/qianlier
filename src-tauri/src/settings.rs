use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use tracing::{error, info, warn};

/// Network monitoring mode for Qianlier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NetworkMode {
    Pcap,
    Proxy,
    Vpn,
}

impl std::fmt::Display for NetworkMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            NetworkMode::Pcap => write!(f, "pcap"),
            NetworkMode::Proxy => write!(f, "proxy"),
            NetworkMode::Vpn => write!(f, "vpn"),
        }
    }
}

impl NetworkMode {
    pub fn label(&self) -> &'static str {
        match self {
            NetworkMode::Pcap => "Pcap",
            NetworkMode::Proxy => "Proxy",
            NetworkMode::Vpn => "Vpn",
        }
    }
}

const DAO_SETTINGS_FILE: &str = "dao_settings.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RewriteRule {
    pub pattern: String,
    pub method: String,
    pub action: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BreakpointRule {
    pub pattern: String,
    pub phase: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MapRule {
    pub pattern: String,
    #[serde(rename = "type")]
    pub map_type: String,
    pub target: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaoSettings {
    pub http_port: Option<u16>,
    pub https_port: Option<u16>,
    pub proxy_protocol: String,
    pub keepalive: bool,
    pub max_clients: usize,
    pub max_concurrent_streams: u32,
    pub proxy_idle_timeout_secs: u64,
    pub upstream_idle_timeout_secs: u64,
    pub sni_consistency: bool,
    pub capture_body: bool,
    pub max_body_capture_size: usize,
    pub url_allowlist: Vec<String>,
    pub url_blocklist: Vec<String>,
    pub host_allowlist: Vec<String>,
    pub host_blocklist: Vec<String>,
    pub storage_enabled: bool,
    pub storage_retention_days: u32,
    pub storage_max_records: usize,
    pub reverse_proxy_enabled: bool,
    pub upstream_servers: Vec<String>,
    pub load_balance_strategy: String,
    pub sticky_cookie_name: String,
    pub routing_rules: Vec<String>,
    pub health_check_interval_secs: u64,
    pub health_check_path: String,
    pub static_file_server_enabled: bool,
    pub static_file_root: String,
    pub default_internet_proxy_enabled: bool,
    pub network_mode: NetworkMode,
    pub ssl_proxying_enabled: bool,
    pub ssl_proxying_hosts: Vec<String>,
    pub breakpoints_enabled: bool,
    pub throttle_enabled: bool,
    pub throttle_profile: String,
    pub no_cache_enabled: bool,
    pub full_persistence: bool,
    pub rewrite_rules: Vec<RewriteRule>,
    pub breakpoint_rules: Vec<BreakpointRule>,
    pub map_rules: Vec<MapRule>,
}

impl Default for DaoSettings {
    fn default() -> Self {
        Self {
            http_port: Some(8080),
            https_port: Some(8443),
            proxy_protocol: "auto".to_string(),
            keepalive: true,
            max_clients: 512,
            max_concurrent_streams: 64,
            proxy_idle_timeout_secs: 20,
            upstream_idle_timeout_secs: 20,
            sni_consistency: true,
            capture_body: true,
            max_body_capture_size: 10 * 1024 * 1024,
            url_allowlist: Vec::new(),
            url_blocklist: Vec::new(),
            host_allowlist: Vec::new(),
            host_blocklist: Vec::new(),
            storage_enabled: true,
            storage_retention_days: 7,
            storage_max_records: 100_000,
            reverse_proxy_enabled: false,
            upstream_servers: Vec::new(),
            load_balance_strategy: "round_robin".to_string(),
            sticky_cookie_name: "qianlier_sticky".to_string(),
            routing_rules: Vec::new(),
            health_check_interval_secs: 30,
            health_check_path: "/health".to_string(),
            static_file_server_enabled: false,
            static_file_root: ".".to_string(),
            default_internet_proxy_enabled: false,
            network_mode: NetworkMode::Pcap,
            ssl_proxying_enabled: true,
            ssl_proxying_hosts: Vec::new(),
            breakpoints_enabled: false,
            throttle_enabled: false,
            throttle_profile: "No Limit".to_string(),
            no_cache_enabled: false,
            full_persistence: false,
            rewrite_rules: Vec::new(),
            breakpoint_rules: Vec::new(),
            map_rules: Vec::new(),
        }
    }
}

impl DaoSettings {
    fn settings_path() -> PathBuf {
        let config_dir = dirs::config_dir().unwrap_or_else(|| PathBuf::from("."));
        config_dir.join("qianlier").join(DAO_SETTINGS_FILE)
    }

    pub fn load_from_file() -> Self {
        let path = Self::settings_path();
        match std::fs::read_to_string(&path) {
            Ok(json) => match serde_json::from_str::<DaoSettings>(&json) {
                Ok(settings) => {
                    info!("Loaded DaoSettings from {:?}", path);
                    settings
                }
                Err(e) => {
                    error!(
                        "Failed to parse DaoSettings from {:?}: {}, using defaults",
                        path, e
                    );
                    Self::default()
                }
            },
            Err(_) => {
                info!("No DaoSettings file found at {:?}, using defaults", path);
                Self::default()
            }
        }
    }

    pub fn save_to_file(&self) {
        let path = Self::settings_path();
        if let Some(parent) = path.parent() {
            if let Err(err) = std::fs::create_dir_all(parent) {
                warn!("Failed to create settings directory {:?}: {}", parent, err);
            }
        }
        match serde_json::to_string_pretty(self) {
            Ok(json) => {
                if let Err(e) = std::fs::write(&path, json) {
                    error!("Failed to write DaoSettings to {:?}: {}", path, e);
                }
            }
            Err(e) => {
                error!("Failed to serialize DaoSettings: {}", e);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_values() {
        let settings = DaoSettings::default();
        assert_eq!(settings.http_port, Some(8080));
        assert_eq!(settings.https_port, Some(8443));
        assert_eq!(settings.max_clients, 512);
    }

    #[test]
    fn test_serialization_roundtrip() {
        let mut settings = DaoSettings::default();
        settings.http_port = Some(9999);
        let json = serde_json::to_string(&settings).unwrap();
        let restored: DaoSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.http_port, Some(9999));
    }
}
