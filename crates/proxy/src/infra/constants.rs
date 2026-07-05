pub const RESPONSE_HEADER_SERVER: &str = "qianlier-proxy";
pub const TCP_LISTEN_BACKLOG: u32 = 1024;
pub const PROXY_IDLE_TIMEOUT_SEC: u64 = 20;
pub const UPSTREAM_IDLE_TIMEOUT_SEC: u64 = 20;
pub const TLS_HANDSHAKE_TIMEOUT_SEC: u64 = 15;
pub const MAX_CLIENTS: usize = 512;
pub const MAX_CONCURRENT_STREAMS: u32 = 64;

pub const DEFAULT_HTTP_PORT: u16 = 8080;
pub const DEFAULT_HTTPS_PORT: u16 = 8443;
pub const DEFAULT_H3_PORT: u16 = 443;

pub const MAX_BODY_CAPTURE_SIZE: usize = 10 * 1024 * 1024;

pub const STORAGE_DB_NAME: &str = "proxy_traffic.db";
pub const STORAGE_DEFAULT_RETENTION_DAYS: u32 = 7;
pub const STORAGE_MAX_RECORDS: usize = 100_000;

#[cfg(feature = "cache")]
pub const MAX_CACHE_ENTRY: usize = 1_000;
#[cfg(feature = "cache")]
pub const MAX_CACHE_EACH_SIZE: usize = 65_535;
#[cfg(feature = "cache")]
pub const MAX_CACHE_EACH_SIZE_ON_MEMORY: usize = 4_096;

pub mod log_event_names {
    pub const ACCESS_LOG: &str = "proxy::access";
    pub const ERROR_LOG: &str = "proxy::error";
    pub const TRAFFIC_LOG: &str = "proxy::traffic";
}

/// Headers that should NOT be forwarded by a proxy (RFC 2616 §13.5.1)
pub fn is_hop_by_hop_header(name: &str) -> bool {
    matches!(
        name.to_lowercase().as_str(),
        "connection"
            | "keep-alive"
            | "proxy-authenticate"
            | "proxy-authorization"
            | "te"
            | "trailer"
            | "transfer-encoding"
            | "upgrade"
    )
}
