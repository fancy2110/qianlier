use crate::ProxyPolicyConfig;
use crate::breakpoint::{BreakpointCoordinator, BreakpointDecision, BreakpointHit};
use crate::config::ProxyConfig;
use crate::error::ProxyResult;
use crate::executor::{LocalExecutor, TokioTimer};
use crate::forwarder::create_forwarder;
use crate::handler::{HttpMessageHandler, HttpMessageHandlerBuilder};
use crate::record::{StampedTrafficRecord, TrafficRecordSender};
use crate::source_app::{ClientAppResolver, NoopClientAppResolver, SharedClientAppResolver};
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
use tracing::{debug, error, info, warn};

/// Per-fixture listener policy for UI tests. Clones share only this fixture's
/// counter, so overlapping UI fixtures cannot affect each other's guard.
#[derive(Clone)]
pub struct ListenerBindGuard {
    blocked: bool,
    loopback_only: bool,
    hits: Arc<AtomicUsize>,
}

impl ListenerBindGuard {
    #[cfg(feature = "test-support")]
    pub fn blocking() -> Self {
        Self {
            blocked: true,
            loopback_only: false,
            hits: Arc::new(AtomicUsize::new(0)),
        }
    }

    /// Permit only explicitly configured loopback listeners in an isolated
    /// integration fixture. The default UI fixture remains fully blocked.
    #[cfg(feature = "test-support")]
    pub fn loopback_only() -> Self {
        Self {
            blocked: false,
            loopback_only: true,
            hits: Arc::new(AtomicUsize::new(0)),
        }
    }

    #[cfg(feature = "test-support")]
    pub fn blocked_attempts(&self) -> usize {
        self.hits.load(Ordering::SeqCst)
    }
}

pub struct ProxyServer {
    config: Arc<ProxyConfig>,
    storage: Option<Arc<TrafficStorage>>,
    cert_cache: Option<Arc<crate::ca::CertCache>>,
    mitm_policy: Option<crate::mitm_policy::SharedMitmPolicy>,
    request_count: Arc<AtomicUsize>,
    runtime_handle: tokio::runtime::Handle,
    breakpoint_coordinator: Arc<BreakpointCoordinator>,
    policy: ProxyPolicyConfig,
    client_app_resolver: SharedClientAppResolver,
    dataset_epoch: Arc<std::sync::atomic::AtomicU64>,
    #[cfg(feature = "test-support")]
    listener_bind_guard: Option<ListenerBindGuard>,
}

impl ProxyServer {
    pub fn new(config: ProxyConfig) -> Self {
        Self {
            config: Arc::new(config),
            storage: None,
            cert_cache: None,
            mitm_policy: None,
            request_count: Arc::new(AtomicUsize::new(0)),
            runtime_handle: tokio::runtime::Handle::current(),
            breakpoint_coordinator: Arc::new(BreakpointCoordinator::new(Duration::from_secs(60))),
            policy: ProxyPolicyConfig::default(),
            client_app_resolver: Arc::new(NoopClientAppResolver),
            dataset_epoch: Arc::new(std::sync::atomic::AtomicU64::new(0)),
            #[cfg(feature = "test-support")]
            listener_bind_guard: None,
        }
    }

    #[cfg(feature = "test-support")]
    pub fn with_listener_bind_guard(mut self, guard: ListenerBindGuard) -> Self {
        self.listener_bind_guard = Some(guard);
        self
    }

    pub fn with_client_app_resolver(mut self, resolver: Arc<dyn ClientAppResolver>) -> Self {
        self.client_app_resolver = resolver;
        self
    }

    pub fn with_storage(mut self, storage: Arc<TrafficStorage>) -> Self {
        self.storage = Some(storage);
        self
    }

    pub fn with_cert_cache(mut self, cert_cache: Arc<crate::ca::CertCache>) -> Self {
        self.cert_cache = Some(cert_cache);
        self
    }

    pub fn with_mitm_policy(mut self, policy: crate::mitm_policy::SharedMitmPolicy) -> Self {
        self.mitm_policy = Some(policy);
        self
    }

