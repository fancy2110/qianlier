use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::broadcast;

// ─── Network Mode ───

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

// ─── Service Status ───

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ServiceStatus {
    Idle,
    Starting,
    Running,
    Stopping,
    Failed(String),
}

// ─── DaoSettings (without GPUI Global) ───

const DAO_SETTINGS_FILE: &str = "dao_settings.json";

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
            network_mode: NetworkMode::Proxy,
            ssl_proxying_enabled: false,
            ssl_proxying_hosts: Vec::new(),
            breakpoints_enabled: false,
            throttle_enabled: false,
            throttle_profile: "No Limit".to_string(),
            no_cache_enabled: false,
            full_persistence: false,
        }
    }
}

impl DaoSettings {
    fn settings_path() -> std::path::PathBuf {
        let config_dir = paths::config_dir();
        config_dir.join(DAO_SETTINGS_FILE)
    }

    pub fn load_from_file() -> Self {
        let path = Self::settings_path();
        match std::fs::read_to_string(&path) {
            Ok(json) => match serde_json::from_str::<DaoSettings>(&json) {
                Ok(settings) => {
                    tracing::info!("Loaded DaoSettings from {:?}", path);
                    settings
                }
                Err(e) => {
                    tracing::error!(
                        "Failed to parse DaoSettings from {:?}: {}, using defaults",
                        path, e
                    );
                    Self::default()
                }
            },
            Err(_) => {
                tracing::info!("No DaoSettings file found at {:?}, using defaults", path);
                Self::default()
            }
        }
    }

    pub fn save_to_file(&self) {
        let path = Self::settings_path();
        if let Some(parent) = path.parent() {
            if let Err(err) = std::fs::create_dir_all(parent) {
                tracing::warn!("Failed to create settings directory {:?}: {}", parent, err);
            }
        }
        match serde_json::to_string_pretty(self) {
            Ok(json) => {
                if let Err(e) = std::fs::write(&path, json) {
                    tracing::error!("Failed to write DaoSettings to {:?}: {}", path, e);
                }
            }
            Err(e) => {
                tracing::error!("Failed to serialize DaoSettings: {}", e);
            }
        }
    }
}

// ─── Traffic Records ───

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawTraffic {
    pub timestamp: String,
    pub source: String,
    pub destination: String,
    pub protocol: String,
    pub size: u64,
    pub metadata: HashMap<String, String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TrafficRecord {
    Pcap(RawTraffic),
    Proxy(ProxyTrafficRecord),
    Vpn(RawTraffic),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequestRecord {
    pub method: String,
    pub uri: String,
    pub scheme: Option<String>,
    pub host: Option<String>,
    pub path: String,
    pub query: Option<String>,
    pub headers: HashMap<String, String>,
    pub body: Option<BodyRecord>,
    pub content_type: Option<String>,
    pub content_length: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResponseRecord {
    pub status_code: u16,
    pub status_text: String,
    pub headers: HashMap<String, String>,
    pub body: Option<BodyRecord>,
    pub content_type: Option<String>,
    pub content_length: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimingRecord {
    pub start_time: u64,
    pub dns_end: Option<u64>,
    pub connect_end: Option<u64>,
    pub tls_end: Option<u64>,
    pub request_time: Option<u64>,
    pub ttfb: Option<u64>,
    pub response_time: Option<u64>,
    pub end_time: Option<u64>,
    pub total_duration_ms: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetadataRecord {
    pub client_addr: String,
    pub server_addr: String,
    pub tls_enabled: bool,
    pub tls_version: Option<String>,
    pub cipher_suite: Option<String>,
    pub http_version: String,
    pub tags: Vec<String>,
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProxyTrafficRecord {
    pub id: String,
    pub request: RequestRecord,
    pub response: Option<ResponseRecord>,
    pub timing: TimingRecord,
    pub metadata: MetadataRecord,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BodyRecord {
    pub size: usize,
    pub content_type: Option<String>,
    pub content: String,
}

// ─── Traffic Filter ───

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TrafficFilter {
    pub status_filter: Option<u16>,
    pub search: Option<String>,
    pub tls_filter: Option<bool>,
}

// ─── Traffic Store ───

pub struct TrafficStore {
    records: Vec<TrafficRecord>,
    persist_path: std::path::PathBuf,
    full_persistence: bool,
}

const STORE_FILE: &str = "session_store.json";
const MAX_RECORDS: usize = 5000;

impl TrafficStore {
    pub fn new() -> Self {
        let path = paths::config_dir().join(STORE_FILE);
        let records = Self::load_persisted(&path);

        Self {
            records,
            persist_path: path,
            full_persistence: false,
        }
    }

    fn load_persisted(path: &std::path::Path) -> Vec<TrafficRecord> {
        match std::fs::read_to_string(path) {
            Ok(json) => match serde_json::from_str::<Vec<TrafficRecord>>(&json) {
                Ok(items) => items,
                Err(e) => {
                    tracing::warn!("Failed to parse store {:?}: {}", path, e);
                    vec![]
                }
            },
            Err(_) => vec![],
        }
    }

    pub fn add_record(&mut self, record: TrafficRecord) {
        self.records.insert(0, record);
        if self.records.len() > MAX_RECORDS {
            self.records.truncate(MAX_RECORDS);
        }
    }

    pub fn records(&self) -> &[TrafficRecord] {
        &self.records
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn clear(&mut self) {
        self.records.clear();
    }

    pub fn persist(&self) {
        if let Some(parent) = self.persist_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(&self.records) {
            let _ = std::fs::write(&self.persist_path, &json);
        }
    }
}

// ─── Service ───

pub struct Service {
    pub is_active: bool,
    pub last_error: Option<String>,
    pub status: ServiceStatus,
    pub current_mode: NetworkMode,
    pub settings: DaoSettings,
    pub traffic_tx: broadcast::Sender<TrafficRecord>,
    pub status_tx: broadcast::Sender<ServiceStatus>,
}

impl Service {
    pub fn new(
        settings: DaoSettings,
        traffic_tx: broadcast::Sender<TrafficRecord>,
        status_tx: broadcast::Sender<ServiceStatus>,
    ) -> Self {
        Self {
            is_active: false,
            last_error: None,
            status: ServiceStatus::Idle,
            current_mode: settings.network_mode,
            settings,
            traffic_tx,
            status_tx,
        }
    }

    pub fn connect(&mut self) -> anyhow::Result<()> {
        if self.is_active {
            tracing::debug!("Service is already active");
            return Ok(());
        }

        self.status = ServiceStatus::Starting;
        tracing::info!("Connecting with network mode: {}", self.current_mode);

        // TODO: Start agent based on current_mode
        // This will be connected to the actual proxy/pcap/vpn services in S3

        self.is_active = true;
        self.status = ServiceStatus::Running;
        let _ = self.status_tx.send(ServiceStatus::Running);
        tracing::info!("Service connected successfully");
        Ok(())
    }

    pub fn disconnect(&mut self) {
        if !self.is_active {
            return;
        }

        self.status = ServiceStatus::Stopping;
        // TODO: Stop agent
        self.is_active = false;
        self.status = ServiceStatus::Idle;
        let _ = self.status_tx.send(ServiceStatus::Idle);
        tracing::info!("Service disconnected");
    }

    pub fn is_running(&self) -> bool {
        matches!(self.status, ServiceStatus::Running)
    }
}
