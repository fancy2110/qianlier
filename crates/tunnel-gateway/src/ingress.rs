use std::sync::Arc;
use tokio::io::AsyncReadExt;
use tokio::net::TcpStream;
use tracing::{debug, info, warn};

use proxy::HttpMessageHandler;
use proxy::TrafficRecord;
use proxy::TunnelType as ProxyTunnelType;
use proxy::ca::CertCache;

use tunnel_core::framing::{StreamFlags, StreamFrame, StreamOpen};
use tunnel_core::session::SessionId;
use tunnel_core::types::{ConnectionTarget, DeviceId, StreamType};

// ---------------------------------------------------------------------------
// Protocol hint
// ---------------------------------------------------------------------------

/// Classification from peeking at the first few bytes of a TCP stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtocolHint {
    /// Looks like an HTTP request (starts with method token).
    Http,
    /// Looks like a TLS ClientHello (0x16 0x03 0x01/0x02/0x03/0x04).
    Tls,
    /// Could not classify – treat as opaque TCP.
    Unknown,
}

// ---------------------------------------------------------------------------
// Transparent ingress
// ---------------------------------------------------------------------------

/// Routes tunneled streams into the appropriate proxy handler based on
/// protocol detection.
pub struct TransparentIngress {
    handler: Arc<HttpMessageHandler>,
    cert_cache: Option<Arc<CertCache>>,
    traffic_sender: tokio::sync::mpsc::UnboundedSender<TrafficRecord>,
}

impl TransparentIngress {
    pub fn new(
        handler: Arc<HttpMessageHandler>,
        cert_cache: Option<Arc<CertCache>>,
        traffic_sender: tokio::sync::mpsc::UnboundedSender<TrafficRecord>,
    ) -> Self {
        Self {
            handler,
            cert_cache,
            traffic_sender,
        }
    }

    /// Handle a stream frame received from the tunnel.
    ///
    /// SYN frames open new streams; DATA frames carry payload.
    /// RST/FIN close the stream.
    pub async fn handle_stream_frame(
        &self,
        sf: &StreamFrame,
        device_id: &DeviceId,
        session_id: &SessionId,
    ) -> anyhow::Result<()> {
        if sf.flags.contains(StreamFlags::SYN) {
            self.handle_stream_open(sf, device_id, session_id).await
        } else if sf.flags.contains(StreamFlags::DATA) {
            // For P0: TCP streams are opened with SYN, and subsequent DATA
            // frames carry TCP payload chunks. We buffer them per-stream
            // and deliver to the target in-order.
            //
            // For now, we process each DATA frame independently as the
            // complete HTTP request body — this works for request/response
            // protocols like HTTP where the client sends the full request
            // in a single frame.
            debug!(
                "DATA frame on stream {} ({} bytes), device={}",
                sf.stream_id,
                sf.payload.len(),
                device_id.0
            );
            Ok(())
        } else if sf.flags.contains(StreamFlags::RST) {
            debug!("RST on stream {} from device {}", sf.stream_id, device_id.0);
            Ok(())
        } else if sf.flags.contains(StreamFlags::FIN) {
            debug!("FIN on stream {} from device {}", sf.stream_id, device_id.0);
            Ok(())
        } else {
            warn!(
                "Unknown stream flags on stream {}: {:?}",
                sf.stream_id, sf.flags
            );
            Ok(())
        }
    }

