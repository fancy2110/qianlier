use crate::config::{ProxyConfig, ProxyProtocol};
use crate::error::ProxyResult;
use crate::executor::{LocalExecutor, TokioTimer};
use crate::forwarder::create_forwarder;
use crate::h3_server::H3Server;
use crate::handler::{HttpMessageHandler, HttpMessageHandlerBuilder};
use crate::record::TrafficRecord;
use crate::storage::TrafficStorage;
use http::Request;
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::{TokioExecutor, TokioIo};
use hyper_util::server::conn::auto::Builder as ConnectionBuilder;
use rustls::ServerConfig;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::net::{TcpListener, TcpSocket};
use tokio::sync::mpsc;

use tokio_util::sync::CancellationToken;
use tracing::{debug, error, info, trace, warn};

pub struct ProxyServer {
    config: Arc<ProxyConfig>,
    storage: Option<Arc<TrafficStorage>>,
    request_count: Arc<AtomicUsize>,
    runtime_handle: tokio::runtime::Handle,
    tls_config: Option<Arc<ServerConfig>>,
}

impl ProxyServer {
    pub fn new(config: ProxyConfig) -> Self {
        Self {
            config: Arc::new(config),
            storage: None,
            request_count: Arc::new(AtomicUsize::new(0)),
            runtime_handle: tokio::runtime::Handle::current(),
            tls_config: None,
        }
    }

    pub fn with_tls_config(mut self, tls_config: Arc<ServerConfig>) -> Self {
        self.tls_config = Some(tls_config);
        self
    }

    fn generate_default_tls_config(&self) -> Option<Arc<ServerConfig>> {
        // Generate a self-signed certificate for testing
        // In production, this should be replaced with proper certificate management
        use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
        use rustls_pemfile::{certs, pkcs8_private_keys};
        use std::io::Cursor;

        // Generate a simple self-signed certificate
        let cert = include_bytes!("./certs/test_cert.pem");
        let key = include_bytes!("./certs/test_key.pem");

        let mut cert_reader = Cursor::new(cert);
        let mut key_reader = Cursor::new(key);

        let cert_chain: Vec<CertificateDer<'static>> = certs(&mut cert_reader)
            .unwrap()
            .into_iter()
            .map(|cert| CertificateDer::from(cert))
            .collect();

        let mut keys = pkcs8_private_keys(&mut key_reader).unwrap();

        if cert_chain.is_empty() || keys.is_empty() {
            return None;
        }

        let private_key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(keys.remove(0)));

        let config = ServerConfig::builder()
            .with_no_client_auth()
            .with_single_cert(cert_chain, private_key)
            .unwrap();

