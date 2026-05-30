use gpui::{App, Global};
use serde::{Deserialize, Serialize};
use strum_macros::EnumIter;
use tracing::{error, info, warn};

/// Network monitoring mode for Qianlier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, EnumIter)]
#[serde(rename_all = "snake_case")]
pub enum NetworkMode {
    /// Pcap device capture mode
    Pcap,
    /// HTTP/HTTPS proxy service mode
    Proxy,
    /// Vpn Mode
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

/// DaoSettings manages application-level configuration for Qianlier,
/// including proxy settings. It follows the gpui-component Theme pattern
/// for persistence: settings are loaded from a JSON file on init and
/// auto-saved whenever they change via `observe_global`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DaoSettings {
    // --- Proxy Settings ---
    /// HTTP proxy listen port (default: 8080)
    pub http_port: Option<u16>,
    /// HTTPS proxy listen port (default: 8443)
    pub https_port: Option<u16>,
    /// HTTP protocol selection: "http1", "http2", "auto" (default: "auto")
    pub proxy_protocol: String,
    /// Enable TCP keepalive (default: true)
    pub keepalive: bool,
    /// Maximum number of concurrent client connections (default: 512)
    pub max_clients: usize,
    /// Maximum number of concurrent HTTP/2 streams (default: 64)
    pub max_concurrent_streams: u32,
    /// Proxy idle timeout in seconds (default: 20)
    pub proxy_idle_timeout_secs: u64,
    /// Upstream idle timeout in seconds (default: 20)
    pub upstream_idle_timeout_secs: u64,
    /// Enforce SNI consistency check (default: true)
    pub sni_consistency: bool,
    /// Enable capturing HTTP body content (default: true)
    pub capture_body: bool,
    /// Maximum body capture size in bytes (default: 10MB)
    pub max_body_capture_size: usize,

    // --- Proxy Filter Settings ---
    /// URL filtering: allowed URL patterns (glob/regex, empty = allow all)
    pub url_allowlist: Vec<String>,
    /// URL filtering: blocked URL patterns (glob/regex, empty = block none)
    pub url_blocklist: Vec<String>,
    /// Host whitelist: only allow requests to these hosts (empty = allow all)
    pub host_allowlist: Vec<String>,
    /// Host blacklist: block requests to these hosts (empty = block none)
    pub host_blocklist: Vec<String>,

    // --- Storage Settings ---
    /// Enable traffic storage/recording (default: true)
    pub storage_enabled: bool,
    /// Number of days to retain stored records (default: 7)
    pub storage_retention_days: u32,
    /// Maximum number of stored records (default: 100_000)
    pub storage_max_records: usize,

    // --- Reverse Proxy Settings ---
    /// Enable reverse proxy mode (default: false)
    pub reverse_proxy_enabled: bool,
    /// Upstream server list (format: "host:port")
    pub upstream_servers: Vec<String>,
    /// Load balancing strategy: "round_robin", "sticky_cookie" (default: "round_robin")
    pub load_balance_strategy: String,
    /// Sticky cookie name for session affinity (default: "qianlier_sticky")
    pub sticky_cookie_name: String,
    /// Routing rules in format "path_prefix -> upstream_index"
    pub routing_rules: Vec<String>,
    /// Upstream health check interval in seconds (default: 30, 0 = disabled)
    pub health_check_interval_secs: u64,
    /// Upstream health check path (default: "/health")
    pub health_check_path: String,
    /// Enable static file server mode (default: false)
    pub static_file_server_enabled: bool,
    /// Root directory for static files
    pub static_file_root: String,
    /// Enable default internet proxy when no upstream configured (default: false)
    pub default_internet_proxy_enabled: bool,

    // --- Network Mode ---
    /// Network monitoring mode: Pcap (device capture) or Proxy (HTTP proxy service)
    /// Default: Pcap
    pub network_mode: NetworkMode,

