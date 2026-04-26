use crate::body::{RequestBody, ResponseBody};
use crate::config::ProxyConfig;
use crate::error::{ProxyError, ProxyResult};
use crate::handler::HttpMessageHandler;

use futures::channel::mpsc;
use http::Request;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

#[cfg(feature = "http3")]
use {
    bytes::{Buf, Bytes},
    h3::quic::{BidiStream, OpenStreams},
    h3::server::RequestStream,
    http::Response,
    http_body_util::BodyExt,
    hyper::body::Frame,
    quinn::{Endpoint, EndpointConfig, TransportConfig, crypto::rustls::QuicServerConfig},
    socket2::{Domain, Protocol, Socket, Type},
    std::time::Duration,
    tracing::{debug, error, trace},
};

pub struct H3Server {
    config: Arc<ProxyConfig>,
    handler: Arc<HttpMessageHandler>,
    listen_addr: SocketAddr,
}

impl H3Server {
    pub fn new(
        config: Arc<ProxyConfig>,
        handler: Arc<HttpMessageHandler>,
        listen_addr: SocketAddr,
    ) -> Self {
        Self {
            config,
            handler,
            listen_addr,
        }
    }

    #[cfg(feature = "http3")]
    pub async fn start(&self, cancel_token: CancellationToken) -> ProxyResult<()> {
        info!("Starting HTTP/3 (QUIC) server on {}", self.listen_addr);

        let tls_config = Self::build_quic_tls_config()
            .ok_or_else(|| ProxyError::ConfigError("Failed to build QUIC TLS config".into()))?;

        let mut transport = TransportConfig::default();
        transport
            .max_concurrent_bidi_streams(64u32.into())
            .max_concurrent_uni_streams(64u32.into())
            .max_idle_timeout(Some(
                quinn::IdleTimeout::try_from(Duration::from_secs(30)).unwrap(),
            ));

        let mut server_config = QuinnServerConfig::with_crypto(Arc::new(tls_config));
        server_config.transport = Arc::new(transport);

        let udp_socket = Self::bind_udp_socket(&self.listen_addr)?;

        let runtime = quinn::default_runtime().ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::Other, "No async runtime found")
        })?;

        let endpoint = Endpoint::new(
            EndpointConfig::default(),
            Some(server_config),
            udp_socket,
            runtime,
        )
        .map_err(|e| ProxyError::ConfigError(format!("Failed to create QUIC endpoint: {}", e)))?;

        let handler = self.handler.clone();
        let listen_addr = self.listen_addr;

        tokio::spawn(async move {
            loop {
                tokio::select! {
                    incoming = endpoint.accept() => {
                        match incoming {
                            Some(conn) => {
                                let handler = handler.clone();
                                tokio::spawn(async move {
                                    if let Err(e) = Self::handle_connection(conn, handler, listen_addr).await {
                                        warn!("H3 connection error: {}", e);
                                    }
                                });
                            }
                            None => {
                                debug!("QUIC endpoint closed");
                                break;
                            }
                        }
                    }
                    _ = cancel_token.cancelled() => {
                        info!("H3 server shutting down");
                        break;
                    }
                }
            }

            endpoint.close(0u32.into(), b"shutdown");
            endpoint.wait_idle().await;
            info!("H3 server stopped");
        });

        Ok(())
    }

    #[cfg(not(feature = "http3"))]
    pub async fn start(&self, _cancel_token: CancellationToken) -> ProxyResult<()> {
        warn!("HTTP/3 support is not compiled in (enable 'http3' feature)");
        Ok(())
    }

    #[cfg(feature = "http3")]
    fn build_quic_tls_config() -> Option<QuicServerConfig> {
        let provider = rustls::crypto::CryptoProvider::get_default()?;

        let server_config = rustls::ServerConfig::builder_with_provider(provider.clone())
            .with_protocol_versions(std::slice::from_ref(&rustls::version::TLS13))
            .ok()?
            .with_no_client_auth()
            .with_cert_resolver(Arc::new(rustls::server::ResolvesServerCertUsingSni::new()));

        QuicServerConfig::try_from(Arc::new(server_config)).ok()
    }

    #[cfg(feature = "http3")]
    fn bind_udp_socket(addr: &SocketAddr) -> ProxyResult<std::net::UdpSocket> {
        let socket = if addr.is_ipv6() {
            Socket::new(Domain::IPV6, Type::DGRAM, Some(Protocol::UDP))
        } else {
            Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))
        }
        .map_err(|e| ProxyError::ConfigError(format!("Failed to create UDP socket: {}", e)))?;

        #[cfg(unix)]
        socket
            .set_reuse_port(true)
            .map_err(|e| ProxyError::ConfigError(format!("Failed to set SO_REUSEPORT: {}", e)))?;

        socket
            .set_reuse_address(true)
            .map_err(|e| ProxyError::ConfigError(format!("Failed to set SO_REUSEADDR: {}", e)))?;

        socket
            .bind(&(*addr).into())
            .map_err(|e| ProxyError::ConfigError(format!("Failed to bind UDP socket: {}", e)))?;

        Ok(socket.into())
    }

    #[cfg(feature = "http3")]
    async fn handle_connection(
        incoming: quinn::Incoming,
        handler: Arc<HttpMessageHandler>,
        server_addr: SocketAddr,
    ) -> ProxyResult<()> {
        let Ok(connection) = incoming.await else {
            return Err(ProxyError::ConfigError(
                "Failed to accept QUIC connection".into(),
            ));
        };

        let client_addr = connection.remote_address();
        debug!("H3 connection from {}", client_addr);

        let h3_conn = h3_quinn::Connection::new(connection);
        Self::serve_h3_connection(h3_conn, handler, client_addr, server_addr).await
    }

    #[cfg(feature = "http3")]
    async fn serve_h3_connection(
        quic_conn: h3_quinn::Connection,
        handler: Arc<HttpMessageHandler>,
        client_addr: SocketAddr,
        server_addr: SocketAddr,
    ) -> ProxyResult<()> {
        let mut h3_conn = h3::server::Connection::<_, Bytes>::new(quic_conn)
            .await
            .map_err(|e| ProxyError::ConfigError(format!("H3 connection error: {}", e)))?;

        loop {
            match h3_conn.accept().await {
                Ok(None) => break,
                Err(e) => {
                    warn!("H3 accept error: {}", e);
                    break;
                }
                Ok(Some(req_resolver)) => {
                    let (req, mut stream) = match req_resolver.resolve_request().await {
                        Ok((req, stream)) => (req, stream),
                        Err(e) => {
                            warn!("H3 resolve request error: {}", e);
                            continue;
                        }
                    };

                    let handler = handler.clone();
                    tokio::spawn(async move {
                        if let Err(e) = Self::serve_h3_stream(
                            req,
                            &mut stream,
                            handler,
                            client_addr,
                            server_addr,
                        )
                        .await
                        {
                            warn!("H3 stream error: {}", e);
                        }
                    });
                }
            }
        }

        Ok(())
    }

    #[cfg(feature = "http3")]
    async fn serve_h3_stream<S>(
        req: Request<()>,
        stream: &mut RequestStream<S, Bytes>,
        handler: Arc<HttpMessageHandler>,
        client_addr: SocketAddr,
        server_addr: SocketAddr,
    ) -> ProxyResult<()>
    where
        S: BidiStream<Bytes> + Send + 'static,
        <S as BidiStream<Bytes>>::RecvStream: Send,
    {
        let (req_parts, _) = req.into_parts();

        let (mut send_stream, mut recv_stream) = stream.split();

        let (body_sender, body_receiver) = mpsc::unbounded::<Result<Frame<Bytes>, hyper::Error>>();

        tokio::spawn(async move {
            let mut sender = body_sender;
            while let Ok(Some(mut data)) = recv_stream.recv_data().await {
                let remaining = data.remaining();
                let bytes = data.copy_to_bytes(remaining);
                if sender.unbounded_send(Ok(Frame::data(bytes))).is_err() {
                    break;
                }
            }
        });

        let stream_body = hyper::body::StreamBody::new(body_receiver);
        let new_req: Request<RequestBody> =
            Request::from_parts(req_parts, RequestBody::boxed(stream_body.boxed()));

        let res = handler
            .handle_request(new_req, client_addr, server_addr, true)
            .await?;

        let (new_res_parts, mut new_body) = res.into_parts();
        let new_res = Response::from_parts(new_res_parts, ());

        match send_stream.send_response(new_res).await {
            Ok(_) => loop {
                let frame = match new_body.frame().await {
                    Some(frame) => frame,
                    None => break,
                }
                .map_err(|e| ProxyError::HyperBodyManipulationError(e.to_string()))?;

                if frame.is_data() {
                    let data = frame.into_data().unwrap_or_default();
                    send_stream.send_data(data).await.map_err(|e| {
                        ProxyError::ConfigError(format!("H3 send data error: {}", e))
                    })?;
                } else if frame.is_trailers() {
                    let trailers = frame.into_trailers().unwrap_or_default();
                    send_stream.send_trailers(trailers).await.map_err(|e| {
                        ProxyError::ConfigError(format!("H3 send trailers error: {}", e))
                    })?;
                }
            },
            Err(e) => {
                error!("H3 send_response error: {:?}", e);
            }
        }

        send_stream
            .finish()
            .await
            .map_err(|e| ProxyError::ConfigError(format!("H3 finish error: {}", e)))?;

        Ok(())
    }
}

