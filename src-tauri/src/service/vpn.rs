use std::{collections::HashMap, sync::Mutex};

use anyhow::Result;
use tokio::sync::broadcast;
use tracing::{debug, info};

use crate::model::traffic::NetworkMode;
use crate::model::traffic::TrafficRecord;
use crate::service::{
    agent::NetAgent,
    device::{DeviceEvent, DeviceInfo, VpnDevice},
    filter::FilterConfig,
};

pub(crate) struct VpnService {
    running: bool,
    traffic_tx: broadcast::Sender<TrafficRecord>,
    device_cache: Mutex<HashMap<String, DeviceInfo>>,
    device_tx: broadcast::Sender<DeviceEvent>,
    target_device: Mutex<Option<DeviceInfo>>,
}

impl VpnService {
    pub fn new() -> Self {
        let (traffic_tx, _) = broadcast::channel(256);
        let (device_tx, _) = broadcast::channel(64);

        Self {
            running: false,
            traffic_tx,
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
                if let Err(err) = self.device_tx.send(DeviceEvent::Added(dev.clone())) {
                    debug!("No VPN device observers available for add event: {}", err);
                }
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
                if let Err(err) = self.device_tx.send(DeviceEvent::Removed(dev.clone())) {
                    debug!("No VPN device observers available for remove event: {}", err);
                }
            }
            cache.clear();
        }
    }

    fn is_running(&self) -> bool {
        self.running
    }

    fn subscribe(&self) -> broadcast::Receiver<TrafficRecord> {
        self.traffic_tx.subscribe()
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

pub fn factory_vpn() -> Box<dyn NetAgent> {
    Box::new(VpnService::new())
}