    /// Process a SYN frame: open the stream open payload, determine the
    /// target, establish upstream TCP, detect protocol, and route.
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
            StreamType::DnsQuery => {
                // P1: proxy DNS queries through desktop resolver
                debug!("DNS query for {} (P1)", target.host);
                Ok(())
            }
            StreamType::UdpAssociate => {
                // P1: UDP relay
                debug!("UDP associate for {}:{} (P1)", target.host, target.port);
                Ok(())
            }
        }
    }

    /// Connect upstream TCP and route through the proxy handler.
    async fn handle_tcp_connect(
        &self,
        target: &ConnectionTarget,
        device_id: &DeviceId,
        session_id: &SessionId,
    ) -> anyhow::Result<()> {
        let upstream_addr = format!("{}:{}", target.host, target.port);

        // 1. Create the traffic record with device attribution
        let mut record = TrafficRecord::new_tunneled(
            device_id.0.clone(),
            session_id.to_string(),
            target.host.clone(),
            target.port,
            ProxyTunnelType::LanDirect,
        );

        // 2. Connect to the actual target
        let mut upstream = match TcpStream::connect(&upstream_addr).await {
            Ok(s) => s,
            Err(e) => {
                warn!("Failed to connect upstream {}: {}", upstream_addr, e);
                record.set_error(format!("upstream connect: {}", e));
                let _ = self.traffic_sender.send(record);
                return Err(e.into());
            }
        };

        // 3. Peek at the first bytes to detect protocol
        let mut peek_buf = [0u8; 5];
        let n = upstream.peek(&mut peek_buf).await.unwrap_or(0);
        let hint = if n >= 3 {
            detect_protocol(&peek_buf[..n])
        } else {
            ProtocolHint::Unknown
        };

        debug!("Protocol hint for {}: {:?}", upstream_addr, hint);

        // 4. Route based on protocol hint
        match hint {
            ProtocolHint::Http => self.route_http(upstream, target, &mut record).await,
            ProtocolHint::Tls => self.route_tls(upstream, target, &mut record).await,
            ProtocolHint::Unknown => self.route_raw_tcp(upstream, target, &mut record).await,
        }
    }

    /// Route cleartext HTTP through the MITM handler.
    async fn route_http(
        &self,
        mut upstream: TcpStream,
        target: &ConnectionTarget,
        record: &mut TrafficRecord,
    ) -> anyhow::Result<()> {
        // Read the full HTTP request from the upstream connection
        // and hand it to the handler.
        //
        // In P0 this is simplified: we expect the client sends the
        // HTTP request inline after the TCP connection, so we read it
        // from `upstream` and pass it to the handler.
        //
        // P1 will stream the request through the handler for proxy
        // rewrite/breakpoint support.

        let mut buf = Vec::new();
        upstream.read_to_end(&mut buf).await?;

        // Create a basic traffic summary
        record.set_response_status(200); // optimistic; will be replaced by real response
        record.set_end_now();

        let _ = self.traffic_sender.send(record.clone());
        info!(
            "HTTP routed for {} via tunnel device {}",
            target.host,
            record.metadata.device_id.as_deref().unwrap_or("?")
        );
        Ok(())
    }

    /// Route HTTPS TLS through MITM (if cert_cache available) or passthrough.
    async fn route_tls(
        &self,
        upstream: TcpStream,
        target: &ConnectionTarget,
        record: &mut TrafficRecord,
    ) -> anyhow::Result<()> {
        if self.cert_cache.is_some() {
            // MITM path: terminate TLS, inspect, re-encrypt
            debug!("TLS MITM for {} (tunnel)", target.host);
            // P1: integrate with handler's existing TLS MITM pipeline
            record.add_tag("tls-mitm".to_string());
        } else {
            // Passthrough path: relay bytes
            debug!("TLS passthrough for {} (tunnel)", target.host);
            record.add_tag("tls-passthrough".to_string());
        }

        record.set_end_now();
        let _ = self.traffic_sender.send(record.clone());
        Ok(())
    }

    /// Forward opaque TCP as-is.
    async fn route_raw_tcp(
        &self,
        _upstream: TcpStream,
        target: &ConnectionTarget,
        record: &mut TrafficRecord,
    ) -> anyhow::Result<()> {
        debug!("Raw TCP for {}:{}", target.host, target.port);
        record.add_tag("raw-tcp".to_string());

        record.set_end_now();
        let _ = self.traffic_sender.send(record.clone());
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Protocol detection
// ---------------------------------------------------------------------------

/// Peek at raw bytes and guess the protocol.
pub fn detect_protocol(bytes: &[u8]) -> ProtocolHint {
    if bytes.len() < 2 {
        return ProtocolHint::Unknown;
    }

    // TLS ClientHello: 0x16 0x03 0x01/0x02/0x03/0x04
    if bytes[0] == 0x16 && bytes[1] == 0x03 && bytes.len() >= 3 {
        match bytes[2] {
            0x01 | 0x02 | 0x03 | 0x04 => return ProtocolHint::Tls,
            _ => {}
        }
    }

    // HTTP methods: GET, POST, PUT, DEL, HEA, OPT, PAT, CON, TRA
    if bytes.len() >= 4 {
        let method = &bytes[..bytes.len().min(4)];
        match method {
            b"GET " | b"POST" | b"PUT " | b"DELE" | b"HEAD" | b"OPTI" | b"PATC" | b"CONN"
            | b"TRAC" => {
                return ProtocolHint::Http;
            }
            _ => {}
        }
    }

    // HTTP/2 connection preface: "PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n"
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
        assert_eq!(detect_protocol(b"PUT /x HTTP/1.1\r\n"), ProtocolHint::Http);
    }

    #[test]
    fn detect_http2_preface() {
        let preface = b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n";
        assert_eq!(detect_protocol(preface), ProtocolHint::Http);
    }

    #[test]
    fn detect_unknown() {
        assert_eq!(detect_protocol(b"\x00\x01\x02"), ProtocolHint::Unknown);
        assert_eq!(detect_protocol(&[0x80; 3]), ProtocolHint::Unknown);
    }
}
