use std::{collections::HashMap, sync::Mutex};

use anyhow::Result;
use settings::NetworkMode;
use tokio::sync::{
    broadcast,
    mpsc::{self, Receiver},
};
use tracing::info;

use crate::{
    define_agent,
    service::{
        agent::NetAgent,
        device::{DeviceEvent, DeviceInfo, VpnDevice},
        filter::FilterConfig,
        traffic::TrafficRecord,
    },
};

pub(crate) struct VpnService {
    running: bool,
    traffic_rx: Receiver<TrafficRecord>,
    _traffic_tx: mpsc::Sender<TrafficRecord>,
    device_cache: Mutex<HashMap<String, DeviceInfo>>,
    device_tx: broadcast::Sender<DeviceEvent>,
    target_device: Mutex<Option<DeviceInfo>>,
}

impl VpnService {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel(256);
        let (device_tx, _) = broadcast::channel(64);

        Self {
            running: false,
            traffic_rx: rx,
            _traffic_tx: tx,
            device_cache: Mutex::new(HashMap::new()),
            device_tx,
            target_device: Mutex::new(None),
        }
    }
}

fn vpn_key(dev: &DeviceInfo) -> String {
    match dev {
        DeviceInfo::Vpn(d) => d.server_addr.clone(),
        _ => String::new(),
    }
}

impl NetAgent for VpnService {
    fn start(&mut self) -> Result<()> {
        if self.running {
            return Ok(());
        }
        self.running = true;

        let devices = vec![DeviceInfo::Vpn(VpnDevice {
            server_addr: "VPN Server".into(),
            device_name: "vpn".into(),
        })];

        if let Ok(mut cache) = self.device_cache.lock() {
            for dev in &devices {
                let key = vpn_key(dev);
                let _ = self.device_tx.send(DeviceEvent::Added(dev.clone()));
                cache.insert(key, dev.clone());
            }
        }

        info!("VPN mode is not yet fully implemented - running in placeholder mode");
        Ok(())
    }

    fn stop(&mut self) {
        self.running = false;

        if let Ok(mut cache) = self.device_cache.lock() {
            for dev in cache.values() {
                let _ = self.device_tx.send(DeviceEvent::Removed(dev.clone()));
            }
            cache.clear();
        }
    }

    fn is_running(&self) -> bool {
        self.running
    }

    fn subscribe(&self) -> Receiver<TrafficRecord> {
        mpsc::channel(256).1
    }

    fn set_filter(&mut self, _filter: FilterConfig) {}

    fn network_mode(&self) -> NetworkMode {
        NetworkMode::Vpn
    }

    fn name(&self) -> &'static str {
        "VPN"
    }

    fn all_devices(&self) -> Vec<DeviceInfo> {
        let Ok(cache) = self.device_cache.lock() else {
            return Vec::new();
        };
        cache.values().cloned().collect()
    }

    fn set_target_device(&mut self, device: Option<DeviceInfo>) {
        if let Ok(mut target) = self.target_device.lock() {
            *target = device;
        }
    }

    fn observe_devices(&self) -> broadcast::Receiver<DeviceEvent> {
        self.device_tx.subscribe()
    }
}

fn factory_vpn(_dao: Option<&settings::DaoSettings>) -> Box<dyn NetAgent> {
    Box::new(VpnService::new())
}

define_agent!(mode: settings::NetworkMode::Vpn, factory: factory_vpn);
