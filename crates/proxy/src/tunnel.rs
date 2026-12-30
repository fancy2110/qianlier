use crate::ca::{CertCache, GeneratedCert};
use crate::handler::HttpMessageHandler;
use crate::mitm_policy::normalize_host;
use crate::notice::{TlsFailureReason, classify_tls_failure};
use crate::record::TrafficRecord;
use crate::source_app::SourceApp;
#[cfg(test)]
use crate::websocket::WsFrame;
use bytes::Bytes;
use http::{Request, Response, StatusCode};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use rustls::ServerConfig;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, pem::PemObject};
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite};
use tokio::net::TcpStream;
#[cfg(test)]
use tokio::sync::mpsc;
use tokio_rustls::TlsAcceptor;
use tracing::{debug, error, info, warn};

/// Bounded header value length for diagnostic strings (error text, ALPN list).
const DIAGNOSTIC_HEADER_LIMIT: usize = 128;
/// Maximum number of ALPN protocol names recorded from one ClientHello.
const MAX_ALPN_OFFERED: usize = 8;
/// Maximum characters kept per ALPN protocol name.
const MAX_ALPN_NAME: usize = 24;

/// Result of the bounded ClientHello pre-read used to decide whether a CONNECT
/// tunnel may be decrypted. Only the match result and offered ALPN labels are
/// kept; the raw hello and SNI are never persisted in diagnostics.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
enum SniCheck {
    #[default]
    Invalid,
    Matched,
    Missing,
    Mismatch,
    Timeout,
    TooLarge,
}

impl SniCheck {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Matched => "matched",
            Self::Missing => "missing",
            Self::Mismatch => "mismatch",
            Self::Invalid => "invalid",
            Self::Timeout => "timeout",
            Self::TooLarge => "too-large",
        }
    }
}

#[derive(Debug, Clone, Default)]
struct ClientHelloOutcome {
    sni: SniCheck,
    /// `None` when the hello was not parsed; `Some(vec![])` when parsed but
    /// the client offered no ALPN protocols.
    alpn_offered: Option<Vec<String>>,
}

impl ClientHelloOutcome {
    fn unauthorized(sni: SniCheck) -> Self {
        Self {
            sni,
            alpn_offered: None,
        }
    }
}

/// Bounded, non-sensitive handshake diagnostics attached to CONNECT records.
#[derive(Debug, Clone, Default)]
struct TunnelDiagnostics {
    stage: Option<&'static str>,
    sni: Option<SniCheck>,
    alpn_offered: Option<Vec<String>>,
    alpn_selected: Option<String>,
    tls_version: Option<String>,
    cipher_suite: Option<String>,
}

