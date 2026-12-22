use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};
use tracing::{error, info, warn};

pub use crate::model::traffic::NetworkMode;

const DAO_SETTINGS_FILE: &str = "dao_settings.json";

/// Application-wide per-user data directory for all persisted state —
/// settings, session store, proxy database, paired devices, and the system
/// proxy recovery marker. Nothing is ever written next to the working
/// directory the app happened to launch from.
///
/// Locations follow each platform's native convention:
/// - macOS: `~/Library/Application Support/qianlier`
/// - Linux/other Unix: `$XDG_CONFIG_HOME/qianlier` (or `~/.config/qianlier`)
/// - Windows: `%APPDATA%/qianlier`
pub fn config_dir() -> PathBuf {
    use std::sync::OnceLock;
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = platform_config_dir();
        migrate_legacy_dirs(&dir);
        dir
    })
    .clone()
}

/// Migrate `session_store.json` from the legacy vendored-Zed location into
/// `new_dir`. Exposed for testing with an injected legacy path; production
/// callers use [`config_dir`], which discovers the real legacy location.
pub(crate) fn migrate_zed_session_store(new_dir: &Path, legacy_file: &Path) {
    let target = new_dir.join(crate::model::traffic::SESSION_STORE_FILE);
    if !legacy_file.exists() || target.exists() {
        return;
    }
    if let Some(parent) = new_dir.parent() {
        if let Err(error) = std::fs::create_dir_all(parent) {
            warn!(
                "Failed to create parent directory {:?} for legacy session migration: {}",
                parent, error
            );
        }
    }
    if let Err(error) = std::fs::create_dir_all(new_dir) {
        warn!(
            "Failed to create directory {:?} for legacy session migration: {}",
            new_dir, error
        );
        return;
    }
    match std::fs::rename(legacy_file, &target) {
        Ok(()) => info!("Migrated legacy session store from {:?}", legacy_file),
        Err(e) => warn!(
            "Failed to migrate legacy session store {:?}: {}",
            legacy_file, e
        ),
    }
}

fn platform_config_dir() -> PathBuf {
    let base = if cfg!(target_os = "macos") {
        // Native macOS application data location, used by Tauri and by
        // notarized/sandboxed builds.
        dirs::data_dir().unwrap_or_else(|| PathBuf::from("."))
    } else {
        dirs::config_dir().unwrap_or_else(|| PathBuf::from("."))
    };
    base.join("qianlier")
}

/// One-time migration of state written by earlier builds.
///
/// Early builds wrote to the XDG config location on every platform
/// (`~/.config/qianlier`; on macOS that is non-native), and the very first
/// builds wrote the session store under the vendored Zed crate's directory
/// (`~/.config/zed/session_store.json`). Files are moved individually so a
/// partial new directory does not block the move.
fn migrate_legacy_dirs(new_dir: &Path) {
    if let Err(error) = std::fs::create_dir_all(new_dir) {
        warn!(
            "Failed to create settings directory {:?}: {}",
            new_dir, error
        );
        return;
    }

    // Whole-directory legacy locations: move any file not already present.
    let legacy_dirs: Vec<PathBuf> = if cfg!(target_os = "macos") {
        [
            dirs::config_dir(),
            dirs::home_dir().map(|h| h.join(".config")),
        ]
        .into_iter()
        .flatten()
        .map(|d| d.join("qianlier"))
        .collect()
    } else {
        Vec::new()
    };
    for legacy in &legacy_dirs {
        if !legacy.exists() || legacy == new_dir {
            continue;
        }
        move_dir_contents(legacy, new_dir);
        // Remove the legacy directory once emptied (best effort).
        if let Err(error) = std::fs::remove_dir(legacy) {
            tracing::debug!(
                "Legacy directory {:?} not removed after migration: {}",
                legacy,
                error
            );
        }
    }

    // Only the session belongs to us in Zed's directory. On macOS keep the
    // native Zed location ahead of the earliest ~/.config/zed fallback.
    let zed_roots = [
        dirs::config_dir(),
        #[cfg(target_os = "macos")]
        dirs::home_dir().map(|home| home.join(".config")),
    ];
    for root in zed_roots.into_iter().flatten() {
        let file = root
            .join("zed")
            .join(crate::model::traffic::SESSION_STORE_FILE);
        migrate_zed_session_store(new_dir, &file);
    }
}

