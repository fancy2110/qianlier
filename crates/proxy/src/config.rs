use std::{net::SocketAddr, path::PathBuf, time::Duration};

use serde::{Deserialize, Serialize};

use crate::constants::*;
use crate::filter::ProxyFilter;
use settings::DaoSettings;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProxyProtocol {
    Http1,
    Http2,
    Auto,
}

impl Default for ProxyProtocol {
    fn default() -> Self {
        Self::Auto
    }
}

impl std::fmt::Display for ProxyProtocol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProxyProtocol::Http1 => write!(f, "HTTP/1.1"),
            ProxyProtocol::Http2 => write!(f, "HTTP/2"),
            ProxyProtocol::Auto => write!(f, "Auto (HTTP/1.1 + HTTP/2)"),
        }
    }
}

#[cfg(feature = "cache")]
#[derive(Debug, Clone)]
pub struct CacheConfig {
    pub cache_enabled: bool,
    pub cache_dir: Option<PathBuf>,
    pub cache_max_entry: usize,
    pub cache_max_each_size: usize,
    pub cache_max_each_size_on_memory: usize,
}

#[cfg(feature = "cache")]
impl Default for CacheConfig {
    fn default() -> Self {
        Self {
            cache_enabled: false,
            cache_dir: None,
            cache_max_entry: MAX_CACHE_ENTRY,
            cache_max_each_size: MAX_CACHE_EACH_SIZE,
            cache_max_each_size_on_memory: MAX_CACHE_EACH_SIZE_ON_MEMORY,
        }
    }
}

#[cfg(feature = "cache")]
impl CacheConfig {
    pub fn builder() -> CacheConfigBuilder {
        CacheConfigBuilder::default()
    }
}

#[cfg(feature = "cache")]
#[derive(Default)]
pub struct CacheConfigBuilder {
    cache_enabled: Option<bool>,
    cache_dir: Option<PathBuf>,
    cache_max_entry: Option<usize>,
    cache_max_each_size: Option<usize>,
    cache_max_each_size_on_memory: Option<usize>,
}

#[cfg(feature = "cache")]
impl CacheConfigBuilder {
    pub fn cache_enabled(mut self, enabled: bool) -> Self {
        self.cache_enabled = Some(enabled);
        self
    }

    pub fn cache_dir(mut self, path: PathBuf) -> Self {
        self.cache_dir = Some(path);
        self
    }

    pub fn cache_max_entry(mut self, max: usize) -> Self {
        self.cache_max_entry = Some(max);
        self
    }

    pub fn cache_max_each_size(mut self, size: usize) -> Self {
        self.cache_max_each_size = Some(size);
        self
    }

    pub fn cache_max_each_size_on_memory(mut self, size: usize) -> Self {
        self.cache_max_each_size_on_memory = Some(size);
        self
    }

    pub fn build(self) -> CacheConfig {
        let default = CacheConfig::default();
        CacheConfig {
            cache_enabled: self.cache_enabled.unwrap_or(default.cache_enabled),
            cache_dir: self.cache_dir.or(default.cache_dir),
            cache_max_entry: self.cache_max_entry.unwrap_or(default.cache_max_entry),
            cache_max_each_size: self
                .cache_max_each_size
                .unwrap_or(default.cache_max_each_size),
            cache_max_each_size_on_memory: self
                .cache_max_each_size_on_memory
                .unwrap_or(default.cache_max_each_size_on_memory),
        }
    }
}

#[derive(Debug, Clone)]
pub struct ProxyConfig {
    pub listen_sockets: Vec<SocketAddr>,
    pub http_port: Option<u16>,
    pub https_port: Option<u16>,
    pub tcp_listen_backlog: u32,

    pub proxy_protocol: ProxyProtocol,

    pub filter: ProxyFilter,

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

    #[cfg(feature = "cache")]
    pub cache_config: CacheConfig,
}

impl Default for ProxyConfig {
    fn default() -> Self {
        Self {
            listen_sockets: Vec::new(),
            http_port: Some(DEFAULT_HTTP_PORT),
            https_port: Some(DEFAULT_HTTPS_PORT),
            tcp_listen_backlog: TCP_LISTEN_BACKLOG,

            proxy_protocol: ProxyProtocol::default(),
            filter: ProxyFilter::default(),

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

            #[cfg(feature = "cache")]
            cache_config: CacheConfig::default(),
        }
    }
}

impl ProxyConfig {
    pub fn builder() -> ProxyConfigBuilder {
        ProxyConfigBuilder::default()
    }

