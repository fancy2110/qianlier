//! DNS proxy for tunneled mobile DNS queries.
//!
//! Mobile clients send DNS queries via the tunnel. The desktop gateway
//! resolves them, records the result, and sends the response back.
//!
//! P0: UDP forwarding to the system resolver. Response relay is
//! wire-frame encoded and sent back on the same stream.
//! P1: full DNS-over-HTTPS, caching, and per-device query logging.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Mutex;
use std::time::Instant;

use tokio::net::UdpSocket;
use tracing::debug;

use crate::sync;

/// A lightweight DNS proxy that forwards tunneled DNS queries to
/// the system-configured upstream resolver.
pub struct DnsProxy {
    upstream: SocketAddr,
    local_bind: SocketAddr,
}

impl DnsProxy {
    /// Create a new DNS proxy.
    ///
    /// `upstream` is the DNS resolver to forward to (e.g. `8.8.8.8:53`).
    /// `local_bind` is the local UDP address to bind for receiving responses.
    pub fn new(upstream: SocketAddr, local_bind: SocketAddr) -> Self {
        Self {
            upstream,
            local_bind,
        }
    }

    /// Forward a raw DNS query (wire format) and return the response bytes.
    ///
    /// In P0 this is a simple UDP exchange.
    pub async fn resolve(&self, query: &[u8]) -> anyhow::Result<Vec<u8>> {
        let socket = UdpSocket::bind(self.local_bind).await?;
        socket.connect(self.upstream).await?;
        socket.send(query).await?;

        let mut buf = vec![0u8; 512]; // DNS over UDP max = 512 bytes
        let n = socket.recv(&mut buf).await?;
        buf.truncate(n);
        debug!("DNS proxy: {} bytes response from {}", n, self.upstream);
        Ok(buf)
    }
}

/// In-memory DNS query/response cache (P1).
#[derive(Debug, Default)]
pub struct DnsCache {
    entries: Mutex<HashMap<Vec<u8>, (Vec<u8>, Instant)>>,
}

impl DnsCache {
    const TTL: std::time::Duration = std::time::Duration::from_secs(60);

    pub fn new() -> Self {
        Self::default()
    }

    pub fn get(&self, query: &[u8]) -> Option<Vec<u8>> {
        let entries = sync::lock(&self.entries, "dns_cache");
        if let Some((response, cached_at)) = entries.get(query) {
            if cached_at.elapsed() < Self::TTL {
                return Some(response.clone());
            }
        }
        None
    }

    pub fn set(&self, query: Vec<u8>, response: Vec<u8>) {
        let mut entries = sync::lock(&self.entries, "dns_cache");
        entries.insert(query, (response, Instant::now()));
        // Evict stale entries periodically
        if entries.len() > 256 {
            entries.retain(|_, (_, t)| t.elapsed() < Self::TTL);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dns_cache_basic_put_get() {
        let cache = DnsCache::new();
        let query = b"\x00\x01\x01\x00\x00\x01\x00\x00\x00\x00\x00\x00\x07example\x03com\x00\x00\x01\x00\x01".to_vec();
        let response = vec![0x00, 0x01, 0x81, 0x80];
        cache.set(query.clone(), response.clone());
        assert_eq!(cache.get(&query), Some(response));
    }

    #[test]
    fn dns_cache_expiry() {
        let cache = DnsCache::new();
        let query = b"test-query".to_vec();
        cache.set(query.clone(), vec![1, 2, 3]);
        {
            let mut entries = sync::lock(&cache.entries, "dns_cache");
            if let Some((_, t)) = entries.get_mut(&query) {
                *t = Instant::now() - std::time::Duration::from_secs(120);
            }
        }
        assert_eq!(cache.get(&query), None);
    }

    #[test]
    fn dns_proxy_constructor() {
        use std::net::{IpAddr, Ipv4Addr};
        let upstream: SocketAddr = (IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)), 53).into();
        let local: SocketAddr = (IpAddr::V4(Ipv4Addr::new(0, 0, 0, 0)), 0).into();
        let proxy = DnsProxy::new(upstream, local);
        assert_eq!(proxy.upstream, upstream);
    }
}
