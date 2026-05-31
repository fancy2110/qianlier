use crate::ca::{CertCache, GeneratedCert};
use crate::handler::HttpMessageHandler;
use crate::record::TrafficRecord;
use bytes::Bytes;
use http::{Request, Response, StatusCode};
use hyper::body::Incoming;
use hyper_util::rt::TokioIo;
use rustls::ServerConfig;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio_rustls::TlsAcceptor;
use tracing::{debug, error, info};

pub async fn handle_connect_tunnel(
    req: Request<Incoming>,
    client_addr: SocketAddr,
    server_addr: SocketAddr,
    cert_cache: Arc<CertCache>,
    handler: Arc<HttpMessageHandler>,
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
                tunnel_connection(io, acceptor, hostname, client_addr, server_addr, handler, traffic_sender).await;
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

    // Advertise HTTP/2 support via ALPN so clients can negotiate h2
    config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];

    Ok(config)
}

async fn tunnel_connection<I>(
    io: I,
    acceptor: TlsAcceptor,
    hostname: String,
    client_addr: SocketAddr,
    _server_addr: SocketAddr,
    _handler: Arc<HttpMessageHandler>,
    _traffic_sender: mpsc::UnboundedSender<TrafficRecord>,
) where
    I: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let _tls_stream = match acceptor.accept(io).await {
        Ok(s) => s,
        Err(e) => {
            error!("TLS handshake failed with client {}: {}", client_addr, e);
            return;
        }
    };

    debug!("TLS tunnel established for {} from {}", hostname, client_addr);

    let stream = TcpStream::connect(format!("{}:443", hostname)).await;
    let _server_stream = match stream {
        Ok(s) => s,
        Err(e) => {
            error!("Failed to connect to upstream {}: {}", hostname, e);
            return;
        }
    };

    info!("CONNECT tunnel for {} established", hostname);
}