        Some(Arc::new(config))
    }

    pub fn with_storage(mut self, storage: Arc<TrafficStorage>) -> Self {
        self.storage = Some(storage);
        self
    }

    pub fn with_runtime_handle(mut self, handle: tokio::runtime::Handle) -> Self {
        self.runtime_handle = handle;
        self
    }

    pub async fn start(
        &self,
        cancel_token: CancellationToken,
    ) -> ProxyResult<mpsc::UnboundedReceiver<TrafficRecord>> {
        info!("Starting proxy server...");

        let forwarder = Arc::new(create_forwarder(&self.config).await?);

        let (traffic_sender, traffic_receiver) = mpsc::unbounded_channel();

        let handler = Arc::new(
            HttpMessageHandlerBuilder::new()
                .config(self.config.clone())
                .forwarder(forwarder)
                .traffic_sender(traffic_sender)
                .build()?,
        );

        let connection_builder = Arc::new(self.build_connection_builder());

        let mut join_handles = Vec::new();

        for socket_addr in &self.config.listen_sockets {
            let is_tls = self
                .config
                .https_port
                .map(|p| p == socket_addr.port())
                .unwrap_or(false);

            let handle = self.spawn_listener(
                *socket_addr,
                is_tls,
                connection_builder.clone(),
                handler.clone(),
                cancel_token.clone(),
            );
            join_handles.push(handle);
        }

        if let Some(http_port) = self.config.http_port {
            let already_listening = self
                .config
                .listen_sockets
                .iter()
                .any(|s| s.port() == http_port);

            if !already_listening {
                let addr = SocketAddr::from(([0, 0, 0, 0], http_port));
                let handle = self.spawn_listener(
                    addr,
                    false,
                    connection_builder.clone(),
                    handler.clone(),
                    cancel_token.clone(),
                );
                join_handles.push(handle);
            }
        }

        if let Some(https_port) = self.config.https_port {
            let already_listening = self
                .config
                .listen_sockets
                .iter()
                .any(|s| s.port() == https_port);

            if !already_listening {
                let addr = SocketAddr::from(([0, 0, 0, 0], https_port));
                let handle = self.spawn_listener(
                    addr,
                    true,
                    connection_builder.clone(),
                    handler.clone(),
                    cancel_token.clone(),
                );
                join_handles.push(handle);
            }
        }

        if let Some(h3_port) = self.config.h3_port {
            let h3_addr = SocketAddr::from(([0, 0, 0, 0], h3_port));
            let h3_server = H3Server::new(self.config.clone(), handler.clone(), h3_addr);
            let h3_cancel = cancel_token.clone();
            self.runtime_handle.spawn(async move {
                if let Err(e) = h3_server.start(h3_cancel).await {
                    warn!("H3 server error: {}", e);
                }
            });
        }

        if join_handles.is_empty() {
            let default_addr = SocketAddr::from(([0, 0, 0, 0], 8080));
            info!(
                "No listen addresses configured, using default: {}",
                default_addr
            );
            let handle = self.spawn_listener(
                default_addr,
                false,
                connection_builder,
                handler,
                cancel_token.clone(),
            );
            join_handles.push(handle);
        }

        let storage = self.storage.clone();
        self.runtime_handle.spawn(async move {
            let results = futures::future::join_all(join_handles).await;

            for result in results {
                if let Ok(Err(e)) = result {
                    error!("Listener error: {}", e);
                }
            }

            if let Some(storage) = storage {
                if let Err(e) = storage.cleanup_old_records().await {
                    warn!("Failed to cleanup old records: {}", e);
                }
            }

            info!("Proxy server stopped");
        });

        Ok(traffic_receiver)
    }

    fn build_connection_builder(&self) -> ConnectionBuilder<LocalExecutor> {
        let executor = LocalExecutor::new(self.runtime_handle.clone());
        let mut builder = ConnectionBuilder::new(executor);

        let enable_http1 = matches!(
            self.config.proxy_protocol,
            ProxyProtocol::Http1 | ProxyProtocol::Auto
        );
        let enable_http2 = matches!(
            self.config.proxy_protocol,
            ProxyProtocol::Http2 | ProxyProtocol::Auto
        );

        if enable_http1 {
            builder
                .http1()
                .keep_alive(self.config.keepalive)
                .header_read_timeout(self.config.proxy_idle_timeout)
                .timer(TokioTimer)
                .pipeline_flush(true);
        }

        if enable_http2 {
            builder
                .http2()
                .max_concurrent_streams(self.config.max_concurrent_streams);

            if self.config.keepalive {
                builder
                    .http2()
                    .keep_alive_interval(Some(self.config.proxy_idle_timeout))
                    .keep_alive_timeout(self.config.proxy_idle_timeout + Duration::from_secs(1))
                    .timer(TokioTimer);
            }
        }

        builder
    }

    fn spawn_listener(
        &self,
        addr: SocketAddr,
        tls_enabled: bool,
        connection_builder: Arc<ConnectionBuilder<LocalExecutor>>,
        handler: Arc<HttpMessageHandler>,
        cancel_token: CancellationToken,
    ) -> tokio::task::JoinHandle<ProxyResult<()>> {
        let config = self.config.clone();
        let request_count = self.request_count.clone();
        let runtime_handle = self.runtime_handle.clone();
        let tls_config = self
            .tls_config
            .clone()
            .or_else(|| self.generate_default_tls_config());

        self.runtime_handle.spawn(async move {
            let listener = Self::bind_tcp_listener(&addr).await?;

            info!(
                "Listening on {} (TLS: {})",
                addr,
                if tls_enabled { "enabled" } else { "disabled" }
            );

            loop {
                tokio::select! {
                    accept_result = listener.accept() => {
                        match accept_result {
                            Ok((stream, peer_addr)) => {
                                let current_count = request_count.fetch_add(1, Ordering::SeqCst);
                                if current_count >= config.max_clients {
                                    request_count.fetch_sub(1, Ordering::SeqCst);
                                    warn!("Max clients exceeded, rejecting connection from {}", peer_addr);
                                    continue;
                                }

                                trace!("Accepted connection from {} (current: {})", peer_addr, current_count + 1);

                                let handler = handler.clone();
                                let _connection_builder = connection_builder.clone();
                                let _config = config.clone();
                                let request_count = request_count.clone();
                                let server_addr = addr;
                                let tls_config = tls_config.clone();
                                let tls_enabled = tls_enabled;

                                runtime_handle.spawn(async move {
                                    if tls_enabled {
                                        if let Some(tls_config) = tls_config {
                                            let acceptor = tokio_rustls::TlsAcceptor::from(tls_config);
                                            match acceptor.accept(stream).await {
                                                Ok(tls_stream) => {
                                                    let io = TokioIo::new(tls_stream);
                                                    let service = service_fn(move |req: Request<Incoming>| {
                                                        let handler = handler.clone();
                                                        let client_addr = peer_addr;
                                                        let server_addr = server_addr;
                                                        let tls_enabled = true;
                                                        async move {
                                                            handler.handle_request(req, client_addr, server_addr, tls_enabled).await
                                                        }
                                                    });
                                                    let executor = TokioExecutor::new();
                                                    let builder = ConnectionBuilder::new(executor);
                                                    let conn = builder.serve_connection(io, service);
                                                    if let Err(e) = conn.await {
                                                        debug!("Connection error: {}", e);
                                                    }
                                                }
                                                Err(e) => {
                                                    debug!("TLS handshake failed: {}", e);
                                                    request_count.fetch_sub(1, Ordering::SeqCst);
                                                    return;
                                                }
                                            }
                                        } else {
                                            debug!("No TLS config available for TLS-enabled listener");
                                            request_count.fetch_sub(1, Ordering::SeqCst);
                                            return;
                                        }
                                    } else {
                                        let io = TokioIo::new(stream);
                                        let service = service_fn(move |req: Request<Incoming>| {
                                            let handler = handler.clone();
                                            let client_addr = peer_addr;
                                            let server_addr = server_addr;
                                            let tls_enabled = false;
                                            async move {
                                                handler.handle_request(req, client_addr, server_addr, tls_enabled).await
                                            }
                                        });
                                        let executor = TokioExecutor::new();
                                        let builder = ConnectionBuilder::new(executor);
                                        let conn = builder.serve_connection(io, service);
                                        if let Err(e) = conn.await {
                                            debug!("Connection error: {}", e);
                                        }
                                    }

                                    request_count.fetch_sub(1, Ordering::SeqCst);
                                    trace!("Connection closed from {}", peer_addr);
                                });
                            }
                            Err(e) => {
                                error!("Failed to accept connection: {}", e);
                            }
                        }
                    }
                    _ = cancel_token.cancelled() => {
                        info!("Listener on {} shutting down", addr);
                        break;
                    }
                }
            }

            Ok(())
        })
    }

    async fn bind_tcp_listener(addr: &SocketAddr) -> ProxyResult<TcpListener> {
        let socket = if addr.is_ipv6() {
            TcpSocket::new_v6()?
        } else {
            TcpSocket::new_v4()?
        };

        socket.set_reuseaddr(true)?;

        #[cfg(unix)]
        socket.set_reuseport(true)?;

        socket.bind(*addr)?;

        let listener = socket.listen(1024)?;
        Ok(listener)
    }

    pub fn current_connections(&self) -> usize {
        self.request_count.load(Ordering::SeqCst)
    }
}

