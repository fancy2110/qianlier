use crate::ProxyPolicyConfig;
use crate::config::ProxyConfig;
use crate::error::ProxyResult;
use crate::executor::{LocalExecutor, TokioTimer};
use crate::forwarder::create_forwarder;
use crate::handler::{HttpMessageHandler, HttpMessageHandlerBuilder};
use crate::record::TrafficRecord;
use crate::storage::TrafficStorage;
use http::Request;
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use hyper_util::server::conn::auto::Builder as ConnectionBuilder;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::net::{TcpListener, TcpSocket};
use tokio::sync::mpsc;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;
use tracing::{debug, error, info, trace, warn};

pub struct ProxyServer {
    config: Arc<ProxyConfig>,
    storage: Option<Arc<TrafficStorage>>,
    cert_cache: Option<Arc<crate::ca::CertCache>>,
    request_count: Arc<AtomicUsize>,
    runtime_handle: tokio::runtime::Handle,
    /// Shared oneshot sender for breakpoint resume. Created in start(), stored
    /// here so ProxyRuntime can call respond_breakpoint().
    breakpoint_respond_tx: Arc<std::sync::Mutex<Option<tokio::sync::oneshot::Sender<()>>>>,
    policy: ProxyPolicyConfig,
}

impl ProxyServer {
    pub fn new(config: ProxyConfig) -> Self {
        Self {
            config: Arc::new(config),
            storage: None,
            cert_cache: None,
            request_count: Arc::new(AtomicUsize::new(0)),
            runtime_handle: tokio::runtime::Handle::current(),
            breakpoint_respond_tx: Arc::new(std::sync::Mutex::new(None)),
            policy: ProxyPolicyConfig::default(),
        }
    }

    pub fn with_storage(mut self, storage: Arc<TrafficStorage>) -> Self {
        self.storage = Some(storage);
        self
    }

    pub fn with_cert_cache(mut self, cert_cache: Arc<crate::ca::CertCache>) -> Self {
        self.cert_cache = Some(cert_cache);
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

        let mut handler_builder = HttpMessageHandlerBuilder::new()
            .config(self.config.clone())
            .forwarder(forwarder)
            .traffic_sender(traffic_sender)
            .policy(self.policy.clone());

        if let Some(ref cert_cache) = self.cert_cache {
            handler_builder = handler_builder.cert_cache(cert_cache.clone());
        }

        let mut handler = handler_builder.build()?;
        handler.set_breakpoint_respond_tx(self.breakpoint_respond_tx.clone());
        let handler = Arc::new(handler);

        let connection_builder = Arc::new(self.build_connection_builder());

        let mut join_handles = Vec::new();

        for socket_addr in &self.config.listen_sockets {
            let listener = Self::bind_tcp_listener(socket_addr).await?;
            let handle = self.spawn_listener(
                listener,
                *socket_addr,
                false,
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
                let listener = Self::bind_tcp_listener(&addr).await?;
                let handle = self.spawn_listener(
                    listener,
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
                let listener = Self::bind_tcp_listener(&addr).await?;
                let handle = self.spawn_listener(
                    listener,
                    addr,
                    false,
                    connection_builder.clone(),
                    handler.clone(),
                    cancel_token.clone(),
                );
                join_handles.push(handle);
            }
        }

        if join_handles.is_empty() {
            let default_addr = SocketAddr::from(([0, 0, 0, 0], 8080));
            info!(
                "No listen addresses configured, using default: {}",
                default_addr
            );
            let listener = Self::bind_tcp_listener(&default_addr).await?;
            let handle = self.spawn_listener(
                listener,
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

        builder
            .http1()
            .keep_alive(self.config.keepalive)
            .header_read_timeout(self.config.proxy_idle_timeout)
            .timer(TokioTimer)
            .pipeline_flush(true);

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

        builder
    }

    fn spawn_listener(
        &self,
        listener: TcpListener,
        addr: SocketAddr,
        tls_enabled: bool,
        connection_builder: Arc<ConnectionBuilder<LocalExecutor>>,
        handler: Arc<HttpMessageHandler>,
        cancel_token: CancellationToken,
    ) -> tokio::task::JoinHandle<ProxyResult<()>> {
        let config = self.config.clone();
        let request_count = self.request_count.clone();
        let runtime_handle = self.runtime_handle.clone();

        self.runtime_handle.spawn(async move {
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
                                let connection_builder = connection_builder.clone();
                                let config = config.clone();
                                let request_count = request_count.clone();
                                let server_addr = addr;

                                runtime_handle.spawn(async move {
                                    let io = TokioIo::new(stream);
                                    crate::metrics::inc_connections();

                                    let service = service_fn(move |req: Request<Incoming>| {
                                        let handler = handler.clone();
                                        async move {
                                            handler
                                                .handle_request(req, peer_addr, server_addr, tls_enabled)
                                                .await
                                        }
                                    });

                                    let connection = connection_builder
                                        .serve_connection_with_upgrades(io, service);

                                    let result = if let Some(timeout_duration) = config.connection_handling_timeout {
                                        timeout(timeout_duration, connection).await.ok()
                                    } else {
                                        Some(connection.await)
                                    };

                                    if let Some(Err(e)) = result {
                                        debug!("Connection error from {}: {}", peer_addr, e);
                                    }

                                    request_count.fetch_sub(1, Ordering::SeqCst);
                                    crate::metrics::dec_connections();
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

    /// Resume the currently paused breakpoint.
    pub fn respond_breakpoint(&self) {
        let mut guard = match self.breakpoint_respond_tx.lock() {
            Ok(g) => g,
            Err(e) => {
                warn!("Failed to lock breakpoint respond tx: {}", e);
                return;
            }
        };
        if let Some(sender) = guard.take() {
            debug!("Resuming breakpoint (via ProxyServer)");
            let _ = sender.send(());
        }
    }
}

pub struct ProxyServerBuilder {
    config: ProxyConfig,
    storage: Option<Arc<TrafficStorage>>,
    cert_cache: Option<Arc<crate::ca::CertCache>>,
    runtime_handle: Option<tokio::runtime::Handle>,
    policy: ProxyPolicyConfig,
}

impl ProxyServerBuilder {
    pub fn new() -> Self {
        Self {
            config: ProxyConfig::default(),
            storage: None,
            cert_cache: None,
            runtime_handle: None,
            policy: ProxyPolicyConfig::default(),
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

    pub fn cert_cache(mut self, cert_cache: Arc<crate::ca::CertCache>) -> Self {
        self.cert_cache = Some(cert_cache);
        self
    }

    pub fn runtime_handle(mut self, handle: tokio::runtime::Handle) -> Self {
        self.runtime_handle = Some(handle);
        self
    }

    pub fn policy(mut self, policy: ProxyPolicyConfig) -> Self {
        self.policy = policy;
        self
    }

    pub fn build(self) -> ProxyServer {
        let mut server = ProxyServer::new(self.config);
        server.policy = self.policy;

        if let Some(storage) = self.storage {
            server = server.with_storage(storage);
        }

        if let Some(cert_cache) = self.cert_cache {
            server = server.with_cert_cache(cert_cache);
        }

        if let Some(handle) = self.runtime_handle {
            server = server.with_runtime_handle(handle);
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
