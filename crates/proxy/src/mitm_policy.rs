//! Only explicit hosts authorize HTTPS inspection. The legacy boolean is
//! accepted at the engine boundary but never grants access.
use std::collections::HashSet;
use std::sync::{Arc, RwLock};

/// Exact DNS labels (ASCII, including A-labels), or a canonical IP literal.
/// Never extract a name from a URL, userinfo, wildcard or malformed port.
pub fn normalize_host(raw: &str) -> Option<String> {
    fn port_number(value: &str) -> Option<u16> {
        value
            .bytes()
            .all(|b| b.is_ascii_digit())
            .then(|| value.parse().ok())
            .flatten()
    }
    let raw = raw.trim();
    if let Ok(ip) = raw.parse::<std::net::IpAddr>() {
        return Some(ip.to_string());
    }
    if raw.starts_with('[') {
        let (addr, suffix) = raw.strip_prefix('[')?.split_once(']')?;
        if !suffix.is_empty() {
            port_number(suffix.strip_prefix(':')?)?;
        }
        return Some(addr.parse::<std::net::Ipv6Addr>().ok()?.to_string());
    }
    let host = match raw.split_once(':') {
        Some((host, port)) => {
            port_number(port)?;
            host
        }
        None => raw,
    };
    let host = host.strip_suffix('.').unwrap_or(host);
    if host.len() > 253
        || !host.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
    {
        return None;
    }
    Some(host.to_ascii_lowercase())
}

#[derive(Clone, Default)]
pub struct SharedMitmPolicy {
    hosts: Arc<RwLock<HashSet<String>>>,
}

impl SharedMitmPolicy {
    pub fn new(_legacy_global: bool, hosts: impl IntoIterator<Item = String>) -> Self {
        Self {
            hosts: Arc::new(RwLock::new(
                hosts
                    .into_iter()
                    .filter_map(|h| normalize_host(&h))
                    .collect(),
            )),
        }
    }

    pub fn should_decrypt(&self, authority: &str) -> bool {
        normalize_host(authority)
            .is_some_and(|host| self.hosts.read().is_ok_and(|set| set.contains(&host)))
    }

    pub fn update(&self, _legacy_global: bool, hosts: impl IntoIterator<Item = String>) {
        let next = hosts
            .into_iter()
            .filter_map(|h| normalize_host(&h))
            .collect();
        *self.hosts.write().unwrap_or_else(|e| e.into_inner()) = next;
        self.hosts.clear_poison();
    }

    pub fn set_host(&self, raw_host: &str, enabled: bool) -> bool {
        let Some(host) = normalize_host(raw_host) else {
            return false;
        };
        let Ok(mut set) = self.hosts.write() else {
            return false;
        };
        if enabled {
            set.insert(host);
        } else {
            set.remove(&host);
        }
        enabled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_global_cannot_authorize_any_host() {
        let policy = SharedMitmPolicy::new(true, Vec::new());
        assert!(!policy.should_decrypt("anything.example:443"));
        assert!(!policy.should_decrypt("10.0.0.1:8443"));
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
