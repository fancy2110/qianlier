use crate::ca::{CertCache, GeneratedCert};
use crate::handler::HttpMessageHandler;
use crate::record::TrafficRecord;
use crate::websocket::WsFrame;
use bytes::Bytes;
use http::{Request, Response, StatusCode};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use rustls::ServerConfig;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio_rustls::TlsAcceptor;
use tracing::{debug, error, info, warn};

pub async fn handle_connect_tunnel(
    req: Request<Incoming>,
    client_addr: SocketAddr,
    server_addr: SocketAddr,
    cert_cache: Arc<CertCache>,
    traffic_sender: mpsc::UnboundedSender<TrafficRecord>,
    handler: Arc<HttpMessageHandler>,
) -> Result<Response<http_body_util::Full<Bytes>>, hyper::Error> {
    use http_body_util::Full;

    let Some(authority) = req.uri().authority() else {
        return Ok(Response::builder()
            .status(StatusCode::BAD_REQUEST)
            .body(Full::new(Bytes::from("Bad Request: missing host")))
            .unwrap());
    };

    let hostname = authority.host().to_string();
    let upstream_port = authority.port_u16().unwrap_or(443);
    debug!(
        "CONNECT tunnel requested for: {}:{}",
        hostname, upstream_port
    );

    let generated_cert = match cert_cache.get_or_sign(&hostname) {
        Ok(c) => c,
        Err(e) => {
            error!("Failed to generate certificate for {}: {}", hostname, e);
            return Ok(Response::builder()
                .status(StatusCode::INTERNAL_SERVER_ERROR)
                .body(Full::new(Bytes::from("Certificate generation failed")))
                .unwrap());
        }
    };

    let tls_config = match build_tls_config(&generated_cert) {
        Ok(c) => c,
        Err(e) => {
            error!("Failed to build TLS config: {}", e);
            return Ok(Response::builder()
                .status(StatusCode::INTERNAL_SERVER_ERROR)
                .body(Full::new(Bytes::from("TLS config failed")))
                .unwrap());
        }
    };

    let acceptor = TlsAcceptor::from(Arc::new(tls_config));

    tokio::spawn(async move {
        match hyper::upgrade::on(req).await {
            Ok(upgraded) => {
                let io = TokioIo::new(upgraded);
                mitm_relay(
                    io,
                    acceptor,
                    hostname,
                    upstream_port,
                    client_addr,
                    server_addr,
                    traffic_sender,
                    handler,
                )
                .await;
            }
            Err(e) => {
                error!("CONNECT upgrade failed: {}", e);
            }
        }
    });

    Ok(Response::builder()
        .status(StatusCode::OK)
        .body(Full::new(Bytes::from("Connection Established")))
        .unwrap())
}

pub async fn handle_connect_passthrough(
    req: Request<Incoming>,
    client_addr: SocketAddr,
    server_addr: SocketAddr,
    traffic_sender: mpsc::UnboundedSender<TrafficRecord>,
) -> Result<Response<http_body_util::Full<Bytes>>, hyper::Error> {
    use http_body_util::Full;

    let Some(authority) = req.uri().authority() else {
        return Ok(Response::builder()
            .status(StatusCode::BAD_REQUEST)
            .body(Full::new(Bytes::from("Bad Request: missing host")))
            .unwrap());
    };

    let hostname = authority.host().to_string();
    let upstream_port = authority.port_u16().unwrap_or(443);
    debug!(
        "CONNECT passthrough requested for: {}:{}",
        hostname, upstream_port
    );

    tokio::spawn(async move {
        match hyper::upgrade::on(req).await {
            Ok(upgraded) => {
                passthrough_relay(
                    TokioIo::new(upgraded),
                    hostname,
                    upstream_port,
                    client_addr,
                    server_addr,
                    traffic_sender,
                )
                .await;
            }
            Err(err) => {
                error!("CONNECT passthrough upgrade failed: {}", err);
            }
        }
    });

    Ok(Response::builder()
        .status(StatusCode::OK)
        .body(Full::new(Bytes::from("Connection Established")))
        .unwrap())
}