fn move_dir_contents(from: &Path, to: &Path) {
    let entries = match std::fs::read_dir(from) {
        Ok(entries) => entries,
        Err(error) => {
            warn!("Failed to read legacy directory {:?}: {}", from, error);
            return;
        }
    };
    for entry in entries.flatten() {
        let src = entry.path();
        let Some(name) = src.file_name() else {
            continue;
        };
        let dst = to.join(name);
        if dst.exists() {
            continue;
        }
        if let Err(e) = std::fs::rename(&src, &dst) {
            warn!("Failed to migrate {:?} -> {:?}: {}", src, dst, e);
        } else {
            info!("Migrated persisted file from {:?} to {:?}", src, dst);
        }
    }
}

static RULE_ID_SEQUENCE: AtomicU64 = AtomicU64::new(0);

fn new_rule_id() -> String {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_millis());
    let sequence = RULE_ID_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    format!("rule-{timestamp}-{sequence}")
}

fn default_rule_name() -> String {
    "Untitled rule".to_string()
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RewriteAction {
    SetHeader { name: String, value: String },
    RemoveHeader { name: String },
    SetUrl { url: String },
    SetBody { body: String },
    SetStatus { code: u16 },
    SetQuery { key: String, value: String },
    RemoveQuery { key: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RewriteRule {
    #[serde(default = "new_rule_id")]
    pub id: String,
    #[serde(default = "default_rule_name")]
    pub name: String,
    #[serde(alias = "pattern")]
    pub url_pattern: String,
    #[serde(default)]
    pub method: Option<String>,
    #[serde(default)]
    pub actions: Vec<RewriteAction>,
    pub enabled: bool,
    #[serde(default, rename = "action", skip_serializing)]
    legacy_action: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BreakpointRule {
    #[serde(default = "new_rule_id")]
    pub id: String,
    #[serde(default = "default_rule_name")]
    pub name: String,
    #[serde(alias = "pattern")]
    pub url_pattern: String,
    #[serde(default)]
    pub method: Option<String>,
    pub phase: BreakpointPhase,
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BreakpointPhase {
    Request,
    Response,
    /// Match both the request and response phase.
    Both,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MapRule {
    #[serde(default = "new_rule_id")]
    pub id: String,
    #[serde(default = "default_rule_name")]
    pub name: String,
    #[serde(alias = "pattern")]
    pub url_pattern: String,
    #[serde(rename = "type")]
    pub map_type: MapType,
    pub target: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MapType {
    Local,
    Remote,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DnsSpoofRule {
    #[serde(default = "new_rule_id")]
    pub id: String,
    #[serde(default = "default_rule_name")]
    pub name: String,
    pub host_pattern: String,
    pub target_ip: String,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

fn default_body_spill_enabled() -> bool {
    true
}

// Container-level default: fields added after a settings file was written are
// filled from `Default` instead of failing the whole parse (which silently
// wiped user config). Keep `#[serde(default = "...")]` on fields whose default
// differs from `Default::default()`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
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
    /// Keep cold (evicted-from-hot) records browsable by spilling full bodies
    /// to a local disk cache while only summaries stay resident. Default on.
    #[serde(default = "default_body_spill_enabled")]
    pub body_spill_enabled: bool,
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
    /// Historical field. Never authorizes interception.
    #[serde(skip_deserializing)]
    pub ssl_proxying_enabled: bool,
    pub ssl_proxying_hosts: Vec<String>,
    pub breakpoints_enabled: bool,
    pub throttle_enabled: bool,
    pub throttle_profile: String,
    pub no_cache_enabled: bool,
    pub full_persistence: bool,
    pub request_scripts: Vec<proxy::request_script::RequestScript>,
    pub rewrite_rules: Vec<RewriteRule>,
    pub breakpoint_rules: Vec<BreakpointRule>,
    pub map_rules: Vec<MapRule>,
    pub dns_spoof_rules: Vec<DnsSpoofRule>,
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
            // Keep in sync with proxy::constants::MAX_BODY_CAPTURE_SIZE.
            max_body_capture_size: 2 * 1024 * 1024,
            url_allowlist: Vec::new(),
            url_blocklist: Vec::new(),
            host_allowlist: Vec::new(),
            host_blocklist: Vec::new(),
            storage_enabled: true,
            storage_retention_days: 7,
            storage_max_records: 100_000,
            body_spill_enabled: true,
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
            network_mode: NetworkMode::Capture,
            // HTTPS decryption is opt-in: until the user enables it and trusts
            // the root CA, CONNECT tunnels are relayed untouched so browsers
            // keep working without certificate errors.
            ssl_proxying_enabled: false,
            ssl_proxying_hosts: Vec::new(),
            breakpoints_enabled: false,
            throttle_enabled: false,
            throttle_profile: "No Limit".to_string(),
            no_cache_enabled: false,
            full_persistence: false,
            request_scripts: Vec::new(),
            rewrite_rules: Vec::new(),
            breakpoint_rules: Vec::new(),
            map_rules: Vec::new(),
            dns_spoof_rules: Vec::new(),
        }
    }
}

impl DaoSettings {
    pub fn config_dir() -> PathBuf {
        config_dir()
    }

    fn settings_path() -> PathBuf {
        Self::config_dir().join(DAO_SETTINGS_FILE)
    }

    pub(crate) fn proxy_runtime_fields_changed(&self, other: &Self) -> bool {
        self.http_port != other.http_port
            || self.https_port != other.https_port
            || self.keepalive != other.keepalive
            || self.max_clients != other.max_clients
            || self.max_concurrent_streams != other.max_concurrent_streams
            || self.proxy_idle_timeout_secs != other.proxy_idle_timeout_secs
            || self.upstream_idle_timeout_secs != other.upstream_idle_timeout_secs
            || self.capture_body != other.capture_body
            || self.max_body_capture_size != other.max_body_capture_size
            || self.storage_enabled != other.storage_enabled
            || self.body_spill_enabled != other.body_spill_enabled
            || self.storage_retention_days != other.storage_retention_days
            || self.storage_max_records != other.storage_max_records
            || self.full_persistence != other.full_persistence
            || self.breakpoints_enabled != other.breakpoints_enabled
            || self.throttle_enabled != other.throttle_enabled
            || self.throttle_profile != other.throttle_profile
            || self.no_cache_enabled != other.no_cache_enabled
            || self
                .request_scripts
                .iter()
                .filter(|s| s.automatic)
                .ne(other.request_scripts.iter().filter(|s| s.automatic))
            || self.rewrite_rules != other.rewrite_rules
            || self.breakpoint_rules != other.breakpoint_rules
            || self.map_rules != other.map_rules
            || self.dns_spoof_rules != other.dns_spoof_rules
    }

    fn migrate_legacy_rules(&mut self) {
        for rule in &mut self.rewrite_rules {
            if let Some(action) = rule.legacy_action.take() {
                rule.name = format!("Migrated legacy action: {action}");
                rule.enabled = false;
                warn!(
                    rule_id = %rule.id,
                    "Disabled a legacy rewrite rule whose placeholder action had no executable semantics"
                );
            }
        }
    }

    pub fn load_from_file() -> Self {
        let path = Self::settings_path();
        match std::fs::read_to_string(&path) {
            Ok(json) => match serde_json::from_str::<DaoSettings>(&json) {
                Ok(mut settings) => {
                    settings.migrate_legacy_rules();
                    let mut seen = std::collections::HashSet::new();
                    settings.ssl_proxying_hosts = settings
                        .ssl_proxying_hosts
                        .into_iter()
                        .filter_map(|host| proxy::mitm_policy::normalize_host(&host))
                        .filter(|host| seen.insert(host.clone()))
                        .collect();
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

    pub(crate) fn try_save(&self) -> anyhow::Result<()> {
        let path = Self::settings_path();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        std::fs::rename(tmp, path)?;
        Ok(())
    }

    pub fn save_to_file(&self) {
        if let Err(error) = self.try_save() {
            error!("Failed to save DaoSettings: {error}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_zed_session_store_is_migrated_once() {
        let tmp = std::env::temp_dir().join(format!(
            "qianlier-migrate-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos()),
        ));
        let legacy_dir = tmp.join("zed");
        std::fs::create_dir_all(&legacy_dir).expect("create legacy dir");
        let legacy_file = legacy_dir.join(crate::model::traffic::SESSION_STORE_FILE);
        std::fs::write(&legacy_file, b"{\"hello\":true}").expect("write legacy store");
        let new_dir = tmp.join("new");

        migrate_zed_session_store(&new_dir, &legacy_file);

        let moved = new_dir.join(crate::model::traffic::SESSION_STORE_FILE);
        assert!(
            moved.exists(),
            "session store should be migrated into new dir"
        );
        assert!(
            !legacy_file.exists(),
            "legacy file should be moved, not copied"
        );

        // Re-running must not panic even when the target already exists.
        std::fs::write(&legacy_file, b"second").expect("recreate legacy");
        migrate_zed_session_store(&new_dir, &legacy_file);
        let content = std::fs::read(&moved).expect("read migrated store");
        assert_eq!(
            content, b"{\"hello\":true}",
            "existing target must not be overwritten"
        );

        std::fs::remove_dir_all(&tmp).ok();
    }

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
        settings.rewrite_rules.push(RewriteRule {
            id: "rewrite-1".to_string(),
            name: "Add request header".to_string(),
            url_pattern: "https://example.com/*".to_string(),
            method: Some("GET".to_string()),
            actions: vec![RewriteAction::SetHeader {
                name: "x-qianlier".to_string(),
                value: "enabled".to_string(),
            }],
            enabled: true,
            legacy_action: None,
        });
        settings.breakpoint_rules.push(BreakpointRule {
            id: "breakpoint-1".to_string(),
            name: "Inspect writes".to_string(),
            url_pattern: "https://example.com/api/*".to_string(),
            method: Some("POST".to_string()),
            phase: BreakpointPhase::Request,
            enabled: true,
        });
        settings.map_rules.push(MapRule {
            id: "map-1".to_string(),
            name: "Local fixture".to_string(),
            url_pattern: "https://example.com/data".to_string(),
            map_type: MapType::Local,
            target: "/tmp/data.json".to_string(),
            enabled: true,
        });
        let json = serde_json::to_string(&settings).unwrap();
        let restored: DaoSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(restored, settings);
    }

    #[test]
    fn legacy_rules_are_preserved_and_unsafe_rewrite_is_disabled() {
        let legacy = r#"{
            "rewrite_rules": [{"pattern":"/api/*","method":"GET","action":"rewrite","enabled":true}],
            "breakpoint_rules": [{"pattern":"/api/*","phase":"request","enabled":true}],
            "map_rules": [{"pattern":"/api/*","type":"local","target":"/tmp/api.json","enabled":true}]
        }"#;
        let mut value = serde_json::to_value(DaoSettings::default()).unwrap();
        value.as_object_mut().unwrap().remove("request_scripts");
        let legacy_value: serde_json::Value = serde_json::from_str(legacy).unwrap();
        for key in ["rewrite_rules", "breakpoint_rules", "map_rules"] {
            value[key] = legacy_value[key].clone();
        }

        let mut settings: DaoSettings = serde_json::from_value(value).unwrap();
        settings.migrate_legacy_rules();

        assert!(settings.request_scripts.is_empty());
        assert_eq!(settings.rewrite_rules.len(), 1);
        assert!(!settings.rewrite_rules[0].enabled);
        assert!(settings.rewrite_rules[0].name.contains("rewrite"));
        assert_eq!(settings.breakpoint_rules[0].url_pattern, "/api/*");
        assert_eq!(settings.map_rules[0].map_type, MapType::Local);
    }

    #[test]
    fn proxy_runtime_change_detection_includes_policy_fields() {
        let current = DaoSettings::default();
        let mut policy_change = current.clone();
        policy_change.no_cache_enabled = true;
        assert!(current.proxy_runtime_fields_changed(&policy_change));

        let mut runtime_change = current.clone();
        runtime_change.proxy_idle_timeout_secs += 1;
        assert!(current.proxy_runtime_fields_changed(&runtime_change));
    }
}