    pub fn with_runtime_handle(mut self, handle: tokio::runtime::Handle) -> Self {
        self.runtime_handle = handle;
        self
    }

    pub fn with_dataset_epoch(mut self, dataset_epoch: Arc<std::sync::atomic::AtomicU64>) -> Self {
        self.dataset_epoch = dataset_epoch;
        self
    }

    pub async fn start(
        &self,
        cancel_token: CancellationToken,
    ) -> ProxyResult<(
        mpsc::UnboundedReceiver<crate::record::TrafficRecord>,
        mpsc::UnboundedReceiver<crate::notice::ProxyNotice>,
    )> {
        let (mut stamped_receiver, notice_receiver) = self.start_stamped(cancel_token).await?;
        let (sender, receiver) = mpsc::unbounded_channel();
        tokio::spawn(async move {
            while let Some(stamped) = stamped_receiver.recv().await {
                if sender.send(stamped.record).is_err() {
                    break;
                }
            }
        });
        Ok((receiver, notice_receiver))
    }

    pub async fn start_stamped(
        &self,
        cancel_token: CancellationToken,
    ) -> ProxyResult<(
        mpsc::UnboundedReceiver<StampedTrafficRecord>,
        mpsc::UnboundedReceiver<crate::notice::ProxyNotice>,
    )> {
        info!(
            target: "qianlier_proxy",
            http_port = ?self.config.http_port,
            https_port = ?self.config.https_port,
            listen_sockets = self.config.listen_sockets.len(),
            max_clients = self.config.max_clients,
            max_concurrent_streams = self.config.max_concurrent_streams,
            keepalive = self.config.keepalive,
            "proxy.server.start"
        );

        let forwarder = Arc::new(create_forwarder(&self.config).await?);
        debug!(target: "qianlier_proxy", "proxy.server.forwarder_ready");

        let (traffic_sender, traffic_receiver) = mpsc::unbounded_channel();
        let traffic_sender = TrafficRecordSender::new(traffic_sender, self.dataset_epoch.clone());
        let (notice_sender, notice_receiver) =
            mpsc::unbounded_channel::<crate::notice::ProxyNotice>();

        let mut handler_builder = HttpMessageHandlerBuilder::new()
            .config(self.config.clone())
            .forwarder(forwarder)
            .stamped_traffic_sender(traffic_sender)
            .notice_sender(notice_sender)
            .policy(self.policy.clone());

        if let Some(ref cert_cache) = self.cert_cache {
            handler_builder = handler_builder.cert_cache(cert_cache.clone());
        }
        if let Some(ref policy) = self.mitm_policy {
            handler_builder = handler_builder.mitm_policy(policy.clone());
        }

        let mut handler = handler_builder.build()?;
        handler.set_breakpoint_coordinator(self.breakpoint_coordinator.clone());
        let handler = Arc::new(handler);
        let client_app_resolver = self.client_app_resolver.clone();

        let connection_builder = Arc::new(self.build_connection_builder());

        let mut join_handles = Vec::new();

        for socket_addr in &self.config.listen_sockets {
            let listener = self.bind_tcp_listener(socket_addr).await?;
            info!(
                target: "qianlier_proxy",
                address = %socket_addr,
                source = "configured_socket",
                "proxy.server.listener_bound"
            );
            let handle = self.spawn_listener(
                listener,
                *socket_addr,
                false,
                connection_builder.clone(),
                handler.clone(),
                cancel_token.clone(),
                client_app_resolver.clone(),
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
                let listener = self.bind_tcp_listener(&addr).await?;
                info!(
                    target: "qianlier_proxy",
                    address = %addr,
                    source = "http_port",
                    "proxy.server.listener_bound"
                );
                let handle = self.spawn_listener(
                    listener,
                    addr,
                    false,
                    connection_builder.clone(),
                    handler.clone(),
                    cancel_token.clone(),
                    client_app_resolver.clone(),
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
                let listener = self.bind_tcp_listener(&addr).await?;
                info!(
                    target: "qianlier_proxy",
                    address = %addr,
                    source = "https_port",
                    "proxy.server.listener_bound"
                );
                let handle = self.spawn_listener(
                    listener,
                    addr,
                    false,
                    connection_builder.clone(),
                    handler.clone(),
                    cancel_token.clone(),
                    client_app_resolver.clone(),
                );
                join_handles.push(handle);
            }
        }

        if join_handles.is_empty() {
            let default_addr = SocketAddr::from(([0, 0, 0, 0], 8080));
            info!(
                target: "qianlier_proxy",
                address = %default_addr,
                "proxy.server.default_listener"
            );
            let listener = self.bind_tcp_listener(&default_addr).await?;
            let handle = self.spawn_listener(
                listener,
                default_addr,
                false,
                connection_builder,
                handler,
                cancel_token.clone(),
                client_app_resolver,
            );
            join_handles.push(handle);
        }

        let storage = self.storage.clone();
        self.runtime_handle.spawn(async move {
            let results = futures::future::join_all(join_handles).await;

            for result in results {
                if let Ok(Err(e)) = result {
                    error!(
                        target: "qianlier_proxy",
                        error = %e,
                        "proxy.server.listener_failed"
                    );
                }
            }

            if let Some(storage) = storage {
                if let Err(e) = storage.cleanup_old_records().await {
                    warn!(
                        target: "qianlier_proxy",
                        error = %e,
                        "proxy.storage.cleanup_failed"
                    );
                }
            }

            info!(target: "qianlier_proxy", "proxy.server.stopped");
        });

        Ok((traffic_receiver, notice_receiver))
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
        client_app_resolver: SharedClientAppResolver,
    ) -> tokio::task::JoinHandle<ProxyResult<()>> {
        let config = self.config.clone();
        let request_count = self.request_count.clone();
        let runtime_handle = self.runtime_handle.clone();

        self.runtime_handle.spawn(async move {
            info!(
                target: "qianlier_proxy",
                address = %addr,
                tls_enabled = tls_enabled,
                "proxy.listener.started"
            );

            loop {
                tokio::select! {
                    accept_result = listener.accept() => {
                        match accept_result {
                            Ok((stream, peer_addr)) => {
                                let current_count = request_count.fetch_add(1, Ordering::SeqCst);
                                if current_count >= config.max_clients {
                                    request_count.fetch_sub(1, Ordering::SeqCst);
                                    warn!(
                                        target: "qianlier_proxy",
                                        peer = %peer_addr,
                                        current_connections = current_count,
                                        max_clients = config.max_clients,
                                        "proxy.listener.reject_max_clients"
                                    );
                                    continue;
                                }

                                debug!(
                                    target: "qianlier_proxy",
                                    peer = %peer_addr,
                                    server = %addr,
                                    current_connections = current_count + 1,
                                    "proxy.connection.accepted"
                                );

                                let handler = handler.clone();
                                let connection_builder = connection_builder.clone();
                                let config = config.clone();
                                let request_count = request_count.clone();
                                // Report the concrete local address of this
                                // connection, not the 0.0.0.0 bind address:
                                // the handler uses it to recognise requests
                                // addressed to this listener (e.g. /cert from
                                // a phone) and traffic records then carry the
                                // real interface instead of 0.0.0.0.
                                let local = stream.local_addr().ok();
                                let server_addr = local.unwrap_or(addr);
                                let resolver = client_app_resolver.clone();

                                runtime_handle.spawn(async move {
                                    // Resolve once after admission. A process scan must
                                    // never stall accept or attribute a remote client.
                                    let source_app = if local.is_some()
                                        && matches!((peer_addr.ip(),server_addr.ip()),
                                            (std::net::IpAddr::V4(peer),std::net::IpAddr::V4(server))
                                                if peer.is_loopback() && server.is_loopback()) {
                                        match tokio::task::spawn_blocking(move || resolver.resolve(peer_addr,server_addr)).await {
                                            Ok(source)=>source,
                                            Err(error)=> {debug!(%error,"Source attribution unavailable"); None}
                                        }
                                    } else {None};
                                    let io = TokioIo::new(stream);
                                    crate::metrics::inc_connections();

                                    // Socket addresses can be reused after a disconnect. Give
                                    // ordinary keep-alive requests a durable scope for revalidation.
                                    let connection_id = uuid::Uuid::new_v4().to_string();
                                    let service = service_fn(move |req: Request<Incoming>| {
                                        let connection_id = connection_id.clone();
                                        let handler = handler.clone();
                                        let source_app = source_app.clone();
                                        async move {
                                            handler
                                                .handle_on_connection(
                                                    req,
                                                    peer_addr,
                                                    server_addr,
                                                    tls_enabled,
                                                    source_app,
                                                    Some(connection_id),
                                                )
                                                .await
                                        }
                                    });

                                    let connection = connection_builder
                                        .serve_connection_with_upgrades(io, service);

                                    let result = if let Some(timeout_duration) = config.connection_handling_timeout {
                                        match timeout(timeout_duration, connection).await {
                                            Ok(result) => Some(result),
                                            Err(_) => {
                                                warn!(
                                                    target: "qianlier_proxy",
                                                    peer = %peer_addr,
                                                    timeout_ms = timeout_duration.as_millis(),
                                                    "proxy.connection.timeout"
                                                );
                                                None
                                            }
                                        }
                                    } else {
                                        Some(connection.await)
                                    };

                                    if let Some(Err(e)) = result {
                                        debug!(
                                            target: "qianlier_proxy",
                                            peer = %peer_addr,
                                            error = %e,
                                            "proxy.connection.error"
                                        );
                                    }

                                    request_count.fetch_sub(1, Ordering::SeqCst);
                                    crate::metrics::dec_connections();
                                    debug!(
                                        target: "qianlier_proxy",
                                        peer = %peer_addr,
                                        "proxy.connection.closed"
                                    );
                                });
                            }
                            Err(e) => {
                                error!(
                                    target: "qianlier_proxy",
                                    address = %addr,
                                    error = %e,
                                    "proxy.listener.accept_failed"
                                );
                            }
                        }
                    }
                    _ = cancel_token.cancelled() => {
                        info!(
                            target: "qianlier_proxy",
                            address = %addr,
                            "proxy.listener.stopping"
                        );
                        break;
                    }
                }
            }

            Ok(())
        })
    }

    async fn bind_tcp_listener(&self, addr: &SocketAddr) -> ProxyResult<TcpListener> {
        #[cfg(feature = "test-support")]
        let guard = self.listener_bind_guard.as_ref();
        #[cfg(not(feature = "test-support"))]
        let guard: Option<&ListenerBindGuard> = None;
        Self::bind_tcp_listener_with(addr, guard, |addr| {
            let socket = if addr.is_ipv6() {
                TcpSocket::new_v6()?
            } else {
                TcpSocket::new_v4()?
            };
            socket.set_reuseaddr(true)?;
            // Keep the bind exclusive so a duplicate instance fails visibly.
            socket
                .bind(*addr)
                .and_then(|()| socket.listen(1024))
                .map_err(|source| crate::error::ProxyError::Listen {
                    addr: *addr,
                    source,
                })
        })
        .await
    }

    async fn bind_tcp_listener_with(
        addr: &SocketAddr,
        guard: Option<&ListenerBindGuard>,
        system_bind: impl FnOnce(&SocketAddr) -> ProxyResult<TcpListener>,
    ) -> ProxyResult<TcpListener> {
        if let Some(guard) =
            guard.filter(|guard| guard.blocked || (guard.loopback_only && !addr.ip().is_loopback()))
        {
            guard.hits.fetch_add(1, Ordering::SeqCst);
            return Err(crate::error::ProxyError::Listen {
                addr: *addr,
                source: std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "UI fixture listener bind blocked",
                ),
            });
        }
        system_bind(addr)
    }

