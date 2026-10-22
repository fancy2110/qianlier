use std::{net::SocketAddr, path::PathBuf, time::Duration};

use crate::constants::*;
use crate::load_balance::LoadBalanceStrategy;

#[derive(Debug, Clone, Default)]
pub enum ProxyProtocol {
    Http1,
    Http2,
    #[default]
    Auto,
}

#[derive(Debug, Clone)]
pub struct RoutingRule {
    pub path_prefix: String,
    pub upstream_index: usize,
}

#[derive(Debug, Clone)]
pub struct ReverseProxyConfig {
    pub enabled: bool,
    pub upstreams: Vec<crate::load_balance::Upstream>,
    pub strategy: LoadBalanceStrategy,
    pub routing_rules: Vec<RoutingRule>,
    pub health_check_interval: Option<Duration>,
    pub health_check_path: String,
    pub sticky_cookie_name: String,
    pub default_internet_proxy: bool,
}

impl Default for ReverseProxyConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            upstreams: Vec::new(),
            strategy: LoadBalanceStrategy::default(),
            routing_rules: Vec::new(),
            health_check_interval: None,
            health_check_path: "/health".to_string(),
            sticky_cookie_name: "sticky_session".to_string(),
            default_internet_proxy: false,
        }
    }
}

/// Root CA served to devices from the proxy's own HTTP port.
///
/// A phone configured with a manual HTTP proxy opens
/// `http://<mac-lan-ip>:<http_port>/cert` to install the CA. Serving it from
/// the proxy listener avoids a second port and works both through the proxy
/// (absolute-form request) and directly (origin-form request). The file is
/// read per request, so a CA generated (or rotated) after the proxy started is
/// served immediately — no restart required.
#[derive(Debug, Clone)]
pub struct LocalCertPage {
    pub ca_path: PathBuf,
    pub file_name: String,
}

