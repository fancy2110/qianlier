use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use tracing::{debug, error, info};

use crate::model::traffic::NetworkMode;
use crate::model::traffic::{TrafficEpoch, TrafficPublication};
use crate::service::agent::NetAgent;
use crate::service::capture::CaptureStartOptions;
use crate::service::tunnel::TunnelService;

pub mod agent;
pub(crate) mod capture;
pub mod capture_context;
pub(crate) mod capture_parser;
pub mod capture_source;
pub(crate) mod device;
pub mod diagnostics;
#[cfg(target_os = "macos")]
pub(crate) mod ne_activation;
#[cfg(target_os = "macos")]
pub(crate) mod ne_capture;
pub(crate) mod proxy;
pub(crate) mod source_app;
pub mod system_proxy;
pub mod tunnel;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ServiceStatus {
    Idle,
    Starting,
    Running,
    Stopping,
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TrafficDropped {
    pub count: u64,
}

#[derive(Clone)]
pub struct DroppedTrafficTelemetry {
    count: Arc<AtomicU64>,
    tx: broadcast::Sender<TrafficDropped>,
}

impl DroppedTrafficTelemetry {
    pub fn new() -> Self {
        let (tx, _) = broadcast::channel(32);
        Self {
            count: Arc::new(AtomicU64::new(0)),
            tx,
        }
    }

    pub fn record(&self, dropped: u64) -> u64 {
        let count = self.count.fetch_add(dropped, Ordering::SeqCst) + dropped;
        if let Err(error) = self.tx.send(TrafficDropped { count }) {
            debug!(target: "qianlier_service", %error, "service.dropped_telemetry.no_subscribers");
        }
        count
    }

    /// Cumulative lost records since the most recent start or mode change.
    pub fn count(&self) -> u64 {
        self.count.load(Ordering::SeqCst)
    }

    pub fn reset(&self) {
        self.count.store(0, Ordering::SeqCst);
        if let Err(error) = self.tx.send(TrafficDropped { count: 0 }) {
            debug!(target: "qianlier_service", %error, "service.dropped_telemetry.no_subscribers");
        }
    }

    pub fn subscribe(&self) -> broadcast::Receiver<TrafficDropped> {
        self.tx.subscribe()
    }
}

/// Unlike a naked hit, a delayed envelope cannot outlive its proxy relay.
/// A weak marker cannot keep a stopped proxy alive.
#[derive(Clone, Debug)]
pub struct BreakpointEvent {
    pub hit: ::proxy::breakpoint::BreakpointHit,
    pub published: std::time::Instant,
    pub relay: std::sync::Weak<()>,
}

#[derive(Clone)]
pub(crate) struct BreakpointBus {
    hits: broadcast::Sender<::proxy::breakpoint::BreakpointHit>,
    events: broadcast::Sender<BreakpointEvent>,
}
impl BreakpointBus {
    fn new() -> Self {
        Self {
            hits: broadcast::channel(64).0,
            events: broadcast::channel(64).0,
        }
    }
    fn publish(&self, hit: ::proxy::breakpoint::BreakpointHit, relay: &Arc<()>) {
        if self.hits.receiver_count() > 0 && self.hits.send(hit.clone()).is_err() {
            debug!("Breakpoint observer disconnected");
        }
        let event = BreakpointEvent {
            hit,
            published: std::time::Instant::now(),
            relay: Arc::downgrade(relay),
        };
        if self.events.send(event).is_err() && self.hits.receiver_count() == 0 {
            debug!("No breakpoint subscribers");
        }
    }
}

pub struct Service {
    pub is_active: bool,
    pub last_error: Option<String>,
    status: ServiceStatus,
    current_mode: NetworkMode,
    publication_epoch: TrafficEpoch,
    traffic_tx: broadcast::Sender<TrafficPublication>,
    status_tx: broadcast::Sender<ServiceStatus>,
    breakpoint_tx: BreakpointBus,
    notice_tx: broadcast::Sender<::proxy::ProxyNotice>,
    dropped_traffic: DroppedTrafficTelemetry,
    agent: Option<Box<dyn NetAgent>>,
    relay_handle: Option<JoinHandle<()>>,
    capture_options: Option<(CaptureStartOptions, capture::CaptureExit)>,
    active_proxy_settings: Option<crate::settings::DaoSettings>,
    tunnel_service: Option<Arc<TunnelService>>,
    #[cfg(feature = "test-support")]
    test_proxy_storage: Option<Arc<::proxy::TrafficStorage>>,
    #[cfg(feature = "test-support")]
    proxy_listener_bind_guard: Option<::proxy::ListenerBindGuard>,
    #[cfg(feature = "test-support")]
    fixture_context: Option<crate::ui_test_guard::UiFixtureContext>,
}

impl Service {
    pub fn new(
        network_mode: NetworkMode,
        traffic_tx: broadcast::Sender<TrafficPublication>,
        status_tx: broadcast::Sender<ServiceStatus>,
    ) -> Self {
        let breakpoint_tx = BreakpointBus::new();
        let (notice_tx, _) = broadcast::channel(64);
        Self {
            is_active: false,
            last_error: None,
            status: ServiceStatus::Idle,
            current_mode: network_mode,
            publication_epoch: TrafficEpoch::new(),
            traffic_tx,
            status_tx,
            breakpoint_tx,
            notice_tx,
            dropped_traffic: DroppedTrafficTelemetry::new(),
            agent: None,
            relay_handle: None,
            capture_options: None,
            active_proxy_settings: None,
            tunnel_service: None,
            #[cfg(feature = "test-support")]
            test_proxy_storage: None,
            #[cfg(feature = "test-support")]
            proxy_listener_bind_guard: None,
            #[cfg(feature = "test-support")]
            fixture_context: None,
        }
    }