    // --- SSL Proxying ---
    /// Enable SSL/TLS MITM proxying (default: false)
    pub ssl_proxying_enabled: bool,
    /// Hosts to intercept with MITM (empty = all hosts)
    pub ssl_proxying_hosts: Vec<String>,

    // --- Breakpoints ---
    /// Enable breakpoint interception (default: false)
    pub breakpoints_enabled: bool,

    // --- Throttle ---
    /// Enable bandwidth throttling (default: false)
    pub throttle_enabled: bool,
    /// Selected throttle profile name
    pub throttle_profile: String,

    // --- No Caching ---
    /// Enable no-caching mode (strips cache headers) (default: false)
    pub no_cache_enabled: bool,

    // --- Full Persistence ---
    /// Enable full body persistence (default: false)
    /// When enabled, request/response bodies are stored separately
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

            network_mode: NetworkMode::Pcap,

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

impl Global for DaoSettings {}

impl DaoSettings {
    /// Returns the path to the settings file.
    /// Uses the config directory from the `paths` crate if available,
    /// otherwise falls back to the current directory.
    fn settings_path() -> std::path::PathBuf {
        let config_dir = paths::config_dir();
        config_dir.join(DAO_SETTINGS_FILE)
    }

    /// Load settings from the JSON file, falling back to defaults.
    fn load_from_file() -> Self {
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

    /// Save current settings to the JSON file.
    fn save_to_file(&self) {
        let path = Self::settings_path();
        // Ensure the parent directory exists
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

    /// Initialize DaoSettings as a global.
    /// Loads from file, sets as global, and registers an observer
    /// that auto-saves whenever the settings change.
    pub fn init(cx: &mut App) {
        let settings = Self::load_from_file();
        cx.set_global(settings);

        // Auto-save when settings change (following the Theme pattern)
        cx.observe_global::<DaoSettings>(|cx| {
            let settings = DaoSettings::global(cx).clone();
            settings.save_to_file();
        })
        .detach();

        info!("DaoSettings initialized");
    }

    /// Get an immutable reference to the global DaoSettings.
    pub fn global(cx: &App) -> &DaoSettings {
        cx.global::<DaoSettings>()
    }

    /// Get a mutable reference to the global DaoSettings.
    /// Mutating the global will trigger `observe_global` callbacks,
    /// which auto-saves the settings to disk.
    pub fn global_mut(cx: &mut App) -> &mut DaoSettings {
        cx.global_mut::<DaoSettings>()
    }

    /// Update the global DaoSettings with a closure.
    /// This is the preferred way to make changes, as it triggers
    /// the observer to auto-save.
    pub fn update(cx: &mut App, f: impl FnOnce(&mut DaoSettings)) {
        let settings = cx.global_mut::<DaoSettings>();
        f(settings);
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
        assert_eq!(settings.throttle_enabled, false);
        assert_eq!(settings.throttle_profile, "No Limit");
        assert_eq!(settings.no_cache_enabled, false);
        assert_eq!(settings.breakpoints_enabled, false);
        assert_eq!(settings.ssl_proxying_enabled, false);
    }

    #[test]
    fn test_serialization_roundtrip() {
        let mut settings = DaoSettings::default();
        settings.http_port = Some(9999);
        settings.throttle_enabled = true;
        settings.throttle_profile = "3G".to_string();

        let json = serde_json::to_string(&settings).unwrap();
        let restored: DaoSettings = serde_json::from_str(&json).unwrap();

        assert_eq!(restored.http_port, Some(9999));
        assert_eq!(restored.throttle_enabled, true);
        assert_eq!(restored.throttle_profile, "3G");
    }

    #[test]
    fn test_all_fields_serialized() {
        let settings = DaoSettings::default();
        let json = serde_json::to_string(&settings).unwrap();
        assert!(json.contains("http_port"));
        assert!(json.contains("https_port"));
        assert!(json.contains("keepalive"));
        assert!(json.contains("max_clients"));
        assert!(json.contains("throttle_enabled"));
        assert!(json.contains("no_cache_enabled"));
        assert!(json.contains("ssl_proxying_enabled"));
    }
}