fn build_tls_config(cert: &GeneratedCert) -> Result<ServerConfig, rustls::Error> {
    let cert_chain = vec![
        rustls_pemfile::certs(&mut cert.cert_pem.as_bytes())
            .collect::<Result<Vec<_>, _>>()
            .map_err(|_| rustls::Error::General("bad cert".to_string()))?,
    ];

    let key = rustls_pemfile::private_key(&mut cert.key_pem.as_bytes())
        .map_err(|_| rustls::Error::General("bad key".to_string()))?
        .ok_or(rustls::Error::General("no key found".to_string()))?;

    let provider = rustls::crypto::CryptoProvider::get_default()
        .ok_or(rustls::Error::General("no crypto provider".to_string()))?;

    let mut config = ServerConfig::builder_with_provider(provider.clone())
        .with_protocol_versions(&[&rustls::version::TLS12, &rustls::version::TLS13])
        .map_err(|_| rustls::Error::General("bad protocol versions".to_string()))?
        .with_no_client_auth()
        .with_single_cert(cert_chain.into_iter().flatten().collect(), key)?;

    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(config)
}

async fn passthrough_relay<I>(
    mut client_io: I,
    hostname: String,
    upstream_port: u16,
    client_addr: SocketAddr,
    server_addr: SocketAddr,
    traffic_sender: mpsc::UnboundedSender<TrafficRecord>,
) where
    I: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let upstream_addr = format!("{}:{}", hostname, upstream_port);
    let mut upstream_tcp = match TcpStream::connect(&upstream_addr).await {
        Ok(stream) => stream,
        Err(err) => {
            error!(
                "Failed to connect passthrough upstream {}: {}",
                upstream_addr, err
            );
            return;
        }
    };

    send_connect_record(&hostname, client_addr, server_addr, false, &traffic_sender);

    if let Err(err) = tokio::io::copy_bidirectional(&mut client_io, &mut upstream_tcp).await {
        debug!("CONNECT passthrough relay closed for {}: {}", hostname, err);
    }
}

/// MITM relay: decrypt client TLS and serve HTTP over the decrypted stream.
/// Requests then use the normal handler, including response body capture.
async fn mitm_relay<I>(
    client_io: I,
    acceptor: TlsAcceptor,
    hostname: String,
    upstream_port: u16,
    client_addr: SocketAddr,
    server_addr: SocketAddr,
    traffic_sender: mpsc::UnboundedSender<TrafficRecord>,
    handler: Arc<HttpMessageHandler>,
) where
    I: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    // ── Step 1: Accept TLS from client with our signed cert ──
    let client_tls = match acceptor.accept(client_io).await {
        Ok(s) => s,
        Err(e) => {
            // The client aborted during TLS negotiation. When this looks like a
            // trust rejection (UnknownCA / bad certificate) it means the proxy CA
            // is not installed; surface a notice so the UI can guide installation.
            warn!(
                "Client TLS handshake failed for {} from {}: {}. \
                 Install the proxy CA certificate on the client to fix this.",
                hostname, client_addr, e
            );
            if let Some(notice) = crate::notice::ProxyNotice::client_cert_untrusted(
                hostname.as_str(),
                client_addr.to_string(),
                &e,
            ) {
                info!(
                    target: "qianlier_proxy",
                    host = %hostname,
                    client = %client_addr,
                    "proxy.notice.cert_untrusted"
                );
                handler.notify(notice);
            }
            return;
        }
    };

    let alpn = client_tls.get_ref().1.alpn_protocol();
    info!(
        "MITM TLS accepted for {} from {} (ALPN: {:?})",
        hostname, client_addr, alpn
    );

    // Record the CONNECT handshake, then parse decrypted HTTP messages so the
    // normal handler can capture headers and bodies before forwarding upstream.
    send_connect_record(&hostname, client_addr, server_addr, true, &traffic_sender);

    let service = service_fn(move |request: Request<Incoming>| {
        let handler = handler.clone();
        async move {
            handler
                .handle_decrypted_request(request, client_addr, server_addr)
                .await
        }
    });

    let connection = hyper::server::conn::http1::Builder::new()
        .keep_alive(true)
        .serve_connection(TokioIo::new(client_tls), service)
        .with_upgrades();

    if let Err(err) = connection.await {
        debug!(
            "MITM HTTP connection closed for {}:{}: {}",
            hostname, upstream_port, err
        );
    }
}