    #[cfg(feature = "test-support")]
    pub fn set_proxy_listener_bind_guard(&mut self, guard: ::proxy::ListenerBindGuard) {
        self.proxy_listener_bind_guard = Some(guard);
    }

    #[cfg(feature = "test-support")]
    pub fn set_ui_fixture_context(&mut self, context: crate::ui_test_guard::UiFixtureContext) {
        self.fixture_context = Some(context);
    }

    pub fn status(&self) -> &ServiceStatus {
        &self.status
    }

    /// The bound plaintext HTTP/CONNECT listener, independent of pending edits.
    pub fn running_http_port(&self) -> Option<u16> {
        if !self.is_active
            || self.current_mode != NetworkMode::Proxy
            || self.status != ServiceStatus::Running
            || self.relay_handle.as_ref()?.is_finished()
        {
            return None;
        }
        self.agent.as_ref()?.running_http_port()
    }

    pub fn mode(&self) -> NetworkMode {
        self.current_mode
    }

    /// Both listeners are bound before the agent reports ready. Read HTTPS
    /// from that launch snapshot, never from pending settings edits.
    pub fn running_proxy_ports(&self) -> Option<(u16, u16)> {
        let http = self.running_http_port()?;
        let active = self.active_proxy_settings.as_ref()?;
        Some((http, active.https_port.unwrap_or(8443)))
    }

    pub fn dropped_traffic(&self) -> DroppedTrafficTelemetry {
        self.dropped_traffic.clone()
    }

    pub fn subscribe_status(&self) -> broadcast::Receiver<ServiceStatus> {
        self.status_tx.subscribe()
    }

    pub fn subscribe_breakpoints(&self) -> broadcast::Receiver<::proxy::breakpoint::BreakpointHit> {
        self.breakpoint_tx.hits.subscribe()
    }

    pub fn subscribe_breakpoint_events(&self) -> broadcast::Receiver<BreakpointEvent> {
        self.breakpoint_tx.events.subscribe()
    }

    pub fn subscribe_notices(&self) -> broadcast::Receiver<::proxy::ProxyNotice> {
        self.notice_tx.subscribe()
    }

    pub fn proxy_storage(&self) -> Option<Arc<::proxy::TrafficStorage>> {
        #[cfg(feature = "test-support")]
        if self.test_proxy_storage.is_some() {
            return self.test_proxy_storage.clone();
        }
        self.agent
            .as_ref()
            .and_then(|agent| agent.traffic_storage())
    }

    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub fn set_proxy_storage_for_tests(&mut self, storage: Option<Arc<::proxy::TrafficStorage>>) {
        self.test_proxy_storage = storage;
    }