    pub fn current_connections(&self) -> usize {
        self.request_count.load(Ordering::SeqCst)
    }

    pub fn subscribe_breakpoints(&self) -> tokio::sync::broadcast::Receiver<BreakpointHit> {
        self.breakpoint_coordinator.subscribe()
    }

    pub fn respond_breakpoint(&self, id: &str, decision: BreakpointDecision) -> anyhow::Result<()> {
        self.breakpoint_coordinator.respond(id, decision)
    }

    pub fn cancel_breakpoints(&self) {
        self.breakpoint_coordinator.cancel_all();
    }
}

pub struct ProxyServerBuilder {
    config: ProxyConfig,
    storage: Option<Arc<TrafficStorage>>,
    cert_cache: Option<Arc<crate::ca::CertCache>>,
    runtime_handle: Option<tokio::runtime::Handle>,
    policy: ProxyPolicyConfig,
    mitm_policy: Option<crate::mitm_policy::SharedMitmPolicy>,
    client_app_resolver: Option<SharedClientAppResolver>,
    dataset_epoch: Option<Arc<std::sync::atomic::AtomicU64>>,
    #[cfg(feature = "test-support")]
    listener_bind_guard: Option<ListenerBindGuard>,
}

impl ProxyServerBuilder {
    pub fn new() -> Self {
        Self {
            config: ProxyConfig::default(),
            storage: None,
            cert_cache: None,
            runtime_handle: None,
            policy: ProxyPolicyConfig::default(),
            mitm_policy: None,
            client_app_resolver: None,
            dataset_epoch: None,
            #[cfg(feature = "test-support")]
            listener_bind_guard: None,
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

    pub fn mitm_policy(mut self, policy: crate::mitm_policy::SharedMitmPolicy) -> Self {
        self.mitm_policy = Some(policy);
        self
    }

    pub fn client_app_resolver(mut self, resolver: SharedClientAppResolver) -> Self {
        self.client_app_resolver = Some(resolver);
        self
    }

    pub fn dataset_epoch(mut self, dataset_epoch: Arc<std::sync::atomic::AtomicU64>) -> Self {
        self.dataset_epoch = Some(dataset_epoch);
        self
    }

    #[cfg(feature = "test-support")]
    pub fn listener_bind_guard(mut self, guard: ListenerBindGuard) -> Self {
        self.listener_bind_guard = Some(guard);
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

        if let Some(policy) = self.mitm_policy {
            server = server.with_mitm_policy(policy);
        }

        if let Some(handle) = self.runtime_handle {
            server = server.with_runtime_handle(handle);
        }

        if let Some(resolver) = self.client_app_resolver {
            server = server.with_client_app_resolver(resolver);
        }

        if let Some(dataset_epoch) = self.dataset_epoch {
            server = server.with_dataset_epoch(dataset_epoch);
        }
        #[cfg(feature = "test-support")]
        if let Some(guard) = self.listener_bind_guard {
            server = server.with_listener_bind_guard(guard);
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
        let server = ProxyServer::new(ProxyConfig::default());
        let listener = server.bind_tcp_listener(&addr).await;
        assert!(listener.is_ok());
    }

    #[tokio::test]
    async fn test_tcp_listener_rejects_duplicate_bind() {
        let addr: SocketAddr = "127.0.0.1:0".parse().expect("valid address");
        let server = ProxyServer::new(ProxyConfig::default());
        let first = server
            .bind_tcp_listener(&addr)
            .await
            .expect("first bind succeeds");
        let bound = first.local_addr().expect("listener addr");
        let second = server.bind_tcp_listener(&bound).await;
        assert!(
            matches!(second, Err(crate::ProxyError::Listen { .. })),
            "second listener on the same port must be rejected, got {second:?}"
        );
    }

    #[cfg(feature = "test-support")]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn listener_guard_is_fixture_scoped_and_runs_before_system_bind() {
        let first = ListenerBindGuard::blocking();
        let second = ListenerBindGuard::blocking();
        let first_native_calls = Arc::new(AtomicUsize::new(0));
        let second_native_calls = Arc::new(AtomicUsize::new(0));
        let addr: SocketAddr = "127.0.0.1:0".parse().expect("valid address");
        let first_call_counter = first_native_calls.clone();
        let second_call_counter = second_native_calls.clone();
        let ordinary_server = ProxyServer::new(ProxyConfig::default());

        let (first_result, second_result, ordinary_result) = tokio::join!(
            ProxyServer::bind_tcp_listener_with(&addr, Some(&first), move |_| {
                first_call_counter.fetch_add(1, Ordering::SeqCst);
                Err(crate::ProxyError::Listen {
                    addr,
                    source: std::io::Error::other("unexpected system bind"),
                })
            }),
            ProxyServer::bind_tcp_listener_with(&addr, Some(&second), move |_| {
                second_call_counter.fetch_add(1, Ordering::SeqCst);
                Err(crate::ProxyError::Listen {
                    addr,
                    source: std::io::Error::other("unexpected system bind"),
                })
            }),
            ordinary_server.bind_tcp_listener(&addr)
        );

        assert!(matches!(
            first_result,
            Err(crate::ProxyError::Listen { .. })
        ));
        assert!(matches!(
            second_result,
            Err(crate::ProxyError::Listen { .. })
        ));
        assert_eq!(first.blocked_attempts(), 1);
        assert_eq!(second.blocked_attempts(), 1);
        assert_eq!(first_native_calls.load(Ordering::SeqCst), 0);
        assert_eq!(second_native_calls.load(Ordering::SeqCst), 0);
        let ordinary = ordinary_result.expect("unrelated controlled loopback bind succeeds");
        assert!(
            ordinary
                .local_addr()
                .expect("bound address")
                .ip()
                .is_loopback()
        );

        let loopback_guard = ListenerBindGuard::loopback_only();
        let loopback_addr: SocketAddr = "127.0.0.1:0".parse().expect("valid loopback");
        let listener =
            ProxyServer::bind_tcp_listener_with(&loopback_addr, Some(&loopback_guard), |addr| {
                let listener = std::net::TcpListener::bind(addr).map_err(|source| {
                    crate::ProxyError::Listen {
                        addr: *addr,
                        source,
                    }
                })?;
                listener
                    .set_nonblocking(true)
                    .map_err(|source| crate::ProxyError::Listen {
                        addr: *addr,
                        source,
                    })?;
                TcpListener::from_std(listener).map_err(|source| crate::ProxyError::Listen {
                    addr: *addr,
                    source,
                })
            })
            .await
            .expect("explicit local fixture permits a controlled loopback bind");
        assert!(
            listener
                .local_addr()
                .expect("local listener address")
                .ip()
                .is_loopback()
        );
        drop(listener);

        let external_addr: SocketAddr =
            "203.0.113.9:19843".parse().expect("synthetic non-loopback");
        let external_native_calls = AtomicUsize::new(0);
        let rejected =
            ProxyServer::bind_tcp_listener_with(&external_addr, Some(&loopback_guard), |_| {
                external_native_calls.fetch_add(1, Ordering::SeqCst);
                Err(crate::ProxyError::Listen {
                    addr: external_addr,
                    source: std::io::Error::other("unexpected external bind"),
                })
            })
            .await;
        assert!(matches!(rejected, Err(crate::ProxyError::Listen { .. })));
        assert_eq!(loopback_guard.blocked_attempts(), 1);
        assert_eq!(external_native_calls.load(Ordering::SeqCst), 0);
    }

    #[cfg(feature = "test-support")]
    #[tokio::test]
    async fn ordinary_loopback_listener_still_binds_and_rejects_duplicate() {
        let addr: SocketAddr = "127.0.0.1:0".parse().expect("valid address");
        let server = ProxyServer::new(ProxyConfig::default());
        let first = server.bind_tcp_listener(&addr).await.expect("first bind");
        let bound = first.local_addr().expect("bound address");
        let second = server.bind_tcp_listener(&bound).await;
        assert!(matches!(second, Err(crate::ProxyError::Listen { .. })));
    }
}