pub struct H3ServerBuilder {
    config: Option<Arc<ProxyConfig>>,
    handler: Option<Arc<HttpMessageHandler>>,
    listen_addr: Option<SocketAddr>,
}

impl Default for H3ServerBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl H3ServerBuilder {
    pub fn new() -> Self {
        Self {
            config: None,
            handler: None,
            listen_addr: None,
        }
    }

    pub fn config(mut self, config: Arc<ProxyConfig>) -> Self {
        self.config = Some(config);
        self
    }

    pub fn handler(mut self, handler: Arc<HttpMessageHandler>) -> Self {
        self.handler = Some(handler);
        self
    }

    pub fn listen_addr(mut self, addr: SocketAddr) -> Self {
        self.listen_addr = Some(addr);
        self
    }

    pub fn build(self) -> ProxyResult<H3Server> {
        let config = self
            .config
            .ok_or_else(|| ProxyError::ConfigError("config is required for H3 server".into()))?;
        let handler = self
            .handler
            .ok_or_else(|| ProxyError::ConfigError("handler is required for H3 server".into()))?;
        let listen_addr = self
            .listen_addr
            .unwrap_or_else(|| SocketAddr::from(([0, 0, 0, 0], 443)));

        Ok(H3Server::new(config, handler, listen_addr))
    }
}