    fn publish_status(&self, status: ServiceStatus) {
        debug!(
            target: "qianlier_service",
            mode = %self.current_mode,
            status = ?status,
            "service.status.publish"
        );
        if let Err(err) = self.status_tx.send(status) {
            debug!("No service status subscribers available: {}", err);
        }
    }

    pub fn set_mode(&mut self, mode: NetworkMode) -> anyhow::Result<()> {
        if self.is_active {
            info!(
                target: "qianlier_service",
                current_mode = %self.current_mode,
                requested_mode = %mode,
                "service.mode_change.rejected_active"
            );
            anyhow::bail!("Stop the active service before changing network mode");
        }
        let previous = self.current_mode;
        self.current_mode = mode;
        self.dropped_traffic.reset();
        if mode != NetworkMode::Capture {
            self.capture_options = None;
        }
        info!(
            target: "qianlier_service",
            previous_mode = %previous,
            mode = %mode,
            "service.mode_changed"
        );
        Ok(())
    }

    pub(crate) fn configure_capture(
        &mut self,
        options: CaptureStartOptions,
    ) -> anyhow::Result<tokio::sync::oneshot::Receiver<anyhow::Result<()>>> {
        if self.is_active {
            info!(
                target: "qianlier_service",
                mode = %self.current_mode,
                "service.capture_config.rejected_active"
            );
            anyhow::bail!("Stop the active service before configuring capture");
        }
        info!(
            target: "qianlier_service",
            "service.capture_config.updated"
        );
        let (exit, result) = tokio::sync::oneshot::channel();
        self.capture_options = Some((options, exit));
        Ok(result)
    }

    pub(crate) fn monitor_capture(
        &self,
        owner: &Arc<tokio::sync::Mutex<Self>>,
        exit: tokio::sync::oneshot::Receiver<anyhow::Result<()>>,
    ) {
        let owner = Arc::downgrade(owner);
        // Keep the task identity alive until the worker has exited. An explicit
        // stop takes the relay, so a delayed exit cannot affect a later run.
        let Some(run) = self.relay_handle.as_ref().map(JoinHandle::abort_handle) else {
            return;
        };
        tokio::spawn(async move {
            let result = exit
                .await
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Capture worker exited unexpectedly")));
            let Some(owner) = owner.upgrade() else { return };
            let mut service = owner.lock().await;
            if service.relay_handle.as_ref().map(JoinHandle::id) != Some(run.id()) {
                return;
            }
            let result = result.and(service.drain_capture().await);
            if let Some(tunnel) = &service.tunnel_service {
                tunnel.stop().await;
            }
            service.is_active = false;
            service.last_error = result.err().map(|error| error.to_string());
            service.status = service
                .last_error
                .clone()
                .map_or(ServiceStatus::Idle, ServiceStatus::Failed);
            service.publish_status(service.status.clone());
        });
    }

    async fn drain_capture(&mut self) -> anyhow::Result<()> {
        // Stop the producer first. Dropping the agent closes its last sender,
        // leaving only the bounded broadcast backlog to relay, even on EOF.
        if let Some(mut agent) = self.agent.take() {
            agent.stop();
        }
        if let Some(relay) = self.relay_handle.take() {
            relay.await?;
        }
        // The backend consumes a second bounded broadcast. Give it time to
        // receive the tail before publishing Idle. A pending delivery is
        // neither a confirmed write nor a definite drop.
        let drained = async {
            while !self.traffic_tx.is_empty() {
                tokio::time::sleep(std::time::Duration::from_millis(2)).await;
            }
        };
        if tokio::time::timeout(std::time::Duration::from_secs(2), drained)
            .await
            .is_err()
        {
            anyhow::bail!(
                "Capture stopped with {} queued records awaiting delivery",
                self.traffic_tx.len()
            );
        }
        Ok(())
    }

    // The handler needs both an allow-list match and the certificate cache
    // provisioned at startup. A policy edit cannot create that cache.
    fn has_tls_cache(&self) -> bool {
        self.active_proxy_settings.as_ref().is_some_and(|active| {
            active
                .ssl_proxying_hosts
                .iter()
                .any(|h| ::proxy::mitm_policy::normalize_host(h).is_some())
        })
    }

