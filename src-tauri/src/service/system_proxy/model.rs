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
        self.socks_enabled || self.pac_enabled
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

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppliedProxyEndpoint {
    pub host: String,
    pub http_port: u16,
    pub https_port: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SystemProxyDiagnostics {
    pub backend: SystemProxyBackendKind,
    pub native_read_available: bool,
    pub selected_service: Option<String>,
    pub competing_proxy: bool,
    pub endpoint_ready: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SystemProxyStatus {
    pub services: Vec<String>,
    pub managed: Option<NetworkServiceProxyState>,
    pub diagnostics: SystemProxyDiagnostics,
}
