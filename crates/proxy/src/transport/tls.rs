use super::connector::{TargetAddr, UpstreamConnector, UpstreamStream};
use crate::error::{ProxyError, ProxyResult};
use async_trait::async_trait;
use std::sync::Arc;
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector as TokioTlsConnector;
use tokio_rustls::rustls;
use tracing::{debug, warn};

/// TLS-encrypted stream wrapper
pub struct TlsStreamWrapper {
    inner: tokio_rustls::client::TlsStream<TcpStream>,
}

#[async_trait]
impl UpstreamStream for TlsStreamWrapper {
    async fn read(&mut self, buf: &mut [u8]) -> ProxyResult<usize> {
        use tokio::io::AsyncReadExt;
        self.inner.read(buf).await.map_err(|e| ProxyError::Io(e))
    }

    async fn write(&mut self, buf: &[u8]) -> ProxyResult<usize> {
        use tokio::io::AsyncWriteExt;
        self.inner.write(buf).await.map_err(|e| ProxyError::Io(e))
    }

    async fn shutdown(&mut self) -> ProxyResult<()> {
        let (tcp, _conn) = self.inner.get_mut();
        use tokio::io::AsyncWriteExt;
        tcp.shutdown().await.map_err(|_| {
            ProxyError::Io(std::io::Error::new(
                std::io::ErrorKind::Other,
                "shutdown failed",
            ))
        })
    }
}

/// TLS upstream connector using platform trust store
#[derive(Clone)]
pub struct TlsConnector {
    inner: TokioTlsConnector,
}

impl TlsConnector {
    pub fn new() -> Self {
        let provider = rustls::crypto::CryptoProvider::get_default()
            .expect("no crypto provider")
            .clone();
        let config = rustls::ClientConfig::builder_with_provider(provider)
            .with_protocol_versions(&[&rustls::version::TLS12, &rustls::version::TLS13])
            .expect("bad protocol versions")
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(rustls_platform_verifier::Verifier::new()))
            .with_no_client_auth();
        Self {
            inner: TokioTlsConnector::from(Arc::new(config)),
        }
    }
}

#[async_trait]
impl UpstreamConnector for TlsConnector {
    async fn connect(&self, target: &TargetAddr) -> ProxyResult<Box<dyn UpstreamStream>> {
        let addr = format!("{}:{}", target.host, target.port);
        debug!(
            target: "qianlier_proxy",
            host = %target.host,
            port = target.port,
            "proxy.upstream.tcp_connect.start"
        );
        let tcp = TcpStream::connect(&addr).await.map_err(|e| {
            warn!(
                target: "qianlier_proxy",
                host = %target.host,
                port = target.port,
                error = %e,
                "proxy.upstream.tcp_connect.failed"
            );
            ProxyError::Io(e)
        })?;

        let server_name =
            rustls::pki_types::ServerName::try_from(target.host.clone()).map_err(|_| {
                warn!(
                    target: "qianlier_proxy",
                    host = %target.host,
                    "proxy.upstream.invalid_server_name"
                );
                ProxyError::InvalidHostInRequestHeader
            })?;

        debug!(
            target: "qianlier_proxy",
            host = %target.host,
            "proxy.upstream.tls_handshake.start"
        );
        let tls_stream = self.inner.connect(server_name, tcp).await.map_err(|e| {
            warn!(
                target: "qianlier_proxy",
                host = %target.host,
                error = %e,
                "proxy.upstream.tls_handshake.failed"
            );
            ProxyError::FailedToTlsHandshake(e.to_string())
        })?;
        debug!(
            target: "qianlier_proxy",
            host = %target.host,
            "proxy.upstream.tls_handshake.complete"
        );

        Ok(Box::new(TlsStreamWrapper { inner: tls_stream }))
    }

    fn name(&self) -> &'static str {
        "tls"
    }
}