    pub(crate) fn proxy_restart_required(&self, settings: &crate::settings::DaoSettings) -> bool {
        self.is_active
            && self.current_mode == NetworkMode::Proxy
            && self.active_proxy_settings.as_ref().is_some_and(|active| {
                active.proxy_runtime_fields_changed(settings)
                    || (!self.has_tls_cache() && !settings.ssl_proxying_hosts.is_empty())
            })
    }

    /// Resume the currently paused breakpoint.
    pub fn respond_breakpoint(
        &self,
        id: &str,
        decision: ::proxy::breakpoint::BreakpointDecision,
    ) -> anyhow::Result<()> {
        if let Some(ref agent) = self.agent {
            agent.respond_breakpoint(id, decision)
        } else {
            anyhow::bail!("No active proxy service")
        }
    }

    /// Toggle per-host HTTPS decryption on the active proxy, persisting nothing
    /// here (the caller updates `DaoSettings`).
    pub(crate) fn set_host_decryption(
        &mut self,
        host: &str,
        enabled: bool,
    ) -> anyhow::Result<bool> {
        if let Some(ref mut agent) = self.agent {
            let selected = agent.set_host_decryption(host, enabled)?;
            Ok(selected && self.has_tls_cache())
        } else {
            anyhow::bail!("Start the proxy before enabling HTTPS for a host")
        }
    }

    pub(crate) fn set_tunnel_service(&mut self, tunnel_service: Arc<TunnelService>) {
        tunnel_service.set_publication_epoch(self.publication_epoch.clone());
        self.tunnel_service = Some(tunnel_service);
    }

    pub(crate) fn set_publication_epoch(&mut self, epoch: TrafficEpoch) {
        self.publication_epoch = epoch;
        if let Some(tunnel_service) = &self.tunnel_service {
            tunnel_service.set_publication_epoch(self.publication_epoch.clone());
        }
    }

