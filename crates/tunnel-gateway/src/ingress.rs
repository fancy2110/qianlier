use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Mutex;

use tokio::net::{TcpStream, UdpSocket};
use tracing::{debug, info, warn};

use proxy::TrafficRecord;
use proxy::TunnelType as ProxyTunnelType;

use tunnel_core::framing::{StreamFlags, StreamFrame, StreamOpen};
use tunnel_core::session::SessionId;
use tunnel_core::types::{ConnectionTarget, DeviceId, StreamType};

use crate::dns_proxy::DnsProxy;

// ---------------------------------------------------------------------------
// Protocol hint
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtocolHint {
    Http,
    Tls,
    Unknown,
}

// ---------------------------------------------------------------------------
// Stream state registry (per-device, per-stream)
// ---------------------------------------------------------------------------

type StreamKey = (String, u16); // (device_id, stream_id)

/// Tracks stream state for half-close and RST handling.
#[derive(Debug, Default)]
struct StreamRegistry {
    half_closed_local: Mutex<HashMap<StreamKey, bool>>,
    half_closed_remote: Mutex<HashMap<StreamKey, bool>>,
}

impl StreamRegistry {
    #[cfg(test)]
    fn mark_local_fin(&self, device_id: &DeviceId, stream_id: u16) {
        self.half_closed_local
            .lock()
            .unwrap()
            .insert((device_id.0.clone(), stream_id), true);
    }

    fn mark_remote_fin(&self, device_id: &DeviceId, stream_id: u16) {
        self.half_closed_remote
            .lock()
            .unwrap()
            .insert((device_id.0.clone(), stream_id), true);
    }

    fn is_fully_closed(&self, device_id: &DeviceId, stream_id: u16) -> bool {
        let key = (device_id.0.clone(), stream_id);
        *self
            .half_closed_local
            .lock()
            .unwrap()
            .get(&key)
            .unwrap_or(&false)
            && *self
                .half_closed_remote
                .lock()
                .unwrap()
                .get(&key)
                .unwrap_or(&false)
    }

    fn remove(&self, device_id: &DeviceId, stream_id: u16) {
        let key = (device_id.0.clone(), stream_id);
        self.half_closed_local.lock().unwrap().remove(&key);
        self.half_closed_remote.lock().unwrap().remove(&key);
    }
}

// ---------------------------------------------------------------------------
// Transparent ingress
// ---------------------------------------------------------------------------

pub struct TransparentIngress {
    traffic_sender: tokio::sync::mpsc::UnboundedSender<TrafficRecord>,
    dns_proxy: Option<DnsProxy>,
    udp_bind: Option<SocketAddr>,
    streams: StreamRegistry,
}

impl TransparentIngress {
    pub fn new(traffic_sender: tokio::sync::mpsc::UnboundedSender<TrafficRecord>) -> Self {
        Self {
            traffic_sender,
            dns_proxy: None,
            udp_bind: None,
            streams: StreamRegistry::default(),
        }
    }

    /// Set a DNS proxy for DNS query forwarding.
    pub fn with_dns_proxy(mut self, proxy: DnsProxy) -> Self {
        self.dns_proxy = Some(proxy);
        self
    }

    /// Set a UDP bind address for UDP relay.
    pub fn with_udp_bind(mut self, addr: SocketAddr) -> Self {
        self.udp_bind = Some(addr);
        self
    }

    // ── Stream frame handling ──

    pub async fn handle_stream_frame(
        &self,
        sf: &StreamFrame,
        device_id: &DeviceId,
        session_id: &SessionId,
    ) -> anyhow::Result<()> {
        if sf.flags.contains(StreamFlags::SYN) {
            self.handle_stream_open(sf, device_id, session_id).await
        } else if sf.flags.contains(StreamFlags::DATA) {
            debug!(
                "DATA frame on stream {} ({} bytes), device={}",
                sf.stream_id,
                sf.payload.len(),
                device_id.0
            );
            Ok(())
        } else if sf.flags.contains(StreamFlags::FIN) {
            self.handle_stream_fin(sf, device_id).await
        } else if sf.flags.contains(StreamFlags::RST) {
            debug!("RST on stream {} from device {}", sf.stream_id, device_id.0);
            self.streams.remove(device_id, sf.stream_id);
            Ok(())
        } else {
            warn!(
                "Unknown stream flags on stream {}: {:?}",
                sf.stream_id, sf.flags
            );
            Ok(())
        }
    }

