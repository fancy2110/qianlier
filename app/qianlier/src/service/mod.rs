use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use anyhow::anyhow;
use gpui::{App, Global};
use settings::DaoSettings;
use tokio::sync::broadcast;
use tracing::{debug, error, info, warn};

use crate::service::{
    agent::NetAgent,
    agent_registry::{AgentEntry, AgentFactory},
    device::{DeviceEvent, DeviceInfo},
    filter::FilterConfig,
    traffic::TrafficRecord,
};

pub mod agent;
pub(crate) mod agent_registry;
pub mod capture_context;
pub mod capture_source;
pub(crate) mod device;
mod filter;
pub(crate) mod pcap;
pub(crate) mod proxy;
mod traffic;
mod vpn;

pub use settings::NetworkMode;

#[derive(Debug, Clone, PartialEq, Eq)]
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
    agents: HashMap<NetworkMode, Box<dyn NetAgent>>,
    factories: HashMap<NetworkMode, AgentFactory>,
    device_tx: broadcast::Sender<DeviceEvent>,
    traffic_tx: broadcast::Sender<TrafficRecord>,
    filter_config: FilterConfig,
    dropped_events: Arc<AtomicU64>,
    relay_epoch: Arc<AtomicU64>,
}

impl Global for Service {}

impl Service {
    pub fn init(cx: &mut App) {
        let (device_tx, _) = broadcast::channel(64);
        let (traffic_tx, _) = broadcast::channel(64);

        let mut service = Self {
            is_active: false,
            last_error: None,
            status: ServiceStatus::Idle,
            current_mode: DaoSettings::global(cx).network_mode,
            agents: HashMap::new(),
            factories: HashMap::new(),
            device_tx,
            traffic_tx,
            filter_config: FilterConfig::default(),
            dropped_events: Arc::new(AtomicU64::new(0)),
            relay_epoch: Arc::new(AtomicU64::new(0)),
        };

        for entry in inventory::iter::<AgentEntry> {
            service.register_factory(entry.mode, entry.factory);
        }

        cx.set_global::<Service>(service);

        // A3: Subscribe to DaoSettings changes for runtime sync
        cx.observe_global::<DaoSettings>(|cx| {
            if !Service::global(cx).is_active {
                return;
            }
            let dao = DaoSettings::global(cx).clone();
            let service = Service::global_mut(cx);

            // Mode changes require restart. Port/config hot-reload policy is handled later by T14.
            let mode_changed = dao.network_mode != service.current_mode;

            if mode_changed {
                info!("Network mode changed, restarting agent");
                service.disconnect_inner();
                service.current_mode = dao.network_mode;
                service.last_error = None;
                service.status = ServiceStatus::Starting;
                match service.connect_inner(&dao) {
                    Ok(()) => {
                        service.is_active = true;
                        service.status = ServiceStatus::Running;
                        info!("Agent restarted for new settings");
                    }
                    Err(err) => {
                        let message = err.to_string();
                        service.last_error = Some(message.clone());
                        service.is_active = false;
                        service.status = ServiceStatus::Failed(message);
                        error!("Agent restart failed: {}", err);
                    }
                }
            } else {
                // Filter/other changes can be hot-applied
                if let Some(agent) = service.agents.get_mut(&service.current_mode) {
                    agent.set_filter(service.filter_config.clone());
                }
            }
        })
        .detach();
    }

    /// Registers a factory for creating agents for the given network mode.
    fn register_factory(&mut self, mode: NetworkMode, factory: AgentFactory) {
        self.factories.insert(mode, factory);
    }

    pub fn global(cx: &App) -> &Self {
        cx.global::<Self>()
    }

    pub fn global_mut(cx: &mut App) -> &mut Self {
        cx.global_mut::<Self>()
    }

    pub fn observe_devices(&self) -> broadcast::Receiver<DeviceEvent> {
        return self.device_tx.subscribe();
    }

    pub fn subscribe(&self) -> broadcast::Receiver<TrafficRecord> {
        return self.traffic_tx.subscribe();
    }

    pub fn all_devices(&self) -> Vec<DeviceInfo> {
        self.agent().map(|a| a.all_devices()).unwrap_or_default()
    }

    pub fn set_filter(&mut self, config: FilterConfig) {
        self.filter_config = config;
    }

    pub fn current_mode(&self) -> NetworkMode {
        self.current_mode
    }

    fn agent(&self) -> Option<&dyn NetAgent> {
        self.agents.get(&self.current_mode).map(|b| b.as_ref())
    }

    fn require_agent(&mut self, dao: &DaoSettings) -> anyhow::Result<&mut (dyn NetAgent + '_)> {
        let current_mode = self.current_mode;
        if !self.agents.contains_key(&current_mode) {
            let factory = self
                .factories
                .get(&current_mode)
                .copied()
                .ok_or_else(|| anyhow!("missing factory for network mode: {}", current_mode))?;
            self.agents.insert(current_mode, factory(Some(dao)));
        }

        match self.agents.get_mut(&current_mode) {
            Some(agent) => Ok(agent.as_mut()),
            None => Err(anyhow!(
                "agent unavailable for network mode: {}",
                current_mode
            )),
        }
    }

