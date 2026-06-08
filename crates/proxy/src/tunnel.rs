use crate::ca::{CertCache, GeneratedCert};
use crate::record::TrafficRecord;
use bytes::Bytes;
use http::{Request, Response, StatusCode};
use hyper::body::Incoming;
use hyper_util::rt::TokioIo;
use rustls::ServerConfig;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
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
) -> Result<Response<http_body_util::Full<Bytes>>, hyper::Error> {
    use http_body_util::Full;

    let host = req.uri().authority().map(|a| a.to_string()).unwrap_or_default();
    if host.is_empty() {
        return Ok(Response::builder()
            .status(StatusCode::BAD_REQUEST)
            .body(Full::new(Bytes::from("Bad Request: missing host")))
            .unwrap());
    }

    let hostname = host.split(':').next().unwrap_or(&host).to_string();
    debug!("CONNECT tunnel requested for: {}", hostname);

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
                mitm_relay(io, acceptor, hostname, client_addr, server_addr, traffic_sender).await;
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

fn build_tls_config(cert: &GeneratedCert) -> Result<ServerConfig, rustls::Error> {
    let cert_chain = vec![rustls_pemfile::certs(&mut cert.cert_pem.as_bytes())
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| rustls::Error::General("bad cert".to_string()))?];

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

    config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    Ok(config)
}

/// MITM relay: decrypt client TLS, connect to upstream via TLS, relay bytes bidirectionally.
/// Records the CONNECT event as a TrafficRecord for UI visibility.
async fn mitm_relay<I>(
    client_io: I,
    acceptor: TlsAcceptor,
    hostname: String,
    client_addr: SocketAddr,
    server_addr: SocketAddr,
    traffic_sender: mpsc::UnboundedSender<TrafficRecord>,
) where
    I: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    // ── Step 1: Accept TLS from client with our signed cert ──
    let client_tls = match acceptor.accept(client_io).await {
        Ok(s) => s,
        Err(e) => {
            // Client rejected our MITM certificate (UnknownCA). This is expected
            // when the client hasn't installed our CA certificate. The connection
            // is already established — the client sent CONNECT, we responded 200,
            // then it aborted during TLS negotiation because it doesn't trust us.
            warn!(
                "Client TLS handshake failed for {} from {}: {}. \
                 Install the proxy CA certificate on the client to fix this.",
                hostname, client_addr, e
            );
            return;
        }
    };

    let alpn = client_tls.get_ref().1.alpn_protocol();
    info!(
        "MITM TLS accepted for {} from {} (ALPN: {:?})",
        hostname, client_addr, alpn
    );

    // ── Step 2: Connect to real upstream ──
    let upstream_addr = format!("{}:443", hostname);
    let upstream_tcp = match TcpStream::connect(&upstream_addr).await {
        Ok(s) => s,
        Err(e) => {
            error!("Failed to connect to upstream {}: {}", hostname, e);
            return;
        }
    };

    // Create upstream TLS connector using platform verifier (OS trust store).
    // The MITM trust boundary is client ↔ proxy; proxy ↔ upstream uses standard TLS.
    let upstream_tls_config = {
        let provider = rustls::crypto::CryptoProvider::get_default()
            .ok_or_else(|| {
                error!("No crypto provider available");
                rustls::Error::General("no crypto provider".to_string())
            })
            .unwrap()
            .clone();
        rustls::ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS12, &rustls::version::TLS13])
            .expect("bad protocol versions")
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(
                rustls_platform_verifier::Verifier::new(),
            ))
            .with_no_client_auth()
    };

    let upstream_connector = tokio_rustls::TlsConnector::from(Arc::new(upstream_tls_config));
    let server_name = match rustls::pki_types::ServerName::try_from(hostname.clone()) {
        Ok(n) => n,
        Err(_) => {
            error!("Invalid hostname for upstream TLS: {}", hostname);
            return;
        }
    };

    let upstream_tls = match upstream_connector.connect(server_name, upstream_tcp).await {
        Ok(s) => s,
        Err(e) => {
            error!("Upstream TLS handshake failed for {}: {}", hostname, e);
            return;
        }
    };

    // ── Step 3: Record CONNECT event ──
    {
        use crate::record::{RequestRecord, ResponseRecord};
        let request_record = RequestRecord {
            method: "CONNECT".to_string(),
            uri: format!("https://{}", hostname),
            scheme: Some("https".to_string()),
            host: Some(hostname.clone()),
            path: "/".to_string(),
            query: None,
            headers: std::collections::HashMap::new(),
            body: None,
            content_length: None,
            content_type: None,
        };
        let response_record = ResponseRecord {
            status_code: 200,
            status_text: "Connection Established".to_string(),
            headers: std::collections::HashMap::new(),
            body: None,
            content_type: None,
            content_length: None,
        };
        let mut traffic = TrafficRecord::new(request_record, client_addr, server_addr);
        traffic.set_response(response_record);
        traffic.set_tls_info(true, None);
        let _ = traffic_sender.send(traffic);
    }

    // ── Step 4: Bidirectional byte relay ──
    let (mut client_read, mut client_write) = tokio::io::split(client_tls);
    let (mut upstream_read, mut upstream_write) = tokio::io::split(upstream_tls);

    let client_to_upstream = tokio::spawn(async move {
        let mut buf = vec![0u8; 8192];
        loop {
            match client_read.read(&mut buf).await {
                Ok(0) => break,
                Ok(n) => {
                    if upstream_write.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });

    let upstream_to_client = tokio::spawn(async move {
        let mut buf = vec![0u8; 8192];
        loop {
            match upstream_read.read(&mut buf).await {
                Ok(0) => break,
                Ok(n) => {
                    if client_write.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
                Err(_) => break,
            }
        }
    });

    let _ = tokio::join!(client_to_upstream, upstream_to_client);

    info!("MITM tunnel closed for {}", hostname);
}