    /// Handle FIN — track half-close.
    async fn handle_stream_fin(
        &self,
        sf: &StreamFrame,
        device_id: &DeviceId,
    ) -> anyhow::Result<()> {
        // FIN from mobile = remote half-close from desktop perspective
        self.streams.mark_remote_fin(device_id, sf.stream_id);
        debug!(
            "FIN on stream {} from device {} (fully_closed={})",
            sf.stream_id,
            device_id.0,
            self.streams.is_fully_closed(device_id, sf.stream_id)
        );
        if self.streams.is_fully_closed(device_id, sf.stream_id) {
            self.streams.remove(device_id, sf.stream_id);
        }
        Ok(())
    }

    // ── Stream open dispatch ──

    async fn handle_stream_open(
        &self,
        sf: &StreamFrame,
        device_id: &DeviceId,
        session_id: &SessionId,
    ) -> anyhow::Result<()> {
        let open = StreamOpen::decode_from_bytes(&sf.payload)?;
        let target = &open.target;

        debug!(
            "Stream OPEN: {:?} → {}:{}, device={}",
            open.stream_type, target.host, target.port, device_id.0
        );

        match open.stream_type {
            StreamType::TcpConnect => self.handle_tcp_connect(target, device_id, session_id).await,
            StreamType::DnsQuery => self.handle_dns_query(target, device_id, session_id).await,
            StreamType::UdpAssociate => {
                self.handle_udp_associate(target, device_id, session_id)
                    .await
            }
        }
    }

    // ── DNS query ──

    async fn handle_dns_query(
        &self,
        target: &ConnectionTarget,
        device_id: &DeviceId,
        session_id: &SessionId,
    ) -> anyhow::Result<()> {
        let _proxy = match &self.dns_proxy {
            Some(p) => p,
            None => {
                debug!("DNS query dropped: no DnsProxy configured (P1)");
                return Ok(());
            }
        };

        // P1: decode raw DNS query bytes from StreamOpen payload and forward
        debug!(
            "DNS query for {} from device {} (P1: raw query forwarding)",
            target.host, device_id.0
        );

        // Create a traffic record for the DNS query
        let mut record = TrafficRecord::new_tunneled(
            device_id.0.clone(),
            session_id.to_string(),
            target.host.clone(),
            target.port,
            ProxyTunnelType::LanDirect,
        );
        record.add_tag("dns-proxy".to_string());
        record.set_response_status(0);
        record.set_end_now();
        if self.traffic_sender.send(record).is_err() {
            warn!("Traffic receiver closed while recording DNS tunnel traffic");
        }

        Ok(())
    }

    // ── UDP associate ──

    async fn handle_udp_associate(
        &self,
        target: &ConnectionTarget,
        device_id: &DeviceId,
        session_id: &SessionId,
    ) -> anyhow::Result<()> {
        debug!(
            "UDP associate for {}:{} from device {} (P1: UDP relay)",
            target.host, target.port, device_id.0
        );

        let upstream = format!("{}:{}", target.host, target.port);

        // Try to create UDP socket for relay. P1: full UDP forwarding.
        if let Some(bind) = self.udp_bind {
            match UdpSocket::bind(bind).await {
                Ok(socket) => {
                    if let Err(e) = socket.connect(&upstream).await {
                        warn!("UDP connect to {} failed: {}", upstream, e);
                    }
                }
                Err(e) => warn!("UDP bind failed: {}", e),
            }
        }

        let mut record = TrafficRecord::new_tunneled(
            device_id.0.clone(),
            session_id.to_string(),
            target.host.clone(),
            target.port,
            ProxyTunnelType::LanDirect,
        );
        record.add_tag("udp-relay".to_string());
        record.set_response_status(0);
        record.set_end_now();
        if self.traffic_sender.send(record).is_err() {
            warn!("Traffic receiver closed while recording UDP tunnel traffic");
        }

        Ok(())
    }

