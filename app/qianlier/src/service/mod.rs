use std::collections::HashMap;

use gpui::{App, Global};
use settings::DaoSettings;
use tokio::sync::broadcast;
use tracing::{debug, error, info};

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

pub struct Service {
    pub is_active: bool,
    current_mode: NetworkMode,
    agents: HashMap<NetworkMode, Box<dyn NetAgent>>,
    factories: HashMap<NetworkMode, AgentFactory>,
    device_tx: broadcast::Sender<DeviceEvent>,
    traffic_tx: broadcast::Sender<TrafficRecord>,
    filter_config: FilterConfig,
    rt: tokio::runtime::Runtime,
}

impl Global for Service {}

impl Service {
    pub fn init(cx: &mut App) {
        let (device_tx, _) = broadcast::channel(64);
        let (traffic_tx, _) = broadcast::channel(64);

        let rt =
            tokio::runtime::Runtime::new().expect("failed to create device bridge tokio runtime");

        let mut service = Self {
            is_active: false,
            current_mode: DaoSettings::global(cx).network_mode,
            agents: HashMap::new(),
            factories: HashMap::new(),
            device_tx,
            traffic_tx,
            filter_config: FilterConfig::default(),
            rt: rt,
        };

        for entry in inventory::iter::<AgentEntry> {
            service.register_factory(entry.mode, entry.factory);
        }

        cx.set_global::<Service>(service);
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

    fn require_agent(&mut self, dao: &DaoSettings) -> &mut dyn NetAgent {
        self.agents
            .entry(self.current_mode)
            .or_insert_with(|| {
                self.factories
                    .get(&self.current_mode)
                    .expect("missing factory for network mode")(Some(dao))
            })
            .as_mut()
    }

    pub fn set_target_device(&mut self, device: Option<DeviceInfo>) {
        if let Some(agent) = self.agents.get_mut(&self.current_mode) {
            agent.set_target_device(device);
        }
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
        info!("Connecting with network mode: {}", mode);

        service.connect_inner(&dao);
        service.is_active = true;
    }

    fn connect_inner(&mut self, dao: &DaoSettings) {
        let service_tx = self.device_tx.clone();
        let service_traffic_tx = self.traffic_tx.clone();
        let handle = self.rt.handle().clone();
        let handle2 = self.rt.handle().clone();

        let agent = self.require_agent(dao);

        let mut agent_rx = agent.observe_devices();
        std::thread::spawn(move || {
            handle.block_on(async move {
                while let Ok(event) = agent_rx.recv().await {
                    let _ = service_tx.send(event);
                }
            });
        });

        let mut agent_traffic_rx = agent.subscribe();
        std::thread::spawn(move || {
            handle2.block_on(async move {
                while let Some(record) = agent_traffic_rx.recv().await {
                    let _ = service_traffic_tx.send(record);
                }
            });
        });

        if let Err(err) = agent.start() {
            error!("Failed to start {} agent: {}", agent.name(), err);
        } else {
            info!("{} agent started", agent.name());
        }
    }

    pub fn disconnect(cx: &mut App) {
        if !Service::global(cx).is_active {
            return;
        }

        let service = Service::global_mut(cx);
        service.disconnect_inner();
        service.is_active = false;
    }

    fn disconnect_inner(&mut self) {
        let mode = self.current_mode;
        info!("Disconnecting from mode: {}", mode);

        if let Some(agent) = self.agents.get_mut(&mode) {
            agent.stop();
        }
    }

    pub fn is_running(&self) -> bool {
        self.agent().map(|a| a.is_running()).unwrap_or(false)
    }
}
