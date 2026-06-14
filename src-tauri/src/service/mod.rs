use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use tokio::sync::broadcast;
use tokio::task::JoinHandle;
use tracing::{debug, error, info};

use crate::model::traffic::NetworkMode;
use crate::service::agent::NetAgent;
use crate::service::device::DeviceInfo;
use crate::service::filter::FilterConfig;
use crate::model::traffic::TrafficRecord;

pub mod agent;
pub mod capture_context;
pub mod capture_source;
pub(crate) mod device;
mod filter;
pub(crate) mod pcap;
pub(crate) mod proxy;
mod vpn;

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ServiceStatus {
    Idle,
    Starting,
    Running,
    Stopping,
    Failed(String),
}

/// Convert from settings NetworkMode to model NetworkMode
pub fn network_mode_from_settings(mode: &crate::settings::NetworkMode) -> NetworkMode {
    match mode {
        crate::settings::NetworkMode::Pcap => NetworkMode::Pcap,
        crate::settings::NetworkMode::Proxy => NetworkMode::Proxy,
        crate::settings::NetworkMode::Vpn => NetworkMode::Vpn,
    }
}

pub struct Service {
    pub is_active: bool,
    pub last_error: Option<String>,
    status: ServiceStatus,
    current_mode: NetworkMode,
    traffic_tx: broadcast::Sender<TrafficRecord>,
    status_tx: broadcast::Sender<ServiceStatus>,
    filter_config: FilterConfig,
    dropped_events: Arc<AtomicU64>,
    agent: Option<Box<dyn NetAgent>>,
    relay_handle: Option<JoinHandle<()>>,
}

impl Service {
    pub fn new(
        network_mode: NetworkMode,
        traffic_tx: broadcast::Sender<TrafficRecord>,
        status_tx: broadcast::Sender<ServiceStatus>,
    ) -> Self {
        Self {
            is_active: false,
            last_error: None,
            status: ServiceStatus::Idle,
            current_mode: network_mode,
            traffic_tx,
            status_tx,
            filter_config: FilterConfig::default(),
            dropped_events: Arc::new(AtomicU64::new(0)),
            agent: None,
            relay_handle: None,
        }
    }

    pub fn status(&self) -> &ServiceStatus {
        &self.status
    }

    pub fn current_mode(&self) -> NetworkMode {
        self.current_mode
    }

    pub fn dropped_events_count(&self) -> u64 {
        self.dropped_events.load(Ordering::SeqCst)
    }

    pub fn subscribe(&self) -> broadcast::Receiver<TrafficRecord> {
        self.traffic_tx.subscribe()
    }

    pub fn all_devices(&self) -> Vec<DeviceInfo> {
        self.agent.as_ref().map(|a| a.all_devices()).unwrap_or_default()
    }

    pub fn set_filter(&mut self, config: FilterConfig) {
        if let Some(ref mut agent) = self.agent {
            agent.set_filter(config.clone());
        }
        self.filter_config = config;
    }

    pub fn set_target_device(&mut self, device: Option<DeviceInfo>) {
        if let Some(ref mut agent) = self.agent {
            agent.set_target_device(device);
        }
    }

    pub fn is_running(&self) -> bool {
        matches!(self.status, ServiceStatus::Running)
    }

    /// Resume the currently paused breakpoint.
    pub fn respond_breakpoint(&self) {
        if let Some(ref agent) = self.agent {
            agent.respond_breakpoint();
        }
    }

    /// Start capture service. Called from IPC command handlers.
    pub fn connect(&mut self, settings: &crate::settings::DaoSettings) -> anyhow::Result<()> {
        if self.is_active {
            debug!("Service is already active");
            return Ok(());
        }

        self.last_error = None;
        self.status = ServiceStatus::Starting;
        self.status_tx.send(ServiceStatus::Starting).ok();
        info!("Connecting with network mode: {}", self.current_mode);

        // ── Create and start the agent ──
        let mut agent: Box<dyn NetAgent> = match self.current_mode {
            NetworkMode::Proxy => {
                let config = ::proxy::ProxyConfig::builder()
                    .http_port(settings.http_port.unwrap_or(8080))
                    .https_port(settings.https_port.unwrap_or(8443))
                    .keepalive(settings.keepalive)
                    .sni_consistency(settings.sni_consistency)
                    .max_clients(settings.max_clients)
                    .max_concurrent_streams(settings.max_concurrent_streams)
                    .capture_body(settings.capture_body)
                    .max_body_capture_size(settings.max_body_capture_size)
                    .build();
                crate::service::proxy::factory_proxy(config)
            }
            NetworkMode::Pcap => {
                crate::service::pcap::factory_pcap()
            }
            NetworkMode::Vpn => {
                // Vpn agent not yet implemented — use stub
                self.status = ServiceStatus::Running;
                self.is_active = true;
                self.status_tx.send(ServiceStatus::Running).ok();
                info!("{} mode active (stub)", self.current_mode);
                return Ok(());
            }
        };

        agent.start().map_err(|e| {
            let msg = format!("Failed to start {} agent: {}", agent.name(), e);
            error!("{}", msg);
            self.status = ServiceStatus::Failed(msg.clone());
            self.status_tx.send(self.status.clone());
            anyhow::anyhow!(msg)
        })?;

        // ── Relay: agent's broadcast → AppState's broadcast → Tauri events ──
        let mut agent_rx = agent.subscribe();
        let traffic_tx = self.traffic_tx.clone();
        let dropped = self.dropped_events.clone();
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
                        dropped.fetch_add(n, Ordering::SeqCst);
                        debug!("{} traffic relay lagged by {} records", agent_name, n);
                    }
                    Err(broadcast::error::RecvError::Closed) => {
                        info!("{} traffic relay: agent channel closed", agent_name);
                        break;
                    }
                }
            }
            info!("{} traffic relay stopped ({} records relayed)", agent_name, count);
            status_tx.send(ServiceStatus::Idle).ok();
        });

        self.relay_handle = Some(relay);
        self.agent = Some(agent);
        self.is_active = true;
        self.status = ServiceStatus::Running;
        self.status_tx.send(ServiceStatus::Running).ok();
        info!("Service connected successfully");
        Ok(())
    }

    pub fn disconnect(&mut self) {
        if !self.is_active {
            return;
        }

        self.status = ServiceStatus::Stopping;
        self.status_tx.send(ServiceStatus::Stopping).ok();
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

        self.is_active = false;
        self.status = ServiceStatus::Idle;
        self.status_tx.send(ServiceStatus::Idle).ok();
    }
}