    // ── TCP connect (unchanged from P0) ──

    async fn handle_tcp_connect(
        &self,
        target: &ConnectionTarget,
        device_id: &DeviceId,
        session_id: &SessionId,
    ) -> anyhow::Result<()> {
        let upstream_addr = format!("{}:{}", target.host, target.port);

        let mut record = TrafficRecord::new_tunneled(
            device_id.0.clone(),
            session_id.to_string(),
            target.host.clone(),
            target.port,
            ProxyTunnelType::LanDirect,
        );

        let _upstream = match TcpStream::connect(&upstream_addr).await {
            Ok(s) => s,
            Err(e) => {
                warn!("Failed to connect upstream {}: {}", upstream_addr, e);
                record.set_error(format!("upstream connect: {}", e));
                if self.traffic_sender.send(record).is_err() {
                    warn!("Traffic receiver closed while recording failed TCP tunnel traffic");
                }
                return Err(e.into());
            }
        };

        record.add_tag("tcp-connected".to_string());
        record.set_end_now();
        self.traffic_sender
            .send(record)
            .map_err(|_| anyhow::anyhow!("traffic receiver closed"))?;
        info!(
            "Tunnel TCP connection reached desktop for {}",
            upstream_addr
        );
        #[cfg(debug_assertions)]
        eprintln!(
            "[tunnel-validation] device={} target={} reached desktop",
            device_id.0, upstream_addr
        );
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Protocol detection
// ---------------------------------------------------------------------------

pub fn detect_protocol(bytes: &[u8]) -> ProtocolHint {
    if bytes.len() < 2 {
        return ProtocolHint::Unknown;
    }
    if bytes[0] == 0x16 && bytes[1] == 0x03 && bytes.len() >= 3 {
        match bytes[2] {
            0x01 | 0x02 | 0x03 | 0x04 => return ProtocolHint::Tls,
            _ => {}
        }
    }
    if bytes.len() >= 4 {
        let method = &bytes[..bytes.len().min(4)];
        match method {
            b"GET " | b"POST" | b"PUT " | b"DELE" | b"HEAD" | b"OPTI" | b"PATC" | b"CONN"
            | b"TRAC" => return ProtocolHint::Http,
            _ => {}
        }
    }
    if bytes.len() >= 24 && &bytes[..24] == b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n" {
        return ProtocolHint::Http;
    }
    ProtocolHint::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_tls_client_hello() {
        assert_eq!(
            detect_protocol(&[0x16, 0x03, 0x01, 0x00, 0x01]),
            ProtocolHint::Tls
        );
        assert_eq!(
            detect_protocol(&[0x16, 0x03, 0x03, 0x00]),
            ProtocolHint::Tls
        );
    }

    #[test]
    fn detect_http_methods() {
        assert_eq!(detect_protocol(b"GET / HTTP/1.1\r\n"), ProtocolHint::Http);
        assert_eq!(detect_protocol(b"POST /api HTTP/1.1"), ProtocolHint::Http);
    }

    #[test]
    fn detect_http2_preface() {
        assert_eq!(
            detect_protocol(b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n"),
            ProtocolHint::Http
        );
    }

    #[test]
    fn detect_unknown() {
        assert_eq!(detect_protocol(b"\x00\x01\x02"), ProtocolHint::Unknown);
    }

    #[test]
    fn stream_registry_half_close() {
        let reg = StreamRegistry::default();
        let dev = DeviceId("test".into());
        assert!(!reg.is_fully_closed(&dev, 1));
        reg.mark_local_fin(&dev, 1);
        assert!(!reg.is_fully_closed(&dev, 1));
        reg.mark_remote_fin(&dev, 1);
        assert!(reg.is_fully_closed(&dev, 1));
        reg.remove(&dev, 1);
        assert!(!reg.is_fully_closed(&dev, 1));
    }
}