    pub fn from_dao_settings(settings: &DaoSettings) -> Self {
        let mut config = Self::default();
        
        config.http_port = settings.http_port;
        config.https_port = settings.https_port;
        config.proxy_protocol = match settings.proxy_protocol.as_str() {
            "http1" => ProxyProtocol::Http1,
            "http2" => ProxyProtocol::Http2,
            _ => ProxyProtocol::Auto,
        };
        config.filter = ProxyFilter {
            url_allowlist: settings.url_allowlist.clone(),
            url_blocklist: settings.url_blocklist.clone(),
            host_allowlist: settings.host_allowlist.clone(),
            host_blocklist: settings.host_blocklist.clone(),
        };
        config.keepalive = settings.keepalive;
        config.max_clients = settings.max_clients;
        config.max_concurrent_streams = settings.max_concurrent_streams;
        config.proxy_idle_timeout = Duration::from_secs(settings.proxy_idle_timeout_secs);
        config.upstream_idle_timeout = Duration::from_secs(settings.upstream_idle_timeout_secs);
        config.sni_consistency = settings.sni_consistency;
        config.capture_body = settings.capture_body;
        config.max_body_capture_size = settings.max_body_capture_size;
        
        config.storage_config = StorageConfig {
            enabled: settings.storage_enabled,
            storage_path: PathBuf::from("."), // Default path
            retention_days: settings.storage_retention_days,
            max_records: settings.storage_max_records,
        };
        
        // Generate listen sockets based on ports
        config.listen_sockets = Vec::new();
        if let Some(http_port) = config.http_port {
            config.listen_sockets.push(SocketAddr::from(([127, 0, 0, 1], http_port)));
        }
        if let Some(https_port) = config.https_port {
            config.listen_sockets.push(SocketAddr::from(([127, 0, 0, 1], https_port)));
        }
        
        config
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
            enabled: true,
            storage_path: PathBuf::from("."),
            retention_days: STORAGE_DEFAULT_RETENTION_DAYS,
            max_records: STORAGE_MAX_RECORDS,
        }
    }
}

pub struct ProxyConfigBuilder {
    listen_sockets: Option<Vec<SocketAddr>>,
    http_port: Option<u16>,
    https_port: Option<u16>,
    tcp_listen_backlog: Option<u32>,
    proxy_protocol: Option<ProxyProtocol>,
    filter: Option<ProxyFilter>,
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

    #[cfg(feature = "cache")]
    cache_config: Option<CacheConfig>,
}

impl Default for ProxyConfigBuilder {
    fn default() -> Self {
        Self {
            listen_sockets: None,
            http_port: None,
            https_port: None,
            tcp_listen_backlog: None,
            proxy_protocol: None,
            filter: None,
            proxy_idle_timeout: None,
            upstream_idle_timeout: None,
            max_clients: None,
            max_concurrent_streams: None,
            keepalive: None,
            sni_consistency: None,
            connection_handling_timeout: None,
            capture_body: None,
            max_body_capture_size: None,
            storage_config: None,
            #[cfg(feature = "cache")]
            cache_config: None,
        }
    }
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
        self
    }

    pub fn tcp_listen_backlog(mut self, backlog: u32) -> Self {
        self.tcp_listen_backlog = Some(backlog);
        self
    }

    pub fn proxy_protocol(mut self, protocol: ProxyProtocol) -> Self {
        self.proxy_protocol = Some(protocol);
        self
    }

    pub fn filter(mut self, filter: ProxyFilter) -> Self {
        self.filter = Some(filter);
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

    #[cfg(feature = "cache")]
    pub fn cache_config(mut self, config: CacheConfig) -> Self {
        self.cache_config = Some(config);
        self
    }

    pub fn build(self) -> ProxyConfig {
        let default = ProxyConfig::default();
        ProxyConfig {
            listen_sockets: self.listen_sockets.unwrap_or(default.listen_sockets),
            http_port: self.http_port.or(default.http_port),
            https_port: self.https_port.or(default.https_port),
            tcp_listen_backlog: self
                .tcp_listen_backlog
                .unwrap_or(default.tcp_listen_backlog),
            proxy_protocol: self.proxy_protocol.unwrap_or(default.proxy_protocol),
            filter: self.filter.unwrap_or(default.filter),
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

            #[cfg(feature = "cache")]
            cache_config: self.cache_config.unwrap_or(default.cache_config),
        }
    }
}

#[derive(Debug, Clone)]
pub struct StorageConfigBuilder {
    enabled: Option<bool>,
    storage_path: Option<PathBuf>,
    retention_days: Option<u32>,
    max_records: Option<usize>,
}

impl Default for StorageConfigBuilder {
    fn default() -> Self {
        Self {
            enabled: None,
            storage_path: None,
            retention_days: None,
            max_records: None,
        }
    }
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
