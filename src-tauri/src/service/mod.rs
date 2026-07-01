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

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum ServiceStatus {
    Idle,
    Starting,
    Running,
    Stopping,
    Failed(String),
}

pub struct Service {
    pub is_active: bool,
    pub last_error: Option<String>,
    status: ServiceStatus,
    current_mode: NetworkMode,
    traffic_tx: broadcast::Sender<TrafficRecord>,
    status_tx: broadcast::Sender<ServiceStatus>,
    dropped_events: Arc<AtomicU64>,
    agent: Option<Box<dyn NetAgent>>,
    relay_handle: Option<JoinHandle<()>>,
    pcap_options: Option<PcapStartOptions>,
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
            dropped_events: Arc::new(AtomicU64::new(0)),
            agent: None,
            relay_handle: None,
            pcap_options: None,
        }
    }

    pub fn status(&self) -> &ServiceStatus {
        &self.status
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
        self.publish_status(ServiceStatus::Starting);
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
                crate::service::proxy::factory_proxy(config, settings.ssl_proxying_enabled)
            }
            NetworkMode::Pcap => {
                let options = self
                    .pcap_options
                    .take()
                    .ok_or_else(|| anyhow::anyhow!("PCAP capture requires a selected device"))?;
                crate::service::pcap::factory_pcap(options)
            }
            NetworkMode::Vpn => {
                let message =
                    "VPN is a read-only system tunnel monitor; packet capture is not implemented";
                self.status = ServiceStatus::Failed(message.to_string());
                self.publish_status(self.status.clone());
                anyhow::bail!(message);
            }
        };

        agent.start().map_err(|e| {
            let msg = format!("Failed to start {} agent: {}", agent.name(), e);
            error!("{}", msg);
            self.status = ServiceStatus::Failed(msg.clone());
            self.publish_status(self.status.clone());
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
}
