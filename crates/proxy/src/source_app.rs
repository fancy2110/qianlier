//! Per-connection originating-application attribution.
//!
//! An HTTP proxy only receives a loopback TCP connection; the proxy protocol
//! carries no information about which application opened it. Hosts can opt in
//! to resolving that information (on macOS this is done with `libproc`, the
//! same socket-FD scan used by `lsof`) and inject it through the
//! [`ClientAppResolver`] trait. The proxy engine itself stays platform
//! agnostic and resolvers are allowed to fail: attribution must never break
//! traffic forwarding.

use std::net::SocketAddr;
use std::sync::Arc;

/// The local application that opened a proxied TCP connection.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, Default)]
pub struct SourceApp {
    /// Process id when it could be determined.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    /// Executable name or `.app` display name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Bundle identifier for packaged macOS apps (e.g. `com.apple.Safari`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundle_id: Option<String>,
    /// Absolute path to the running executable.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

/// Resolves the local application that owns a TCP connection.
///
/// `client_addr` is the loopback ephemeral end of the connection (the peer
/// seen by the proxy listener); `server_addr` is the proxy listener's local
/// address. Returning `None` means "unknown", not an error: implementations
/// should log resolution failures themselves and keep proxying.
pub trait ClientAppResolver: Send + Sync {
    fn resolve(&self, client_addr: SocketAddr, server_addr: SocketAddr) -> Option<SourceApp>;
}

/// Resolver that never attributes traffic; used outside macOS and in tests.
#[derive(Debug, Clone, Default)]
pub struct NoopClientAppResolver;

impl ClientAppResolver for NoopClientAppResolver {
    fn resolve(&self, _: SocketAddr, _: SocketAddr) -> Option<SourceApp> {
        None
    }
}

pub(crate) type SharedClientAppResolver = Arc<dyn ClientAppResolver>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_app_serializes_without_unknown_fields() {
        let json = serde_json::to_value(SourceApp::default()).unwrap();
        assert_eq!(json, serde_json::json!({}));

        let app = SourceApp {
            pid: Some(42),
            name: Some("Safari".into()),
            bundle_id: Some("com.apple.Safari".into()),
            path: Some("/Applications/Safari.app/Contents/MacOS/Safari".into()),
        };
        let roundtripped: SourceApp =
            serde_json::from_value(serde_json::to_value(&app).unwrap()).unwrap();
        assert_eq!(roundtripped, app);
    }

    #[test]
    fn noop_resolver_returns_none() {
        let addr = "127.0.0.1:54321".parse().unwrap();
        assert!(NoopClientAppResolver.resolve(addr, addr).is_none());
    }
}