fn send_connect_record(
    hostname: &str,
    client_addr: SocketAddr,
    server_addr: SocketAddr,
    tls_enabled: bool,
    traffic_sender: &mpsc::UnboundedSender<TrafficRecord>,
) {
    use crate::record::{RequestRecord, ResponseRecord};
    let mut request_headers = std::collections::HashMap::new();
    request_headers.insert("Host".to_string(), vec![hostname.to_string()]);

    let request_record = RequestRecord {
        method: "CONNECT".to_string(),
        uri: format!("https://{}", hostname),
        scheme: Some("https".to_string()),
        host: Some(hostname.to_string()),
        path: "/".to_string(),
        query: None,
        headers: request_headers,
        body: None,
        content_length: None,
        content_type: None,
    };
    let mut response_headers = std::collections::HashMap::new();
    response_headers.insert(
        "X-Qianlier-Tunnel".to_string(),
        vec!["TLS decrypted; HTTP messages inspected by Qianlier".to_string()],
    );

    let response_record = ResponseRecord {
        status_code: 200,
        status_text: "Connection Established".to_string(),
        headers: response_headers,
        body: None,
        content_type: None,
        content_length: None,
        body_omitted: false,
    };
    let mut traffic = TrafficRecord::new(request_record, client_addr, server_addr);
    traffic.set_response(response_record);
    traffic.set_tls_info(tls_enabled, None);
    if traffic_sender.send(traffic).is_err() {
        debug!("CONNECT traffic receiver dropped");
    }
}

/// Connection-level WebSocket frame aggregator.
///
/// Collects every frame sniffed on one tunnel connection and emits a single
/// `TrafficRecord` whose `ws_frames` holds the ordered frame stream. The
/// record is flushed on `finish` (connection close) or immediately when a
/// Close frame is observed.
pub struct WsConnectionTracker {
    frames: Vec<WsFrame>,
    sequence: u64,
    hostname: String,
    client_addr: SocketAddr,
    server_addr: SocketAddr,
    finished: bool,
}

impl WsConnectionTracker {
    pub fn new(hostname: String, client_addr: SocketAddr, server_addr: SocketAddr) -> Self {
        Self {
            frames: Vec::new(),
            sequence: 0,
            hostname,
            client_addr,
            server_addr,
            finished: false,
        }
    }

    /// Inspect one data chunk for a leading WebSocket frame and collect it.
    /// Returns true when a Close frame ends the connection.
    pub fn observe(&mut self, data: &[u8], from_client: bool) -> bool {
        if self.finished || data.len() < 2 {
            return self.finished;
        }
        // Probe offsets 0..=3 to tolerate limited frame misalignment.
        for offset in 0..=3 {
            if offset >= data.len() || data.len() - offset < 2 {
                break;
            }
            let first_byte = data[offset];
            let opcode = first_byte & 0x0F;
            let is_fin = (first_byte & 0x80) != 0;
            if !is_fin || !matches!(opcode, 1 | 2 | 8 | 9 | 10) {
                continue;
            }
            if let Some(frame) = WsFrame::parse(&data[offset..], from_client, self.sequence) {
                let is_close = opcode == 8;
                self.sequence += 1;
                self.frames.push(frame);
                if is_close {
                    self.finished = true;
                }
                break;
            }
        }
        self.finished
    }

    /// Number of frames collected so far.
    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    /// Flush one aggregated record carrying every collected frame. No record
    /// is emitted when the connection carried no recognizable frames.
    pub fn finish(self, traffic_sender: &mpsc::UnboundedSender<TrafficRecord>) {
        if self.frames.is_empty() {
            return;
        }
        let record = TrafficRecord::from_ws_frames(
            self.frames,
            self.client_addr,
            self.server_addr,
            &self.hostname,
        );
        if traffic_sender.send(record).is_err() {
            debug!("WS frame traffic sender closed for {}", self.hostname);
        }
    }
}

