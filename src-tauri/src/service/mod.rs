use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use tokio::sync::broadcast;
use tracing::{debug, info};

use crate::model::traffic::NetworkMode;
use crate::service::device::DeviceInfo;
use crate::service::filter::FilterConfig;
use crate::service::traffic::TrafficRecord;

pub mod agent;
pub mod capture_context;
pub mod capture_source;
pub(crate) mod device;
mod filter;
pub(crate) mod pcap;
pub(crate) mod proxy;
mod traffic;
mod vpn;

#[derive(Debug, Clone, PartialEq, Eq)]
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
    filter_config: FilterConfig,
    dropped_events: Arc<AtomicU64>,
}

impl Service {
    pub fn new(network_mode: NetworkMode) -> Self {
        let (traffic_tx, _) = broadcast::channel(64);

        Self {
            is_active: false,
            last_error: None,
            status: ServiceStatus::Idle,
            current_mode: network_mode,
            traffic_tx,
            filter_config: FilterConfig::default(),
            dropped_events: Arc::new(AtomicU64::new(0)),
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
        Vec::new()
    }

    pub fn set_filter(&mut self, config: FilterConfig) {
        self.filter_config = config;
    }

    pub fn set_target_device(&mut self, _device: Option<DeviceInfo>) {
        // No-op in simplified service
    }

    pub fn is_running(&self) -> bool {
        matches!(self.status, ServiceStatus::Running)
    }

    /// Start capture service. Called from IPC command handlers.
    pub fn connect(&mut self) -> anyhow::Result<()> {
        if self.is_active {
            debug!("Service is already active");
            return Ok(());
        }

        self.last_error = None;
        self.status = ServiceStatus::Starting;
        info!("Connecting with network mode: {}", self.current_mode);

        self.is_active = true;
        self.status = ServiceStatus::Running;
        info!("Service connected successfully");
        Ok(())
    }

    pub fn disconnect(&mut self) {
        if !self.is_active {
            return;
        }

        self.status = ServiceStatus::Stopping;
        info!("Disconnecting from mode: {}", self.current_mode);

        self.is_active = false;
        self.status = ServiceStatus::Idle;
    }
}
