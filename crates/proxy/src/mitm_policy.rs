//! Runtime, dynamically-updateable policy deciding whether an HTTPS CONNECT
//! tunnel should be decrypted (MITM) or left as an opaque passthrough.
//!
//! The policy combines two inputs:
//!  - `global_enabled`: the master "Decrypt HTTPS" switch. When on, every
//!    host is intercepted.
//!  - `hosts`: an explicit per-host allow-list. When the master switch is
//!    off, only hosts in this set are decrypted, so the user can enable
//!    inspection for a single session/host from the UI without turning on
//!    global interception.
//!
//! The policy is stored behind a shared lock so it can be updated while the
//! proxy is running without restarting any listener.

use std::collections::HashSet;
use std::sync::{Arc, RwLock};

/// Handle to a shareable, hot-updateable MITM policy.
#[derive(Clone)]
pub struct SharedMitmPolicy {
    inner: Arc<RwLock<MitmPolicy>>,
}

impl SharedMitmPolicy {
    /// Build a shared policy from the master switch and the host allow-list.
    pub fn new(global_enabled: bool, hosts: impl IntoIterator<Item = String>) -> Self {
        Self {
            inner: Arc::new(RwLock::new(MitmPolicy::new(global_enabled, hosts))),
        }
    }

    /// Whether the given CONNECT authority should be decrypted.
    ///
    /// `authority` may include a port (`example.com:443`); matching is
    /// performed on the host portion and is case-insensitive. A poisoned lock
    /// is recovered conservatively (treated as the last-known state).
    pub fn should_decrypt(&self, authority: &str) -> bool {
        let host = strip_port(authority);
        let guard = self
            .inner
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        guard.should_decrypt(host)
    }

    /// Replace the whole policy (master switch + host set) at runtime.
    pub fn update(&self, global_enabled: bool, hosts: impl IntoIterator<Item = String>) {
        let mut guard = self
            .inner
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *guard = MitmPolicy::new(global_enabled, hosts);
    }

    /// Flip interception for a single host, returning the resulting state
    /// (`true` if the host is now decrypted).
    pub fn set_host(&self, raw_host: &str, enabled: bool) -> bool {
        let host = normalize(raw_host);
        let mut guard = self
            .inner
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if enabled {
            guard.hosts.insert(host.clone());
        } else {
            guard.hosts.remove(&host);
        }
        guard.global_enabled || guard.hosts.contains(&host)
    }
}

#[derive(Debug, Clone, Default)]
struct MitmPolicy {
    global_enabled: bool,
    hosts: HashSet<String>,
}

impl MitmPolicy {
    fn new(global_enabled: bool, hosts: impl IntoIterator<Item = String>) -> Self {
        Self {
            global_enabled,
            hosts: hosts.into_iter().map(|host| normalize(&host)).collect(),
        }
    }

    fn should_decrypt(&self, host: &str) -> bool {
        self.global_enabled || self.hosts.contains(&normalize(host))
    }
}

/// Lowercase and trim; drop an `authority`'s port (and IPv6 brackets).
fn normalize(raw: &str) -> String {
    strip_port(raw).to_lowercase()
}

/// Return the host portion of an `authority`, removing a trailing `:port`.
/// IPv6 literals keep their brackets stripped for matching consistency.
fn strip_port(authority: &str) -> &str {
    let value = authority.trim();
    // IPv6 with brackets: [::1]:443 -> host inside brackets.
    if let Some(rest) = value.strip_prefix('[') {
        return rest.split(']').next().unwrap_or(rest);
    }
    // Only treat a colon as a port separator for non-IPv6 names.
    match value.rfind(':') {
        Some(index) if value.matches(':').count() == 1 => &value[..index],
        _ => value,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn global_enabled_intercepts_everything() {
        let policy = SharedMitmPolicy::new(true, Vec::new());
        assert!(policy.should_decrypt("anything.example:443"));
        assert!(policy.should_decrypt("10.0.0.1:8443"));
    }

    #[test]
    fn global_disabled_uses_host_allowlist() {
        let policy = SharedMitmPolicy::new(false, vec!["api.example.com".to_string()]);
        assert!(policy.should_decrypt("api.example.com:443"));
        assert!(policy.should_decrypt("API.Example.COM"));
        assert!(!policy.should_decrypt("other.example.com:443"));
    }

    #[test]
    fn set_host_toggles_without_global() {
        let policy = SharedMitmPolicy::new(false, Vec::new());
        assert!(!policy.should_decrypt("demo.test:443"));
        assert!(policy.set_host("demo.test:443", true));
        assert!(policy.should_decrypt("demo.test"));
        policy.set_host("demo.test", false);
        assert!(!policy.should_decrypt("demo.test"));
    }

    #[test]
    fn update_replaces_state() {
        let policy = SharedMitmPolicy::new(true, Vec::new());
        policy.update(false, vec!["only.host".to_string()]);
        assert!(!policy.should_decrypt("other.host"));
        assert!(policy.should_decrypt("only.host:443"));
    }

    #[test]
    fn strips_ipv6_and_ports() {
        let policy = SharedMitmPolicy::new(false, vec!["::1".to_string()]);
        assert!(policy.should_decrypt("[::1]:443"));
    }
}