/// Side-channel WebSocket frame detection.
///
/// Scans a data chunk for valid WebSocket frames and sends them through
/// the traffic sender for UI display. Does not affect the relay data flow.
fn sniff_ws_frames(
    data: &[u8],
    from_client: bool,
    sequence: &mut u64,
    hostname: &str,
    client_addr: SocketAddr,
    server_addr: SocketAddr,
    traffic_sender: &mpsc::UnboundedSender<TrafficRecord>,
) {
    if data.len() < 2 {
        return;
    }

    // Scan offsets to handle potential frame misalignment.
    // Each offset is checked independently for valid WS frame headers.
    for offset in 0..=3 {
        if offset >= data.len() || data.len() - offset < 2 {
            break;
        }
        let first_byte = data[offset];
        let opcode = first_byte & 0x0F;
        let is_fin = (first_byte & 0x80) != 0;

        // Only try to parse if the byte at offset looks like a WebSocket frame header
        if !is_fin || !matches!(opcode, 1 | 2 | 8 | 9 | 10) {
            continue;
        }

        if let Some(frame) = WsFrame::parse(&data[offset..], from_client, *sequence) {
            *sequence += 1;
            let record = TrafficRecord::from_ws_frame(frame, client_addr, server_addr, hostname);
            if traffic_sender.send(record).is_err() {
                debug!("WS frame traffic sender closed for {}", hostname);
            }
            return; // Found a valid frame at this offset, stop scanning
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_addr() -> SocketAddr {
        "127.0.0.1:8080".parse().unwrap()
    }

    #[test]
    fn test_sniff_ws_text_frame_from_client() {
        // Mask key: 0x37FA213D, payload: "Hello" (5 bytes)
        let frame = b"\x81\x85\x37\xFA\x21\x3D\x7F\x9F\x4D\x51\x58";
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut seq: u64 = 0;

        sniff_ws_frames(
            frame,
            true,
            &mut seq,
            "example.com",
            test_addr(),
            test_addr(),
            &tx,
        );

        let record = rx.try_recv().unwrap();
        assert!(record.ws_frame.is_some());
        let ws = record.ws_frame.as_ref().unwrap();
        assert_eq!(ws.opcode, 1);
        assert_eq!(ws.opcode_label, "Text");
        assert!(ws.is_final);
        assert!(ws.is_masked);
        assert!(ws.from_client);
        assert_eq!(ws.payload_bytes, b"Hello");
        assert_eq!(ws.sequence, 0);
        assert_eq!(seq, 1);
        assert!(record.metadata.tags.contains(&"sent".to_string()));
    }

    #[test]
    fn test_sniff_ws_binary_frame_from_server() {
        // Server frame, unmasked, binary opcode, payload: 0x01 0x02 0x03
        let frame = b"\x82\x03\x01\x02\x03";
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut seq: u64 = 5;

        sniff_ws_frames(
            frame,
            false,
            &mut seq,
            "example.com",
            test_addr(),
            test_addr(),
            &tx,
        );

        let record = rx.try_recv().unwrap();
        let ws = record.ws_frame.as_ref().unwrap();
        assert_eq!(ws.opcode, 2);
        assert_eq!(ws.opcode_label, "Binary");
        assert!(!ws.is_masked);
        assert!(!ws.from_client);
        assert_eq!(ws.payload_bytes, &[0x01, 0x02, 0x03]);
        assert_eq!(ws.sequence, 5);
        assert_eq!(seq, 6);
        assert!(record.metadata.tags.contains(&"received".to_string()));
    }

    #[test]
    fn test_sniff_ws_control_frames() {
        let (tx, rx) = mpsc::unbounded_channel();
        let mut seq: u64 = 0;

        // Ping
        sniff_ws_frames(
            b"\x89\x00",
            false,
            &mut seq,
            "example.com",
            test_addr(),
            test_addr(),
            &tx,
        );
        assert_eq!(rx.len(), 1);

        // Pong
        sniff_ws_frames(
            b"\x8A\x00",
            false,
            &mut seq,
            "example.com",
            test_addr(),
            test_addr(),
            &tx,
        );
        assert_eq!(rx.len(), 2);

        // Close
        sniff_ws_frames(
            b"\x88\x00",
            false,
            &mut seq,
            "example.com",
            test_addr(),
            test_addr(),
            &tx,
        );
        assert_eq!(rx.len(), 3);
    }

    #[test]
    fn test_sniff_non_ws_data_is_ignored() {
        // HTTP/1.1 response line: "HTTP/1.1 200 OK\r\n"
        let http_data = b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\n<html>";
        let (tx, rx) = mpsc::unbounded_channel();
        let mut seq: u64 = 0;

        sniff_ws_frames(
            http_data,
            false,
            &mut seq,
            "example.com",
            test_addr(),
            test_addr(),
            &tx,
        );
        // 'H' (0x48) has opcode nibble 0x08 but FIN bit is not set (0x48 & 0x80 == 0)
        assert!(rx.is_empty());
    }

    #[test]
    fn test_sniff_empty_data() {
        let (tx, rx) = mpsc::unbounded_channel();
        let mut seq: u64 = 0;

        sniff_ws_frames(
            &[],
            false,
            &mut seq,
            "example.com",
            test_addr(),
            test_addr(),
            &tx,
        );
        assert!(rx.is_empty());

        sniff_ws_frames(
            &[0x81],
            false,
            &mut seq,
            "example.com",
            test_addr(),
            test_addr(),
            &tx,
        );
        assert!(rx.is_empty());
    }

    #[test]
    fn test_sniff_frame_misalignment() {
        // A WebSocket text frame "Hello" preceded by a garbage byte
        let mut data = vec![0x00u8]; // garbage byte
        data.extend_from_slice(b"\x81\x05Hello");
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut seq: u64 = 0;

        // sniff_ws_frames checks offsets 0..=3, so it should find the frame at offset 1
        sniff_ws_frames(
            &data,
            false,
            &mut seq,
            "example.com",
            test_addr(),
            test_addr(),
            &tx,
        );
        assert_eq!(rx.len(), 1);
        let record = rx.try_recv().unwrap();
        assert_eq!(record.ws_frame.as_ref().unwrap().payload_bytes, b"Hello");
    }

    #[test]
    fn test_ws_connection_tracker_aggregates_frames() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let mut tracker =
            WsConnectionTracker::new("ws.example.com".to_string(), test_addr(), test_addr());

        // Client text frame (masked, payload "Hello").
        tracker.observe(b"\x81\x85\x37\xFA\x21\x3D\x7F\x9F\x4D\x51\x58", true);
        // Server unmasked text frame "Hi".
        let closed = tracker.observe(b"\x81\x02Hi", false);
        assert!(!closed);
        assert_eq!(tracker.frame_count(), 2);

        // Nothing emitted until finish.
        assert!(rx.try_recv().is_err());

        tracker.finish(&tx);
        let record = rx.try_recv().unwrap();
        assert_eq!(record.ws_frames.len(), 2);
        assert_eq!(record.ws_frames[0].sequence, 0);
        assert_eq!(record.ws_frames[1].sequence, 1);
        assert!(record.ws_frames[0].from_client);
        assert!(!record.ws_frames[1].from_client);
        // Representative frame points at the latest.
        assert_eq!(record.ws_frame.unwrap().sequence, 1);
    }

    #[test]
    fn test_ws_connection_tracker_finishes_on_close() {
        let mut tracker =
            WsConnectionTracker::new("ws.example.com".to_string(), test_addr(), test_addr());
        let closed = tracker.observe(b"\x88\x00", false);
        assert!(closed);
        // Further frames are ignored after close.
        tracker.observe(b"\x81\x02Hi", false);
        assert_eq!(tracker.frame_count(), 1);
    }

    #[test]
    fn test_traffic_record_from_ws_frame() {
        let frame = WsFrame::parse(b"\x81\x05Hello", false, 3).unwrap();
        let record =
            TrafficRecord::from_ws_frame(frame, test_addr(), test_addr(), "ws.example.com");

        assert_eq!(record.request.method, "WS-FRAME");
        assert_eq!(record.request.uri, "ws://ws.example.com/");
        assert_eq!(record.request.scheme, Some("ws".to_string()));
        assert_eq!(record.request.content_length, Some(5));
        assert_eq!(record.metadata.http_version, "WebSocket");
        assert!(record.metadata.tags.contains(&"received".to_string()));
        assert!(record.ws_frame.is_some());
        let ws = record.ws_frame.unwrap();
        assert_eq!(ws.opcode, 1);
        assert_eq!(ws.sequence, 3);
    }
}