impl LocalCertPage {
    pub fn new(ca_path: impl Into<PathBuf>) -> Self {
        Self {
            ca_path: ca_path.into(),
            file_name: "qianlier-root-ca.pem".to_string(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ProxyConfig {
    pub listen_sockets: Vec<SocketAddr>,
    pub http_port: Option<u16>,
    pub https_port: Option<u16>,
    pub tcp_listen_backlog: u32,

    pub proxy_idle_timeout: Duration,
    pub upstream_idle_timeout: Duration,

    pub max_clients: usize,
    pub max_concurrent_streams: u32,
    pub keepalive: bool,

    pub sni_consistency: bool,
    pub connection_handling_timeout: Option<Duration>,

    pub capture_body: bool,
    pub max_body_capture_size: usize,

    pub storage_config: StorageConfig,
    pub local_cert_page: Option<LocalCertPage>,
}

impl Default for ProxyConfig {
    fn default() -> Self {
        Self {
            listen_sockets: Vec::new(),
            http_port: Some(DEFAULT_HTTP_PORT),
            https_port: Some(DEFAULT_HTTPS_PORT),
            tcp_listen_backlog: TCP_LISTEN_BACKLOG,

            proxy_idle_timeout: Duration::from_secs(PROXY_IDLE_TIMEOUT_SEC),
            upstream_idle_timeout: Duration::from_secs(UPSTREAM_IDLE_TIMEOUT_SEC),

            max_clients: MAX_CLIENTS,
            max_concurrent_streams: MAX_CONCURRENT_STREAMS,
            keepalive: true,

            sni_consistency: true,
            connection_handling_timeout: None,

            capture_body: true,
            max_body_capture_size: MAX_BODY_CAPTURE_SIZE,

            storage_config: StorageConfig::default(),
            local_cert_page: None,
        }
    }
}

impl ProxyConfig {
    pub fn builder() -> ProxyConfigBuilder {
        ProxyConfigBuilder::default()
    }
}

#[derive(Debug, Clone)]
pub struct StorageConfig {
    pub enabled: bool,
    pub storage_path: PathBuf,
    pub retention_days: u32,
    pub max_records: usize,
}

impl Default for StorageConfig {
    fn default() -> Self {
        Self {
            // Disk storage is opt-in. A default-enabled store would create
            // `proxy_traffic.db` next to whatever working directory the
            // embedding process happened to launch from; callers that want
            // persistence must set `enabled(true)` and an explicit path.
            enabled: false,
            storage_path: std::env::temp_dir(),
            retention_days: STORAGE_DEFAULT_RETENTION_DAYS,
            max_records: STORAGE_MAX_RECORDS,
        }
    }
}

#[derive(Default)]
pub struct ProxyConfigBuilder {
    listen_sockets: Option<Vec<SocketAddr>>,
    http_port: Option<u16>,
    https_port: Option<u16>,
    https_port_disabled: bool,
    tcp_listen_backlog: Option<u32>,
    proxy_idle_timeout: Option<Duration>,
    upstream_idle_timeout: Option<Duration>,
    max_clients: Option<usize>,
    max_concurrent_streams: Option<u32>,
    keepalive: Option<bool>,
    sni_consistency: Option<bool>,
    connection_handling_timeout: Option<Duration>,
    capture_body: Option<bool>,
    max_body_capture_size: Option<usize>,
    storage_config: Option<StorageConfig>,
    local_cert_page: Option<LocalCertPage>,
}

impl ProxyConfigBuilder {
    pub fn listen_sockets(mut self, sockets: Vec<SocketAddr>) -> Self {
        self.listen_sockets = Some(sockets);
        self
    }

    pub fn http_port(mut self, port: u16) -> Self {
        self.http_port = Some(port);
        self
    }

    pub fn https_port(mut self, port: u16) -> Self {
        self.https_port = Some(port);
        self.https_port_disabled = false;
        self
    }

    pub fn disable_https_port(mut self) -> Self {
        self.https_port = None;
        self.https_port_disabled = true;
        self
    }

    pub fn tcp_listen_backlog(mut self, backlog: u32) -> Self {
        self.tcp_listen_backlog = Some(backlog);
        self
    }

    pub fn proxy_idle_timeout(mut self, timeout: Duration) -> Self {
        self.proxy_idle_timeout = Some(timeout);
        self
    }

    pub fn upstream_idle_timeout(mut self, timeout: Duration) -> Self {
        self.upstream_idle_timeout = Some(timeout);
        self
    }

    pub fn max_clients(mut self, max: usize) -> Self {
        self.max_clients = Some(max);
        self
    }

    pub fn max_concurrent_streams(mut self, max: u32) -> Self {
        self.max_concurrent_streams = Some(max);
        self
    }

    pub fn keepalive(mut self, enabled: bool) -> Self {
        self.keepalive = Some(enabled);
        self
    }

    pub fn sni_consistency(mut self, enabled: bool) -> Self {
        self.sni_consistency = Some(enabled);
        self
    }

    pub fn connection_handling_timeout(mut self, timeout: Duration) -> Self {
        self.connection_handling_timeout = Some(timeout);
        self
    }

    pub fn capture_body(mut self, enabled: bool) -> Self {
        self.capture_body = Some(enabled);
        self
    }

    pub fn max_body_capture_size(mut self, size: usize) -> Self {
        self.max_body_capture_size = Some(size);
        self
    }

    pub fn storage_config(mut self, config: StorageConfig) -> Self {
        self.storage_config = Some(config);
        self
    }

    /// Serve `ca_pem` at `GET /cert` on the proxy's own HTTP listener so
    /// same-network devices can install the root CA during manual setup.
    pub fn local_cert_page(mut self, page: LocalCertPage) -> Self {
        self.local_cert_page = Some(page);
        self
    }

    pub fn build(self) -> ProxyConfig {
        let default = ProxyConfig::default();
        ProxyConfig {
            listen_sockets: self.listen_sockets.unwrap_or(default.listen_sockets),
            http_port: self.http_port.or(default.http_port),
            https_port: if self.https_port_disabled {
                None
            } else {
                self.https_port.or(default.https_port)
            },
            tcp_listen_backlog: self
                .tcp_listen_backlog
                .unwrap_or(default.tcp_listen_backlog),
            proxy_idle_timeout: self
                .proxy_idle_timeout
                .unwrap_or(default.proxy_idle_timeout),
            upstream_idle_timeout: self
                .upstream_idle_timeout
                .unwrap_or(default.upstream_idle_timeout),
            max_clients: self.max_clients.unwrap_or(default.max_clients),
            max_concurrent_streams: self
                .max_concurrent_streams
                .unwrap_or(default.max_concurrent_streams),
            keepalive: self.keepalive.unwrap_or(default.keepalive),
            sni_consistency: self.sni_consistency.unwrap_or(default.sni_consistency),
            connection_handling_timeout: self.connection_handling_timeout,
            capture_body: self.capture_body.unwrap_or(default.capture_body),
            max_body_capture_size: self
                .max_body_capture_size
                .unwrap_or(default.max_body_capture_size),
            storage_config: self.storage_config.unwrap_or(default.storage_config),
            local_cert_page: self.local_cert_page.or(default.local_cert_page),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct StorageConfigBuilder {
    enabled: Option<bool>,
    storage_path: Option<PathBuf>,
    retention_days: Option<u32>,
    max_records: Option<usize>,
}

impl StorageConfigBuilder {
    pub fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = Some(enabled);
        self
    }

    pub fn storage_path(mut self, path: PathBuf) -> Self {
        self.storage_path = Some(path);
        self
    }

    pub fn retention_days(mut self, days: u32) -> Self {
        self.retention_days = Some(days);
        self
    }

    pub fn max_records(mut self, max: usize) -> Self {
        self.max_records = Some(max);
        self
    }

    pub fn build(self) -> StorageConfig {
        let default = StorageConfig::default();
        StorageConfig {
            enabled: self.enabled.unwrap_or(default.enabled),
            storage_path: self.storage_path.unwrap_or(default.storage_path),
            retention_days: self.retention_days.unwrap_or(default.retention_days),
            max_records: self.max_records.unwrap_or(default.max_records),
        }
    }
}

impl StorageConfig {
    pub fn builder() -> StorageConfigBuilder {
        StorageConfigBuilder::default()
    }
}