    /// Start capture service. Called from IPC command handlers.
    pub async fn connect(&mut self, settings: &crate::settings::DaoSettings) -> anyhow::Result<()> {
        #[cfg(feature = "test-support")]
        if self.fixture_context.is_some() && self.current_mode != NetworkMode::Proxy {
            if let Some(context) = &self.fixture_context {
                context.block(crate::ui_test_guard::Boundary::ServiceStart);
            }
            anyhow::bail!("System capture is unavailable in this UI fixture");
        }
        if self.is_active {
            debug!(
                target: "qianlier_service",
                mode = %self.current_mode,
                "service.connect.already_active"
            );
            return Ok(());
        }

        let started_at = std::time::Instant::now();
        self.last_error = None;
        self.dropped_traffic.reset();
        self.status = ServiceStatus::Starting;
        self.publish_status(ServiceStatus::Starting);
        info!(
            target: "qianlier_service",
            mode = %self.current_mode,
            "service.connect.start"
        );

        // ── Create and start the agent ──
        let agent_result: anyhow::Result<Box<dyn NetAgent>> = match self.current_mode {
            NetworkMode::Proxy => {
                crate::service::proxy::ProxyLaunchConfig::try_from(settings).map(|config| {
                    crate::service::proxy::factory_proxy(
                        config,
                        self.breakpoint_tx.clone(),
                        self.notice_tx.clone(),
                        self.publication_epoch.clone(),
                        #[cfg(feature = "test-support")]
                        self.proxy_listener_bind_guard.clone(),
                    )
                })
            }
            NetworkMode::Capture => match self.capture_options.take() {
                None => Err(anyhow::anyhow!("Capture requires a selected device")),
                Some((options, exit)) if options.is_system_extension() => {
                    #[cfg(target_os = "macos")]
                    {
                        Ok(ne_capture::factory_system_extension(
                            exit,
                            self.publication_epoch.clone(),
                        ))
                    }
                    #[cfg(not(target_os = "macos"))]
                    {
                        drop(exit);
                        Err(anyhow::anyhow!("System Capture is only available on macOS"))
                    }
                }
                Some((options, exit)) => Ok(capture::factory_capture(
                    options,
                    exit,
                    self.publication_epoch.clone(),
                )),
            },
            NetworkMode::Vpn => Err(anyhow::anyhow!(
                "VPN is a read-only system tunnel monitor; packet capture is not implemented"
            )),
        };
        let mut agent = match agent_result {
            Ok(agent) => agent,
            Err(error) => {
                let message = format!("Failed to configure {} agent: {error}", self.current_mode);
                error!(
                    target: "qianlier_service",
                    mode = %self.current_mode,
                    error = %error,
                    "service.agent.configure_failed"
                );
                self.last_error = Some(message.clone());
                self.status = ServiceStatus::Failed(message.clone());
                self.publish_status(self.status.clone());
                return Err(anyhow::anyhow!(message));
            }
        };

        // A short capture can complete before start returns.
        let capture = self.current_mode == NetworkMode::Capture;
        let capture_rx = capture.then(|| agent.subscribe());
        agent.start().map_err(|e| {
            if capture {
                agent.stop();
            }
            let msg = format!("Failed to start {} agent: {}", agent.name(), e);
            error!(
                target: "qianlier_service",
                mode = %self.current_mode,
                agent = agent.name(),
                error = %e,
                "service.agent.start_failed"
            );
            self.last_error = Some(msg.clone());
            self.status = ServiceStatus::Failed(msg.clone());
            self.publish_status(self.status.clone());
            e.context(msg)
        })?;

        // ── Relay: agent's broadcast → AppState's broadcast → Tauri events ──
        let mut agent_rx = capture_rx.unwrap_or_else(|| agent.subscribe());
        let traffic_tx = self.traffic_tx.clone();
        let dropped = self.dropped_traffic.clone();
        let status_tx = self.status_tx.clone();
        let agent_name = agent.name().to_string();

        let relay = tokio::spawn(async move {
            info!("{} traffic relay started", agent_name);
            let mut count: u64 = 0;
            loop {
                match agent_rx.recv().await {
                    Ok(record) => {
                        if traffic_tx.send(record).is_err() {
                            debug!("{} traffic relay: no receivers", agent_name);
                            if capture {
                                dropped.record(1);
                                continue;
                            }
                            break;
                        }
                        count += 1;
                    }
                    Err(broadcast::error::RecvError::Lagged(n)) => {
                        dropped.record(n);
                        debug!("{} traffic relay lagged by {} records", agent_name, n);
                    }
                    Err(broadcast::error::RecvError::Closed) => {
                        info!("{} traffic relay: agent channel closed", agent_name);
                        break;
                    }
                }
            }
            info!(
                "{} traffic relay stopped ({} records relayed)",
                agent_name, count
            );
            if !capture && let Err(err) = status_tx.send(ServiceStatus::Idle) {
                debug!("No service status subscribers available: {}", err);
            }
        });

        self.relay_handle = Some(relay);
        self.agent = Some(agent);
        self.is_active = true;
        self.active_proxy_settings =
            (self.current_mode == NetworkMode::Proxy).then(|| settings.clone());
        self.status = ServiceStatus::Running;
        self.publish_status(ServiceStatus::Running);

        // ── Auto-start tunnel gateway alongside proxy/capture ──
        if let Some(ref tunnel) = self.tunnel_service {
            match tunnel.ensure_started().await {
                Ok(true) => info!(
                    target: "qianlier_service",
                    "tunnel.gateway.auto_started"
                ),
                Ok(false) => debug!(
                    target: "qianlier_service",
                    "tunnel.gateway.already_running"
                ),
                Err(e) => info!(
                    target: "qianlier_service",
                    error = %e,
                    "tunnel.gateway.auto_start_failed_non_fatal"
                ),
            }
        } else {
            info!(
                target: "qianlier_service",
                "tunnel.gateway.not_configured_skip"
            );
        }

        info!(
            target: "qianlier_service",
            mode = %self.current_mode,
            elapsed_ms = started_at.elapsed().as_millis(),
            "service.connect.complete"
        );
        Ok(())
    }