pub struct ProxyServerBuilder {
    config: ProxyConfig,
    storage: Option<Arc<TrafficStorage>>,
    runtime_handle: Option<tokio::runtime::Handle>,
    tls_config: Option<Arc<ServerConfig>>,
}

impl ProxyServerBuilder {
    pub fn new() -> Self {
        Self {
            config: ProxyConfig::default(),
            storage: None,
            runtime_handle: None,
            tls_config: None,
        }
    }

    pub fn config(mut self, config: ProxyConfig) -> Self {
        self.config = config;
        self
    }

    pub fn storage(mut self, storage: Arc<TrafficStorage>) -> Self {
        self.storage = Some(storage);
        self
    }

    pub fn runtime_handle(mut self, handle: tokio::runtime::Handle) -> Self {
        self.runtime_handle = Some(handle);
        self
    }

    pub fn tls_config(mut self, tls_config: Arc<ServerConfig>) -> Self {
        self.tls_config = Some(tls_config);
        self
    }

    pub fn build(self) -> ProxyServer {
        let mut server = ProxyServer::new(self.config);

        if let Some(storage) = self.storage {
            server = server.with_storage(storage);
        }

        if let Some(handle) = self.runtime_handle {
            server = server.with_runtime_handle(handle);
        }

        if let Some(tls_config) = self.tls_config {
            server = server.with_tls_config(tls_config);
        }

        server
    }
}

impl Default for ProxyServerBuilder {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_proxy_server_builder() {
        let server = ProxyServerBuilder::new()
            .config(ProxyConfig::default())
            .build();

        assert_eq!(server.current_connections(), 0);
    }

    #[tokio::test]
    async fn test_tcp_listener_bind() {
        let addr: SocketAddr = "127.0.0.1:0".parse().expect("valid address");
        let listener = ProxyServer::bind_tcp_listener(&addr).await;
        assert!(listener.is_ok());
    }
}
