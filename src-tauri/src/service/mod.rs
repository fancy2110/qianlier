use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use tracing::{debug, error, info};

use crate::model::traffic::NetworkMode;
use crate::model::traffic::TrafficRecord;
use crate::service::agent::NetAgent;
use crate::service::pcap::PcapStartOptions;

pub mod agent;
pub mod capture_context;
pub mod capture_source;
pub(crate) mod device;
pub(crate) mod pcap;
pub(crate) mod proxy;
pub(crate) mod system_proxy;
pub(crate) mod tunnel;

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
        let _ = self.tx.send(TrafficDropped { count });
        count
    }

    pub fn reset(&self) {
        self.count.store(0, Ordering::SeqCst);
        let _ = self.tx.send(TrafficDropped { count: 0 });
    }

    pub fn subscribe(&self) -> broadcast::Receiver<TrafficDropped> {
        self.tx.subscribe()
    }
}

pub struct Service {
    pub is_active: bool,
    pub last_error: Option<String>,
    status: ServiceStatus,
    current_mode: NetworkMode,
    traffic_tx: broadcast::Sender<TrafficRecord>,
    status_tx: broadcast::Sender<ServiceStatus>,
    breakpoint_tx: broadcast::Sender<::proxy::breakpoint::BreakpointHit>,
    dropped_traffic: DroppedTrafficTelemetry,
    agent: Option<Box<dyn NetAgent>>,
    relay_handle: Option<JoinHandle<()>>,
    pcap_options: Option<PcapStartOptions>,
    active_proxy_settings: Option<crate::settings::DaoSettings>,
}

impl Service {
    pub fn new(
        network_mode: NetworkMode,
        traffic_tx: broadcast::Sender<TrafficRecord>,
        status_tx: broadcast::Sender<ServiceStatus>,
    ) -> Self {
        let (breakpoint_tx, _) = broadcast::channel(64);
        Self {
            is_active: false,
            last_error: None,
            status: ServiceStatus::Idle,
            current_mode: network_mode,
            traffic_tx,
            status_tx,
            breakpoint_tx,
            dropped_traffic: DroppedTrafficTelemetry::new(),
            agent: None,
            relay_handle: None,
            pcap_options: None,
            active_proxy_settings: None,
        }
    }

    pub fn status(&self) -> &ServiceStatus {
        &self.status
    }

    pub fn dropped_traffic(&self) -> DroppedTrafficTelemetry {
        self.dropped_traffic.clone()
    }

    pub fn subscribe_breakpoints(&self) -> broadcast::Receiver<::proxy::breakpoint::BreakpointHit> {
        self.breakpoint_tx.subscribe()
    }

    pub fn proxy_storage(&self) -> Option<Arc<::proxy::TrafficStorage>> {
        self.agent
            .as_ref()
            .and_then(|agent| agent.traffic_storage())
    }

    fn publish_status(&self, status: ServiceStatus) {
        if let Err(err) = self.status_tx.send(status) {
            debug!("No service status subscribers available: {}", err);
        }
    }

    pub fn set_mode(&mut self, mode: NetworkMode) -> anyhow::Result<()> {
        if self.is_active {
            anyhow::bail!("Stop the active service before changing network mode");
        }
        self.current_mode = mode;
        self.dropped_traffic.reset();
        if mode != NetworkMode::Pcap {
            self.pcap_options = None;
        }
        Ok(())
    }

    pub(crate) fn configure_pcap(&mut self, options: PcapStartOptions) -> anyhow::Result<()> {
        if self.is_active {
            anyhow::bail!("Stop the active service before configuring PCAP capture");
        }
        self.pcap_options = Some(options);
        Ok(())
    }

    pub(crate) fn proxy_restart_required(&self, settings: &crate::settings::DaoSettings) -> bool {
        self.is_active
            && self.current_mode == NetworkMode::Proxy
            && self
                .active_proxy_settings
                .as_ref()
                .is_some_and(|active| active.proxy_runtime_fields_changed(settings))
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

    /// Start capture service. Called from IPC command handlers.
    pub fn connect(&mut self, settings: &crate::settings::DaoSettings) -> anyhow::Result<()> {
        if self.is_active {
            debug!("Service is already active");
            return Ok(());
        }

        self.last_error = None;
        self.dropped_traffic.reset();
        self.status = ServiceStatus::Starting;
        self.publish_status(ServiceStatus::Starting);
        info!("Connecting with network mode: {}", self.current_mode);

        // ── Create and start the agent ──
        let agent_result: anyhow::Result<Box<dyn NetAgent>> = match self.current_mode {
            NetworkMode::Proxy => {
                crate::service::proxy::ProxyLaunchConfig::try_from(settings).map(|config| {
                    crate::service::proxy::factory_proxy(config, self.breakpoint_tx.clone())
                })
            }
            NetworkMode::Pcap => self
                .pcap_options
                .take()
                .ok_or_else(|| anyhow::anyhow!("PCAP capture requires a selected device"))
                .map(crate::service::pcap::factory_pcap),
            NetworkMode::Vpn => Err(anyhow::anyhow!(
                "VPN is a read-only system tunnel monitor; packet capture is not implemented"
            )),
        };
        let mut agent = match agent_result {
            Ok(agent) => agent,
            Err(error) => {
                let message = format!("Failed to configure {} agent: {error}", self.current_mode);
                self.last_error = Some(message.clone());
                self.status = ServiceStatus::Failed(message.clone());
                self.publish_status(self.status.clone());
                return Err(anyhow::anyhow!(message));
            }
        };

        agent.start().map_err(|e| {
            let msg = format!("Failed to start {} agent: {}", agent.name(), e);
            error!("{}", msg);
            self.last_error = Some(msg.clone());
            self.status = ServiceStatus::Failed(msg.clone());
            self.publish_status(self.status.clone());
            anyhow::anyhow!(msg)
        })?;

        // ── Relay: agent's broadcast → AppState's broadcast → Tauri events ──
        let mut agent_rx = agent.subscribe();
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
                        count += 1;
                        if traffic_tx.send(record).is_err() {
                            debug!("{} traffic relay: no receivers", agent_name);
                            break;
                        }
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
            if let Err(err) = status_tx.send(ServiceStatus::Idle) {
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
        info!("Service connected successfully");
        Ok(())
    }

    pub fn disconnect(&mut self) {
        if !self.is_active {
            return;
        }

        self.status = ServiceStatus::Stopping;
        self.publish_status(ServiceStatus::Stopping);
        info!("Disconnecting from mode: {}", self.current_mode);

        // Abort relay task
        if let Some(handle) = self.relay_handle.take() {
            handle.abort();
        }

        // Stop agent
        if let Some(ref mut agent) = self.agent {
            agent.stop();
        }
        self.agent = None;
        self.active_proxy_settings = None;

        self.is_active = false;
        self.status = ServiceStatus::Idle;
        self.publish_status(ServiceStatus::Idle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vpn_connect_reports_unsupported_instead_of_running() {
        let (traffic_tx, _) = broadcast::channel(4);
        let (status_tx, mut status_rx) = broadcast::channel(4);
        let mut service = Service::new(NetworkMode::Vpn, traffic_tx, status_tx);

        let error = service
            .connect(&crate::settings::DaoSettings::default())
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