    pub async fn disconnect(&mut self) {
        if !self.is_active {
            debug!(
                target: "qianlier_service",
                mode = %self.current_mode,
                "service.disconnect.ignored_idle"
            );
            return;
        }

        let started_at = std::time::Instant::now();
        self.status = ServiceStatus::Stopping;
        self.publish_status(ServiceStatus::Stopping);
        info!(
            target: "qianlier_service",
            mode = %self.current_mode,
            "service.disconnect.start"
        );

        let capture_error = if self.current_mode == NetworkMode::Capture {
            self.drain_capture().await.err()
        } else {
            if let Some(handle) = self.relay_handle.take() {
                handle.abort();
            }
            if let Some(mut agent) = self.agent.take() {
                agent.stop();
            }
            None
        };
        self.active_proxy_settings = None;

        // Stop tunnel gateway
        if let Some(ref tunnel) = self.tunnel_service {
            tunnel.stop().await;
            info!(target: "qianlier_service", "tunnel.gateway.stopped");
        }

        self.is_active = false;
        if let Some(error) = capture_error {
            self.last_error = Some(error.to_string());
            self.status = ServiceStatus::Failed(error.to_string());
        } else {
            self.status = ServiceStatus::Idle;
        }
        self.publish_status(self.status.clone());
        info!(
            target: "qianlier_service",
            mode = %self.current_mode,
            elapsed_ms = started_at.elapsed().as_millis(),
            "service.disconnect.complete"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_mode_clears_capture_options_when_leaving_capture() {
        let (traffic_tx, _) = broadcast::channel(4);
        let (status_tx, _) = broadcast::channel(4);
        let mut service = Service::new(NetworkMode::Capture, traffic_tx, status_tx);

        // Seed capture options, then bind to Proxy: they must be dropped so a
        // later connect cannot reuse a stale device under the wrong agent.
        service
            .configure_capture(CaptureStartOptions::system_extension())
            .expect("seed capture options");
        assert!(service.capture_options.is_some());

        service.set_mode(NetworkMode::Proxy).expect("bind to proxy");
        assert_eq!(service.current_mode, NetworkMode::Proxy);
        assert!(service.capture_options.is_none());
    }

    #[test]
    fn set_mode_is_rejected_while_service_active() {
        let (traffic_tx, _) = broadcast::channel(4);
        let (status_tx, _) = broadcast::channel(4);
        let mut service = Service::new(NetworkMode::Proxy, traffic_tx, status_tx);
        service.is_active = true;

        let error = service
            .set_mode(NetworkMode::Capture)
            .expect_err("mode switch must be rejected while active");
        assert!(error.to_string().contains("Stop the active service"));
        assert_eq!(service.current_mode, NetworkMode::Proxy);
    }

    #[tokio::test]
    async fn vpn_connect_reports_unsupported_instead_of_running() {
        let (traffic_tx, _) = broadcast::channel(4);
        let (status_tx, mut status_rx) = broadcast::channel(4);
        let mut service = Service::new(NetworkMode::Vpn, traffic_tx, status_tx);

        let error = service
            .connect(&crate::settings::DaoSettings::default())
            .await
            .expect_err("VPN capture must not report success without an agent");

        assert!(error.to_string().contains("read-only"));
        assert!(!service.is_active);
        assert!(matches!(service.status(), ServiceStatus::Failed(_)));
        assert_eq!(
            status_rx.try_recv().expect("Starting status"),
            ServiceStatus::Starting
        );
        assert!(matches!(
            status_rx.try_recv().expect("Failed status"),
            ServiceStatus::Failed(_)
        ));
    }

    #[test]
    fn restart_requirement_compares_against_active_proxy_snapshot() {
        let (traffic_tx, _) = broadcast::channel(4);
        let (status_tx, _) = broadcast::channel(4);
        let active = crate::settings::DaoSettings::default();
        let mut service = Service::new(NetworkMode::Proxy, traffic_tx, status_tx);
        service.is_active = true;
        service.active_proxy_settings = Some(active.clone());

        let mut changed = active.clone();
        changed.max_clients += 1;
        assert!(service.proxy_restart_required(&changed));
        assert!(!service.proxy_restart_required(&active));
    }

    #[tokio::test]
    async fn running_http_port_tracks_listener_not_draft() {
        let (tx, _keep) = broadcast::channel(4);
        let (status, _) = broadcast::channel(4);
        let mut service = Service::new(NetworkMode::Proxy, tx, status);
        assert_eq!(service.running_http_port(), None);
        use super::proxy::tests::assert_listeners;
        let port = || std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let (first, second, other) = (port(), port(), port());
        let (initial, next, https) = (
            first.local_addr().unwrap().port(),
            second.local_addr().unwrap().port(),
            other.local_addr().unwrap().port(),
        );
        let mut draft = crate::settings::DaoSettings {
            http_port: Some(initial),
            https_port: Some(https),
            ssl_proxying_enabled: false,
            storage_enabled: false,
            ..Default::default()
        };
        drop((first, other));
        service.connect(&draft).await.unwrap();
        assert_listeners([initial, https], true);
        assert_eq!(service.running_http_port(), Some(initial));
        draft.http_port = Some(next);
        assert_eq!(service.running_http_port(), Some(initial));
        service.disconnect().await;
        assert_listeners([initial, https], false);
        assert_eq!(service.running_http_port(), None);
        drop(second);
        service.connect(&draft).await.unwrap();
        assert_listeners([next, https], true);
        assert_eq!(service.running_http_port(), Some(next));
        service.disconnect().await;
        assert_listeners([next, https], false);
        assert_eq!(service.running_http_port(), None);
    }

    #[tokio::test]
    async fn first_ssl_host_without_a_provisioned_cache_is_pending() {
        let (tx, _keep) = broadcast::channel(4);
        let (status, _) = broadcast::channel(4);
        let mut service = Service::new(NetworkMode::Proxy, tx, status);
        let (http, https) = super::proxy::tests::available_ports();
        let mut settings = crate::settings::DaoSettings {
            http_port: Some(http),
            https_port: Some(https),
            ssl_proxying_enabled: false,
            ssl_proxying_hosts: vec![],
            storage_enabled: false,
            ..Default::default()
        };
        service.connect(&settings).await.unwrap();
        let host = "example.test";
        settings.ssl_proxying_hosts.push(host.into());
        let enabled = service.set_host_decryption(host, true).unwrap();
        let pending = service.proxy_restart_required(&settings);
        settings.ssl_proxying_hosts.clear();
        let removed = service.set_host_decryption(host, false).unwrap();
        let reverted = service.proxy_restart_required(&settings);
        service.disconnect().await;
        assert_eq!(
            (enabled, pending, removed, reverted),
            (false, true, false, false)
        );

        // A proxy already started with a host list has a certificate cache.
        settings.ssl_proxying_hosts.push("other.test".into());
        service.active_proxy_settings = Some(settings.clone());
        service.is_active = true;
        settings.ssl_proxying_hosts.push(host.into());
        assert!(!service.proxy_restart_required(&settings));
        settings.ssl_proxying_hosts.clear();
        assert!(!service.proxy_restart_required(&settings));
    }

    #[test]
    fn dns_only_edits_require_restart_until_reverted() {
        let (tx, _) = broadcast::channel(4);
        let (status, _) = broadcast::channel(4);
        let mut service = Service::new(NetworkMode::Proxy, tx, status);
        let mut current = crate::settings::DaoSettings::default();
        service.active_proxy_settings = Some(current.clone());
        service.is_active = true;
        assert!(!service.proxy_restart_required(&current));
        current.dns_spoof_rules.push(crate::settings::DnsSpoofRule {
            id: "dns".into(),
            name: "local".into(),
            host_pattern: "local.test".into(),
            target_ip: "127.0.0.1".into(),
            enabled: true,
        });
        assert!(service.proxy_restart_required(&current));
        service.active_proxy_settings = Some(current.clone());
        assert!(!service.proxy_restart_required(&current));
        current.dns_spoof_rules[0].enabled = false;
        assert!(service.proxy_restart_required(&current));
        current.dns_spoof_rules[0].enabled = true;
        assert!(!service.proxy_restart_required(&current));
        current.dns_spoof_rules.clear();
        assert!(service.proxy_restart_required(&current));
        service.is_active = false;
        assert!(!service.proxy_restart_required(&current));
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn saved_ports_wait_for_restart_and_mode_resets_drops() {
        use super::{proxy::tests::assert_listeners, system_proxy::SystemProxyManager};
        use crate::{
            commands::settings::{patch_settings, set_network_mode},
            model::traffic::TrafficStore,
            settings::DaoSettings,
            state::AppState,
        };
        const CHILD: &str = "QIANLIER_PORT_LAB";
        let Some(home) = std::env::var_os(CHILD) else {
            let dir = tempfile::tempdir().unwrap();
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "service::tests::saved_ports_wait_for_restart_and_mode_resets_drops",
                    "--nocapture",
                ])
                .env(CHILD, dir.path())
                .env("HOME", dir.path())
                .env("XDG_CONFIG_HOME", dir.path())
                .env("XDG_DATA_HOME", dir.path())
                .status()
                .unwrap();
            assert!(result.success() && dir.path().join("passed").exists());
            return;
        };
        let home = std::path::PathBuf::from(home);
        assert!(DaoSettings::config_dir().starts_with(&home));
        let pair = || [0, 1].map(|_| std::net::TcpListener::bind("127.0.0.1:0").unwrap());
        let old = pair();
        let next = pair();
        let [http, https] = old.each_ref().map(|s| s.local_addr().unwrap().port());
        let [new_http, new_https] = next.each_ref().map(|s| s.local_addr().unwrap().port());
        let initial = DaoSettings {
            network_mode: NetworkMode::Proxy,
            http_port: Some(http),
            https_port: Some(https),
            ssl_proxying_enabled: false,
            storage_enabled: false,
            ..Default::default()
        };
        let (tx, _rx) = broadcast::channel(8);
        let service = Service::new(NetworkMode::Proxy, tx.clone(), broadcast::channel(16).0);
        let dropped = service.dropped_traffic();
        let state = AppState::new(
            TrafficStore::new_in(&home, false, false),
            service,
            initial.clone(),
            tx,
            SystemProxyManager::new(),
        );
        drop(old);
        state.service.lock().await.connect(&initial).await.unwrap();
        let saved = patch_settings(&state, |s| {
            s.http_port = Some(new_http);
            s.https_port = Some(new_https);
            Ok(())
        })
        .await
        .unwrap();
        assert!(saved.restart_required);
        dropped.record(7);
        assert!(
            set_network_mode(&state, NetworkMode::Capture)
                .await
                .is_err()
        );
        let settings = DaoSettings::load_from_file();
        assert_eq!(settings.network_mode, NetworkMode::Proxy);
        assert_eq!(
            (settings.http_port, settings.https_port),
            (Some(new_http), Some(new_https))
        );
        let mut owner = state.service.lock().await;
        assert_listeners([http, https], true);
        assert_eq!(owner.running_proxy_ports(), Some((http, https)));
        assert_eq!(dropped.count(), 7);
        owner.disconnect().await;
        assert_eq!(owner.running_proxy_ports(), None);
        assert_listeners([http, https], false);
        assert!(owner.connect(&settings).await.is_err());
        assert!(matches!(owner.status(), ServiceStatus::Failed(_)));
        assert_eq!(owner.running_proxy_ports(), None);
        assert_eq!(dropped.count(), 0);
        drop(next);
        owner.connect(&settings).await.unwrap();
        assert_listeners([new_http, new_https], true);
        assert_eq!(owner.running_proxy_ports(), Some((new_http, new_https)));
        dropped.record(3);
        owner.disconnect().await;
        assert_listeners([new_http, new_https], false);
        drop(owner);
        set_network_mode(&state, NetworkMode::Capture)
            .await
            .unwrap();
        assert_eq!(state.service.lock().await.mode(), NetworkMode::Capture);
        assert_eq!(
            DaoSettings::load_from_file().network_mode,
            NetworkMode::Capture
        );
        assert_eq!(dropped.count(), 0);
        std::fs::write(home.join("passed"), []).unwrap();
    }

    #[test]
    fn dropped_traffic_telemetry_accumulates_and_resets() {
        let telemetry = DroppedTrafficTelemetry::new();
        let mut receiver = telemetry.subscribe();

        assert_eq!(telemetry.record(2), 2);
        assert_eq!(telemetry.record(3), 5);
        assert_eq!(receiver.try_recv().expect("first update").count, 2);
        assert_eq!(receiver.try_recv().expect("second update").count, 5);

        telemetry.reset();
        assert_eq!(receiver.try_recv().expect("reset update").count, 0);
    }
}

#[cfg(all(unix, test))]
mod ssl_test;
