mod backend;
mod manager;
mod model;
mod networksetup;
mod recovery;

#[cfg(target_os = "macos")]
mod system_configuration_macos;

pub use manager::SystemProxyManager;
pub use model::{AppliedProxyEndpoint, SystemProxyStatus};

const RECOVERY_FILE: &str = "system_proxy_recovery.json";
