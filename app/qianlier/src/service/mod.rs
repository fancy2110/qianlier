use std::sync::{Arc, Mutex};

use gpui::{App, Global};
use tracing::{debug, error};

use crate::service::{core::CoreService, device::DeviceInfo, proxy::ProxyService};

pub mod capture_context;
pub mod capture_source;
pub mod core;
pub mod device;
pub mod proxy;

#[derive(Debug, Clone)]
pub enum Message {
    Init,            //initialize command for system
    Connect(String), //connect to a device
    Disconnect,      //disconnect from a device
    Refresh,         //refresh the device list
}

pub struct Service {
    // Service fields
    pub is_active: bool,
    service: Arc<CoreService>,
}

impl Global for Service {}

impl Service {
    pub fn init(cx: &mut App) {
        let _core = CoreService::init();
        ProxyService::init(cx);
        let service = Self::new(_core);
        cx.set_global::<Service>(service);
    }

    pub fn global(cx: &App) -> &Self {
        cx.global::<Self>()
    }

    pub fn global_mut(cx: &mut App) -> &mut Self {
        cx.global_mut::<Self>()
    }

    // Service methods
    //
    fn new(service: Arc<CoreService>) -> Self {
        Self {
            is_active: false,
            service: service,
            // Initialize fields
        }
    }

    pub fn send(&self, message: Message) {
        // if let Err(err) = self.tx.send(message) {
        //     error!("Failed to send message: {}", err);
        // }
    }

    pub fn all_devices(&self) -> Vec<DeviceInfo> {
        let Ok(devices) = self.service.devices.lock() else {
            return Vec::new();
        };

        devices.as_slice().to_vec()
    }

    pub fn set_target_device(&mut self, device: Option<DeviceInfo>) {
        self.service.set_target_device(device);
    }

    /// Start the service.
    pub fn connect(&mut self) {
        self.is_active = true;
        if let Err(err) = self.service.connect() {
            error!("Failed to connect: {}", err);
        }
        debug!("connect to selected device")
    }

    pub fn disconnect(&mut self) {
        self.is_active = false;
        self.service.disconnect();
        debug!("disconnect from selected device")
    }
}