    pub fn set_target_device(&mut self, device: Option<DeviceInfo>) {
        if let Some(agent) = self.agents.get_mut(&self.current_mode) {
            agent.set_target_device(device);
        }
    }

    pub fn dropped_events_count(&self) -> u64 {
        self.dropped_events.load(Ordering::SeqCst)
    }

    pub fn status(&self) -> &ServiceStatus {
        &self.status
    }

    pub fn connect(cx: &mut App) {
        let mode = DaoSettings::global(cx).network_mode;

        if Service::global(cx).is_active {
            debug!("Service is already active, disconnecting first");
            Self::disconnect(cx);
        }

        let dao = DaoSettings::global(cx).clone();

        let service = Service::global_mut(cx);
        service.current_mode = mode;
        service.last_error = None;
        service.status = ServiceStatus::Starting;
        cx.notify(); // Show "Starting" immediately before blocking work
        info!("Connecting with network mode: {}", mode);

        match service.connect_inner(&dao) {
            Ok(()) => {
                service.is_active = true;
                service.status = ServiceStatus::Running;
                info!("Service connected successfully");
            }
            Err(err) => {
                let message = err.to_string();
                service.last_error = Some(message.clone());
                service.is_active = false;
                service.status = ServiceStatus::Failed(message);
                error!("Service connection failed: {}", err);
            }
        }
        cx.notify(); // Re-render with final status
    }

    fn connect_inner(&mut self, dao: &DaoSettings) -> anyhow::Result<()> {
        let device_tx = self.device_tx.clone();
        let traffic_tx = self.traffic_tx.clone();
        let dropped = self.dropped_events.clone();
        let relay_epoch = self.relay_epoch.clone();
        let epoch = self.relay_epoch.fetch_add(1, Ordering::SeqCst) + 1;
        let agent = self.require_agent(dao)?;

        let mut agent_rx = agent.observe_devices();
        let device_relay_epoch = relay_epoch.clone();
        std::thread::spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(err) => {
                    error!("Failed to create tokio runtime for device observer: {}", err);
                    return;
                }
            };

            runtime.block_on(async move {
                loop {
                    match agent_rx.recv().await {
                        Ok(event) => {
                            if device_relay_epoch.load(Ordering::SeqCst) != epoch {
                                break;
                            }
                            if let Err(err) = device_tx.send(event) {
                                debug!("Device relay has no receivers: {}", err);
                            }
                        }
                        Err(broadcast::error::RecvError::Lagged(count)) => {
                            warn!("Device receiver lagged by {} events", count);
                        }
                        Err(broadcast::error::RecvError::Closed) => {
                            debug!("Device agent channel closed");
                            break;
                        }
                    }
                }
            });
        });

        let mut agent_traffic_rx = agent.subscribe();
        let traffic_relay_epoch = relay_epoch.clone();
        std::thread::spawn(move || {
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(err) => {
                    error!("Failed to create tokio runtime for traffic relay: {}", err);
                    return;
                }
            };

            runtime.block_on(async move {
                loop {
                    match agent_traffic_rx.recv().await {
                        Ok(record) => {
                            if traffic_relay_epoch.load(Ordering::SeqCst) != epoch {
                                break;
                            }
                            if let Err(err) = traffic_tx.send(record) {
                                debug!("Traffic relay has no receivers: {}", err);
                            }
                        }
                        Err(broadcast::error::RecvError::Lagged(n)) => {
                            if traffic_relay_epoch.load(Ordering::SeqCst) != epoch {
                                break;
                            }
                            dropped.fetch_add(n as u64, Ordering::SeqCst);
                            warn!(
                                "Traffic receiver lagged by {} events (total dropped: {})",
                                n,
                                dropped.load(Ordering::SeqCst)
                            );
                        }
                        Err(broadcast::error::RecvError::Closed) => {
                            debug!("Traffic agent channel closed");
                            break;
                        }
                    }
                }
            });
        });

        agent.start().map_err(|err| {
            error!("Failed to start {} agent: {}", agent.name(), err);
            err
        })?;

        info!("{} agent started", agent.name());
        Ok(())
    }

    pub fn disconnect(cx: &mut App) {
        if !Service::global(cx).is_active {
            return;
        }

        let service = Service::global_mut(cx);
        service.status = ServiceStatus::Stopping;
        cx.notify();
        service.disconnect_inner();
        service.is_active = false;
        service.status = ServiceStatus::Idle;
        cx.notify();
    }

    fn disconnect_inner(&mut self) {
        let mode = self.current_mode;
        info!("Disconnecting from mode: {}", mode);
        self.relay_epoch.fetch_add(1, Ordering::SeqCst);

        if let Some(agent) = self.agents.get_mut(&mode) {
            agent.stop();
        }
    }

    pub fn is_running(&self) -> bool {
        matches!(self.status, ServiceStatus::Running)
            && self.agent().map(|a| a.is_running()).unwrap_or(false)
    }
}
