use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SystemProxyBackendKind {
    NetworkSetup,
    SystemConfiguration,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyEndpointState {
    pub enabled: bool,
    pub server: String,
    pub port: u16,
    pub authenticated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyEnvironmentState {
    #[serde(default)]
    pub socks_enabled: bool,
    #[serde(default)]
    pub pac_enabled: bool,
    #[serde(default)]
    pub auto_discovery_enabled: bool,
    #[serde(default)]
    pub bypass_domains: Vec<String>,
}

/// Loopback/local hosts Qianlier always bypasses so enabling the system proxy
/// does not loop local development traffic back through the proxy. Existing
/// user bypass entries are preserved and de-duplicated.
pub const DEFAULT_BYPASS_ENTRIES: &[&str] =
    &["127.0.0.1", "localhost", "::1", "*.local", "169.254/16"];

impl ProxyEnvironmentState {
    pub fn clean() -> Self {
        Self {
            socks_enabled: false,
            pac_enabled: false,
            auto_discovery_enabled: false,
            bypass_domains: Vec::new(),
        }
    }

    pub fn has_competing_proxy(&self) -> bool {
        self.socks_enabled || self.pac_enabled || self.auto_discovery_enabled
    }

    /// Returns a copy with Qianlier's loopback bypass entries merged into the
    /// user's existing list (preserved, trimmed, and case-insensitively
    /// de-duplicated).
    pub fn with_managed_bypass(&self) -> Self {
        let mut merged: Vec<String> = self
            .bypass_domains
            .iter()
            .filter(|entry| !entry.is_empty())
            .map(|entry| entry.trim().to_string())
            .collect();
        for required in DEFAULT_BYPASS_ENTRIES {
            let already_present = merged
                .iter()
                .any(|entry| entry.eq_ignore_ascii_case(required));
            if !already_present {
                merged.push((*required).to_string());
            }
        }
        let mut copy = self.clone();
        copy.bypass_domains = merged;
        copy
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkServiceProxyState {
    pub service: String,
    pub web: ProxyEndpointState,
    pub secure_web: ProxyEndpointState,
    #[serde(default = "ProxyEnvironmentState::clean")]
    pub environment: ProxyEnvironmentState,
}

/// The single plaintext proxy listener used for both the Web and Secure Web
/// system-proxy slots. HTTPS is handled inside the proxy via an explicit
/// `CONNECT`, so the system proxy never needs the direct-HTTPS listener port.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedProxyEndpoint {
    pub host: String,
    pub http_port: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SystemProxyDiagnostics {
    pub backend: SystemProxyBackendKind,
    pub native_read_available: bool,
    pub selected_service: Option<String>,
    pub competing_proxy: bool,
    pub external_conflict: bool,
    pub recovery_stale: bool,
    pub endpoint_ready: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SystemProxyStatus {
    pub services: Vec<String>,
    pub managed: Option<NetworkServiceProxyState>,
    pub diagnostics: SystemProxyDiagnostics,
}