pub(crate) async fn handle_connect_tunnel(
    req: Request<Incoming>,
    client_addr: SocketAddr,
    server_addr: SocketAddr,
    cert_cache: Arc<CertCache>,
    traffic_sender: crate::record::TrafficRecordSender,
    handler: Arc<HttpMessageHandler>,
    source_app: Option<SourceApp>,
) -> Result<Response<http_body_util::Full<Bytes>>, hyper::Error> {
    use http_body_util::Full;

    let Some(authority) = req.uri().authority() else {
        return Ok(Response::builder()
            .status(StatusCode::BAD_REQUEST)
            .body(Full::new(Bytes::from("Bad Request: missing host")))
            .unwrap());
    };

    let Some(hostname) = normalize_host(authority.as_str()) else {
        return handle_connect_passthrough(
            req,
            client_addr,
            server_addr,
            traffic_sender,
            source_app,
        )
        .await;
    };
    let upstream_port = authority.port_u16().unwrap_or(443);
    let destination = authority.host().to_owned();

    tokio::spawn(async move {
        match hyper::upgrade::on(req).await {
            Ok(upgraded) => {
                let mut io = TokioIo::new(upgraded);
                let mut prefix = Vec::new();
                let hello = match tokio::time::timeout(
                    std::time::Duration::from_secs(5),
                    matching_client_hello(&mut io, &mut prefix, &hostname),
                )
                .await
                {
                    Ok(outcome) => outcome,
                    Err(_) => ClientHelloOutcome::unauthorized(SniCheck::Timeout),
                };
                // Include read-ahead beyond ClientHello in either direction, exactly once.
                let (reader, writer) = tokio::io::split(io);
                let io = tokio::io::join(std::io::Cursor::new(prefix).chain(reader), writer);
                let setup = if hello.sni == SniCheck::Matched {
                    Some(
                        cert_cache
                            .get_or_sign(&hostname)
                            .map_err(|e| e.to_string())
                            .and_then(|cert| build_tls_config(&cert).map_err(|e| e.to_string())),
                    )
                } else {
                    None
                };
                let acceptor = match setup {
                    Some(Ok(config)) => Some(TlsAcceptor::from(Arc::new(config))),
                    Some(Err(error)) => {
                        warn!(%error, "TLS setup failed, relaying unchanged");
                        None
                    }
                    None => None,
                };
                let Some(acceptor) = acceptor else {
                    let stage = if hello.sni == SniCheck::Matched {
                        "tls-setup"
                    } else {
                        "sni-check"
                    };
                    let diagnostics = TunnelDiagnostics {
                        stage: Some(stage),
                        sni: Some(hello.sni.clone()),
                        alpn_offered: hello.alpn_offered.clone(),
                        ..Default::default()
                    };
                    return passthrough_relay(
                        io,
                        destination,
                        upstream_port,
                        client_addr,
                        server_addr,
                        traffic_sender,
                        source_app,
                        Some(diagnostics),
                    )
                    .await;
                };
                mitm_relay(
                    io,
                    acceptor,
                    hello,
                    hostname,
                    upstream_port,
                    client_addr,
                    server_addr,
                    traffic_sender,
                    handler,
                    source_app,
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

/// Parse without accepting TLS or sending alerts. A timeout, malformed or
/// fragmented-over-budget hello, missing SNI or different name stays opaque.
async fn matching_client_hello<I: AsyncRead + Unpin>(
    io: &mut I,
    prefix: &mut Vec<u8>,
    host: &str,
) -> ClientHelloOutcome {
    let mut parser = rustls::server::Acceptor::default();
    let mut chunk = [0; 4096];
    while prefix.len() < 64 * 1024 {
        let remaining = (64 * 1024 - prefix.len()).min(chunk.len());
        let Ok(n) = io.read(&mut chunk[..remaining]).await else {
            return ClientHelloOutcome::unauthorized(SniCheck::Invalid);
        };
        if n == 0 {
            return ClientHelloOutcome::unauthorized(SniCheck::Invalid);
        }
        prefix.extend_from_slice(&chunk[..n]);
        let mut remaining = &chunk[..n];
        while !remaining.is_empty() {
            if !matches!(parser.read_tls(&mut remaining), Ok(1..)) {
                return ClientHelloOutcome::unauthorized(SniCheck::Invalid);
            }
            match parser.accept() {
                Ok(Some(hello)) => {
                    let client_hello = hello.client_hello();
                    let sni = match client_hello.server_name() {
                        None => SniCheck::Missing,
                        Some(raw) => match normalize_host(raw) {
                            None => SniCheck::Invalid,
                            Some(name) if name == host => SniCheck::Matched,
                            Some(_) => SniCheck::Mismatch,
                        },
                    };
                    let alpn_offered = Some(
                        client_hello
                            .alpn()
                            .map(|protocols| {
                                protocols
                                    .take(MAX_ALPN_OFFERED)
                                    .map(sanitize_alpn_name)
                                    .collect()
                            })
                            .unwrap_or_default(),
                    );
                    return ClientHelloOutcome { sni, alpn_offered };
                }
                Ok(None) => {}
                Err(_) => return ClientHelloOutcome::unauthorized(SniCheck::Invalid),
            }
        }
    }
    ClientHelloOutcome::unauthorized(SniCheck::TooLarge)
}

/// Keep only printable ASCII protocol labels with a bounded length so a
/// hostile ClientHello cannot bloat a diagnostic header.
fn sanitize_alpn_name(bytes: &[u8]) -> String {
    let name: String = bytes
        .iter()
        .filter(|b| b.is_ascii_graphic())
        .take(MAX_ALPN_NAME)
        .map(|b| *b as char)
        .collect();
    if name.is_empty() {
        "invalid".to_string()
    } else {
        name
    }
}

fn sanitize_alpn_list(protocols: &[String]) -> String {
    if protocols.is_empty() {
        return "none".to_string();
    }
    truncate_diagnostic(&protocols.join(","), DIAGNOSTIC_HEADER_LIMIT)
}

fn truncate_diagnostic(value: &str, max_chars: usize) -> String {
    let sanitized: String = value
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() || c == ' ' {
                c
            } else {
                ' '
            }
        })
        .take(max_chars)
        .collect();
    sanitized.trim().to_string()
}

pub async fn handle_connect_passthrough(
    req: Request<Incoming>,
    client_addr: SocketAddr,
    server_addr: SocketAddr,
    traffic_sender: crate::record::TrafficRecordSender,
    source_app: Option<SourceApp>,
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
                    source_app,
                    None,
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
    let cert_chain = CertificateDer::pem_slice_iter(cert.cert_pem.as_bytes())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| rustls::Error::General("bad cert".to_string()))?;
    let key = PrivateKeyDer::from_pem_slice(cert.key_pem.as_bytes())
        .map_err(|_| rustls::Error::General("bad key".to_string()))?;

    let provider = rustls::crypto::CryptoProvider::get_default()
        .ok_or(rustls::Error::General("no crypto provider".to_string()))?;

    let mut config = ServerConfig::builder_with_provider(provider.clone())
        .with_protocol_versions(&[&rustls::version::TLS12, &rustls::version::TLS13])
        .map_err(|_| rustls::Error::General("bad protocol versions".to_string()))?
        .with_no_client_auth()
        .with_single_cert(cert_chain, key)?;

    // Advertise both HTTP/2 and HTTP/1.1. Browsers quietly fall back when h2
    // is absent, but strict h2 clients (gRPC, Go's http2 transport, some native
    // apps) abort the TLS handshake when no matching ALPN protocol is offered,
    // which made every such HTTPS session fail MITM interception.
    config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    Ok(config)
}

async fn passthrough_relay<I>(
    mut client_io: I,
    hostname: String,
    upstream_port: u16,
    client_addr: SocketAddr,
    server_addr: SocketAddr,
    traffic_sender: crate::record::TrafficRecordSender,
    source_app: Option<SourceApp>,
    diagnostics: Option<TunnelDiagnostics>,
) where
    I: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let upstream_addr = format!("{}:{}", hostname, upstream_port);
    let connect_id = connect_record_id(&hostname, client_addr);
    let start = crate::record::current_timestamp_millis();
    let began = std::time::Instant::now();
    let mut upstream_tcp = match tokio::time::timeout(
        std::time::Duration::from_secs(30),
        TcpStream::connect(&upstream_addr),
    )
    .await
    .unwrap_or_else(|_| Err(std::io::ErrorKind::TimedOut.into()))
    {
        Ok(stream) => stream,
        Err(err) => {
            error!(
                "Failed to connect passthrough upstream {}: {}",
                upstream_addr, err
            );
            send_connect_record(
                &connect_id,
                &hostname,
                upstream_port,
                client_addr,
                server_addr,
                ConnectStatus::DialFailed(start, err.kind()),
                Some((crate::timing::micros(began), None)),
                &traffic_sender,
                source_app,
                diagnostics.as_ref(),
            );
            return;
        }
    };

    send_connect_record(
        &connect_id,
        &hostname,
        upstream_port,
        client_addr,
        server_addr,
        ConnectStatus::TunnelPassthrough,
        Some((
            crate::timing::micros(began),
            upstream_tcp.peer_addr().ok().map(|a| a.ip()),
        )),
        &traffic_sender,
        source_app,
        diagnostics.as_ref(),
    );

    if let Err(err) = tokio::io::copy_bidirectional(&mut client_io, &mut upstream_tcp).await {
        debug!("CONNECT passthrough relay closed for {}: {}", hostname, err);
    }
}

/// MITM relay: decrypt client TLS and serve HTTP over the decrypted stream.
/// Requests then use the normal handler, including response body capture.
async fn mitm_relay<I>(
    client_io: I,
    acceptor: TlsAcceptor,
    hello: ClientHelloOutcome,
    hostname: String,
    upstream_port: u16,
    client_addr: SocketAddr,
    server_addr: SocketAddr,
    traffic_sender: crate::record::TrafficRecordSender,
    handler: Arc<HttpMessageHandler>,
    source_app: Option<SourceApp>,
) where
    I: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    // Emit the CONNECT tunnel record *before* the TLS handshake so the host
    // shows up even when the client aborts negotiation (e.g. it does not
    // trust the proxy CA). A stable id lets the failure/ success update below
    // replace this row on the frontend rather than creating a duplicate.
    let connect_id = connect_record_id(&hostname, client_addr);
    let base_diagnostics = TunnelDiagnostics {
        sni: Some(hello.sni.clone()),
        alpn_offered: hello.alpn_offered.clone(),
        ..Default::default()
    };
    send_connect_record(
        &connect_id,
        &hostname,
        upstream_port,
        client_addr,
        server_addr,
        ConnectStatus::Accepted,
        None,
        &traffic_sender,
        source_app.clone(),
        Some(&base_diagnostics),
    );

    // ── Step 1: Accept TLS from client with our signed cert ──
    let began = std::time::Instant::now();
    let handshake = tokio::time::timeout(
        std::time::Duration::from_secs(10),
        acceptor.accept(client_io),
    )
    .await
    .unwrap_or_else(|_| Err(std::io::ErrorKind::TimedOut.into()));
    let client_tls = match handshake {
        Ok(s) => s,
        Err(e) => {
            warn!(
                "Client TLS handshake failed for {} from {}: {}",
                hostname, client_addr, e
            );
            let reason = classify_tls_failure(&e);
            send_connect_record(
                &connect_id,
                &hostname,
                upstream_port,
                client_addr,
                server_addr,
                ConnectStatus::TlsFailed {
                    error: truncate_diagnostic(&format!("{e}"), 256),
                    reason,
                },
                Some((crate::timing::micros(began), None)),
                &traffic_sender,
                source_app.clone(),
                Some(&base_diagnostics),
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

    let negotiated_alpn = client_tls
        .get_ref()
        .1
        .alpn_protocol()
        .map(|alpn| sanitize_alpn_name(alpn));
    let tls_version = client_tls
        .get_ref()
        .1
        .protocol_version()
        .map(tls_version_label);
    let cipher_suite = client_tls
        .get_ref()
        .1
        .negotiated_cipher_suite()
        .map(|suite| {
            suite
                .suite()
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| format!("{:?}", suite.suite()))
        });
    let decrypted_diagnostics = TunnelDiagnostics {
        sni: Some(hello.sni.clone()),
        alpn_offered: hello.alpn_offered.clone(),
        alpn_selected: Some(negotiated_alpn.clone().unwrap_or_else(|| "none".into())),
        tls_version: tls_version.clone(),
        cipher_suite: cipher_suite.clone(),
        ..Default::default()
    };
    send_connect_record(
        &connect_id,
        &hostname,
        upstream_port,
        client_addr,
        server_addr,
        ConnectStatus::Decrypted {
            tls_version,
            cipher_suite,
        },
        Some((crate::timing::micros(began), None)),
        &traffic_sender,
        source_app.clone(),
        Some(&decrypted_diagnostics),
    );
    let alpn = client_tls.get_ref().1.alpn_protocol();
    info!(
        "MITM TLS accepted for {} from {} (ALPN: {:?})",
        hostname, client_addr, alpn
    );

    let tunnel_host = hostname.clone();
    let service = service_fn(move |request: Request<Incoming>| {
        let handler = handler.clone();
        let host = tunnel_host.clone();
        let id = connect_id.clone();
        let source_app = source_app.clone();
        async move {
            handler
                .handle_decrypted_request(request, client_addr, server_addr, &host, id, source_app)
                .await
        }
    });

    // RFC 9113 §3.2: HTTP/2 over TLS is used only when ALPN selected `h2`.
    // A client that negotiates HTTP/1.1 (or no ALPN) but sends an h2 preface
    // is not silently upgraded; the HTTP/1.1 server rejects it. HTTP/1.1
    // keeps upgrade support so WebSocket-over-CONNECT continues to work.
    let is_h2 = alpn == Some(b"h2".as_slice());
    let connection_error = if is_h2 {
        hyper::server::conn::http2::Builder::new(crate::executor::LocalExecutor::current())
            .serve_connection(TokioIo::new(client_tls), service)
            .await
            .err()
    } else {
        hyper::server::conn::http1::Builder::new()
            .keep_alive(true)
            .serve_connection(TokioIo::new(client_tls), service)
            .with_upgrades()
            .await
            .err()
    };

    if let Some(err) = connection_error {
        debug!(
            "MITM HTTP connection closed for {}:{}: {}",
            hostname, upstream_port, err
        );
    }
}

fn tls_version_label(version: rustls::ProtocolVersion) -> String {
    match version {
        rustls::ProtocolVersion::TLSv1_3 => "TLS 1.3".to_string(),
        rustls::ProtocolVersion::TLSv1_2 => "TLS 1.2".to_string(),
        other => format!("{other:?}"),
    }
}

/// Lifecycle state carried by a CONNECT tunnel record. Drives both the
/// response status and the tunnel marker shown on the row / detail pane.
#[derive(Debug, Clone)]
enum ConnectStatus {
    /// CONNECT 200 sent, TLS not negotiated yet (about to MITM).
    Accepted,
    Decrypted {
        tls_version: Option<String>,
        cipher_suite: Option<String>,
    },
    /// CONNECT tunnel established as a blind (non-decrypted) relay.
    TunnelPassthrough,
    /// The proxy already replied 200. No origin connection was established.
    DialFailed(u64, std::io::ErrorKind),
    /// CONNECT 200 sent but the client TLS handshake failed; content was not
    /// decrypted. Holds the bounded rustls error and stable reason for detail.
    TlsFailed {
        error: String,
        reason: TlsFailureReason,
    },
}

/// Unique record id for one CONNECT tunnel so the initial row and a
/// later failure/ state update collapse to the same frontend row.
fn connect_record_id(hostname: &str, client_addr: SocketAddr) -> String {
    format!(
        "connect-{}-{}-{}",
        hostname,
        client_addr,
        uuid::Uuid::new_v4()
    )
}

fn send_connect_record(
    record_id: &str,
    hostname: &str,
    port: u16,
    client_addr: SocketAddr,
    server_addr: SocketAddr,
    status: ConnectStatus,
    observation: Option<(u64, Option<std::net::IpAddr>)>,
    traffic_sender: &crate::record::TrafficRecordSender,
    source_app: Option<SourceApp>,
    diagnostics: Option<&TunnelDiagnostics>,
) {
    use crate::record::{RequestRecord, ResponseRecord};
    let mut request_headers = std::collections::HashMap::new();
    let authority = if hostname.parse::<std::net::Ipv6Addr>().is_ok() {
        format!("[{hostname}]:{port}")
    } else {
        format!("{hostname}:{port}")
    };
    request_headers.insert("Host".to_string(), vec![authority.clone()]);

    let request_record = RequestRecord {
        method: "CONNECT".to_string(),
        uri: format!("https://{authority}"),
        scheme: Some("https".to_string()),
        host: Some(hostname.to_string()),
        path: String::new(),
        query: None,
        headers: request_headers,
        body: None,
        content_length: None,
        content_type: None,
    };

    let (status_code, status_text, tunnel_note): (u16, &str, &str) = match &status {
        ConnectStatus::Decrypted { .. } => {
            (200, "Connection Established", "Client TLS established")
        }
        ConnectStatus::Accepted => (
            200,
            "Connection Established",
            "CONNECT established; negotiating TLS",
        ),
        ConnectStatus::DialFailed(..) => (
            200,
            "Connection Established",
            "Upstream TCP connection failed after CONNECT",
        ),
        ConnectStatus::TunnelPassthrough => (
            200,
            "Connection Established",
            "Tunnel relayed without decryption",
        ),
        ConnectStatus::TlsFailed { .. } => (
            525,
            "SSL Handshake Failed",
            "TLS handshake failed; content not decrypted",
        ),
    };

    let mut response_headers = std::collections::HashMap::new();
    response_headers.insert(
        "X-Qianlier-Tunnel".to_string(),
        vec![tunnel_note.to_string()],
    );
    response_headers.insert(
        "X-Qianlier-Connect-Status".to_string(),
        vec!["200".to_owned()],
    );
    if let Some(diagnostics) = diagnostics {
        if let Some(stage) = diagnostics.stage {
            response_headers.insert("X-Qianlier-Failure-Stage".into(), vec![stage.to_string()]);
        }
        if let Some(sni) = &diagnostics.sni {
            response_headers.insert(
                "X-Qianlier-Sni-Match".into(),
                vec![sni.as_str().to_string()],
            );
        }
        if let Some(offered) = &diagnostics.alpn_offered {
            response_headers.insert(
                "X-Qianlier-Alpn-Offered".into(),
                vec![sanitize_alpn_list(offered)],
            );
        }
        if let Some(selected) = &diagnostics.alpn_selected {
            response_headers.insert(
                "X-Qianlier-Alpn".into(),
                vec![truncate_diagnostic(selected, MAX_ALPN_NAME)],
            );
        }
    }
    if let ConnectStatus::DialFailed(_, kind) = &status {
        response_headers.insert(
            "X-Qianlier-Failure-Stage".into(),
            vec!["upstream-connect".into()],
        );
        response_headers.insert("X-Qianlier-Tunnel-Error".into(), vec![format!("{kind:?}")]);
    }
    if let ConnectStatus::TlsFailed { error, reason } = &status {
        response_headers.insert("X-Qianlier-Failure-Stage".into(), vec!["client-tls".into()]);
        response_headers.insert("X-Qianlier-Tls-Error".to_string(), vec![error.clone()]);
        response_headers.insert(
            "X-Qianlier-Tls-Reason".to_string(),
            vec![reason.as_str().to_string()],
        );
    }

    let response_record = ResponseRecord {
        status_code,
        status_text: status_text.to_string(),
        headers: response_headers,
        body: None,
        content_type: None,
        content_length: None,
        body_omitted: false,
    };
    let mut traffic = TrafficRecord::new(request_record, client_addr, server_addr);
    traffic.id = record_id.to_string();
    traffic.metadata.connection_id = Some(record_id.to_string());
    if let ConnectStatus::DialFailed(start, _) = status {
        traffic.timing.start_time = start;
        traffic.add_tag("error".into());
    }
    traffic.set_response(response_record);
    if let Some((total, peer)) = observation {
        use crate::timing::{Failure, NetworkTiming, Span};
        let mut data = NetworkTiming {
            total,
            peer,
            ..Default::default()
        };
        let span = Some(Span {
            start: 0,
            end: total,
        });
        match &status {
            ConnectStatus::TunnelPassthrough | ConnectStatus::DialFailed(..) => {
                data.dial = span;
                data.host = Some(hostname.to_owned());
                if let ConnectStatus::DialFailed(_, kind) = status {
                    data.failure = Some(Failure::Dial);
                    data.error = Some(format!("{kind:?}"));
                }
            }
            _ => {
                data.client_tls = span;
                if matches!(status, ConnectStatus::TlsFailed { .. }) {
                    data.failure = Some(Failure::ClientTls);
                }
            }
        }
        if !matches!(status, ConnectStatus::DialFailed(..)) {
            traffic.timing.start_time = traffic.timing.start_time.saturating_sub(total / 1000);
        }
        data.install(&mut traffic.timing);
    } else {
        traffic.timing.end_time = None;
        traffic.timing.total_duration_ms = None;
    }
    // Mark the tunnel row with TLS intent regardless of outcome; the response
    // status above distinguishes decrypted from failed/passthrough.
    match &status {
        ConnectStatus::Decrypted {
            tls_version,
            cipher_suite,
        } => {
            traffic.set_tls_info(true, tls_version.clone());
            if let Some(cipher_suite) = cipher_suite {
                traffic.set_tls_cipher(cipher_suite.clone());
            }
        }
        _ => traffic.set_tls_info(true, None),
    }
    traffic.metadata.inspection_mode = match status {
        ConnectStatus::Decrypted { .. } => Some(crate::InspectionMode::HttpsMitm),
        ConnectStatus::TunnelPassthrough | ConnectStatus::DialFailed(..) => {
            Some(crate::InspectionMode::TlsPassthrough)
        }
        _ => None,
    };
    if let Some(app) = source_app {
        traffic.set_source_app(app);
    }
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
    capture: crate::ws_upgrade::Frames,
    hostname: String,
    client_addr: SocketAddr,
    server_addr: SocketAddr,
    source_app: Option<SourceApp>,
    finished: bool,
}

impl WsConnectionTracker {
    pub fn new(
        hostname: String,
        client_addr: SocketAddr,
        server_addr: SocketAddr,
        source_app: Option<SourceApp>,
    ) -> Self {
        Self {
            capture: crate::ws_upgrade::Frames::new(crate::MAX_BODY_CAPTURE_SIZE),
            hostname,
            client_addr,
            server_addr,
            source_app,
            finished: false,
        }
    }

    /// Inspect one data chunk for a leading WebSocket frame and collect it.
    /// Returns true when a Close frame ends the connection.
    pub fn observe(&mut self, data: &[u8], from_client: bool) -> bool {
        if !self.finished {
            self.finished = self.capture.observe(data, from_client);
        }
        self.finished
    }

    /// Number of frames collected so far.
    pub fn frame_count(&self) -> usize {
        self.capture.frames.len()
    }

    /// Flush one aggregated record carrying every collected frame. No record
    /// is emitted when the connection carried no recognizable frames.
    pub fn finish(self, traffic_sender: &tokio::sync::mpsc::UnboundedSender<TrafficRecord>) {
        self.finish_with_sender(&crate::record::TrafficRecordSender::legacy(
            traffic_sender.clone(),
        ));
    }

    pub fn finish_with_sender(self, traffic_sender: &crate::record::TrafficRecordSender) {
        if self.capture.frames.is_empty() {
            return;
        }
        let mut record = TrafficRecord::from_ws_frames(
            self.capture.frames,
            self.client_addr,
            self.server_addr,
            &self.hostname,
        );
        if let Some(app) = self.source_app {
            record.set_source_app(app);
        }
        if traffic_sender.send(record).is_err() {
            debug!("WS frame traffic sender closed for {}", self.hostname);
        }
    }
}

/// Side-channel WebSocket frame detection.
///
/// Scans a data chunk for valid WebSocket frames and sends them through
/// the traffic sender for UI display. Does not affect the relay data flow.
#[cfg(test)]
fn sniff_ws_frames(
    data: &[u8],
    from_client: bool,
    sequence: &mut u64,
    hostname: &str,
    client_addr: SocketAddr,
    server_addr: SocketAddr,
    traffic_sender: &crate::record::TrafficRecordSender,
    source_app: &Option<SourceApp>,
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
            let mut record =
                TrafficRecord::from_ws_frame(frame, client_addr, server_addr, hostname);
            if let Some(app) = source_app {
                record.set_source_app(app.clone());
            }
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
        let tx = crate::record::TrafficRecordSender::legacy(tx);
        let mut seq: u64 = 0;

        sniff_ws_frames(
            frame,
            true,
            &mut seq,
            "example.com",
            test_addr(),
            test_addr(),
            &tx,
            &None,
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
        let tx = crate::record::TrafficRecordSender::legacy(tx);
        let mut seq: u64 = 5;

        sniff_ws_frames(
            frame,
            false,
            &mut seq,
            "example.com",
            test_addr(),
            test_addr(),
            &tx,
            &None,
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
    fn test_sniff_control_frames() {
        let (tx, rx) = mpsc::unbounded_channel();
        let tx = crate::record::TrafficRecordSender::legacy(tx);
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
            &None,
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
            &None,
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
            &None,
        );
        assert_eq!(rx.len(), 3);
    }

    #[test]
    fn test_sniff_non_ws_data_is_ignored() {
        // HTTP/1.1 response line: "HTTP/1.1 200 OK\r\n"
        let http_data = b"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n\r\n<html>";
        let (tx, rx) = mpsc::unbounded_channel();
        let tx = crate::record::TrafficRecordSender::legacy(tx);
        let mut seq: u64 = 0;

        sniff_ws_frames(
            http_data,
            false,
            &mut seq,
            "example.com",
            test_addr(),
            test_addr(),
            &tx,
            &None,
        );
        // 'H' (0x48) has opcode nibble 0x08 but FIN bit is not set (0x48 & 0x80 == 0)
        assert!(rx.is_empty());
    }

    #[test]
    fn test_sniff_empty_data() {
        let (tx, rx) = mpsc::unbounded_channel();
        let tx = crate::record::TrafficRecordSender::legacy(tx);
        let mut seq: u64 = 0;

        sniff_ws_frames(
            &[],
            false,
            &mut seq,
            "example.com",
            test_addr(),
            test_addr(),
            &tx,
            &None,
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
            &None,
        );
        assert!(rx.is_empty());
    }

    #[test]
    fn test_sniff_frame_misalignment() {
        // A WebSocket text frame "Hello" preceded by a garbage byte
        let mut data = vec![0x00u8]; // garbage byte
        data.extend_from_slice(b"\x81\x05Hello");
        let (tx, mut rx) = mpsc::unbounded_channel();
        let tx = crate::record::TrafficRecordSender::legacy(tx);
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
            &None,
        );
        assert_eq!(rx.len(), 1);
        let record = rx.try_recv().unwrap();
        assert_eq!(record.ws_frame.as_ref().unwrap().payload_bytes, b"Hello");
    }

    #[test]
    fn test_ws_connection_tracker_aggregates_frames() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let tx = crate::record::TrafficRecordSender::legacy(tx);
        let mut tracker =
            WsConnectionTracker::new("ws.example.com".to_string(), test_addr(), test_addr(), None);

        // Client text frame (masked, payload "Hello").
        tracker.observe(b"\x81\x85\x37\xFA\x21\x3D\x7F\x9F\x4D\x51\x58", true);
        // Server unmasked text frame "Hi".
        let closed = tracker.observe(b"\x81\x02Hi", false);
        assert!(!closed);
        assert_eq!(tracker.frame_count(), 2);

        // Nothing emitted until finish.
        assert!(rx.try_recv().is_err());

        tracker.finish_with_sender(&tx);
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
            WsConnectionTracker::new("ws.example.com".to_string(), test_addr(), test_addr(), None);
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
