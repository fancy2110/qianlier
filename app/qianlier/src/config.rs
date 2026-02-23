/// Default IPv4 listen addresses for the server.
pub const LISTEN_ADDRESSES_V4: &[&str] = &["0.0.0.0"];
/// Default IPv6 listen addresses for the server.
pub const LISTEN_ADDRESSES_V6: &[&str] = &["[::]"];
/// Delay in seconds before reloading the configuration after changes.
pub const CONFIG_WATCH_DELAY_SECS: u32 = 15;

#[cfg(feature = "cache")]
/// Directory path for cache storage (enabled with "cache" feature).
pub const CACHE_DIR: &str = "./cache";
#[cfg(feature = "cache")]
/// Maximum number of entries to keep in the cache.
pub const CACHE_MAX_ENTRY: usize = 1_000;
#[cfg(feature = "cache")]
/// Maximum size in bytes for each cached entry.
pub const CACHE_MAX_EACH_SIZE: usize = 65_535;
#[cfg(feature = "cache")]
/// Entries at or below this size in bytes are kept in memory rather than on disk.
pub const CACHE_MAX_EACH_SIZE_ON_MEMORY: usize = 4_096;

pub(crate) const ACCESS_LOG_FILE: &str = "access.log";
pub(crate) const SYSTEM_LOG_FILE: &str = "rpxy.log";
