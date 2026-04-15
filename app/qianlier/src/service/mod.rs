use std::sync::Arc;

use gpui::{App, Global};
use settings::DaoSettings;
use tracing::{error, info};

use crate::service::{core::CoreService, device::DeviceInfo, proxy::ProxyService};

pub mod capture_context;
pub mod capture_source;
pub mod core;
pub mod device;
pub mod proxy;

#[derive(Debug, Clone)]
pub enum Message {
    Init,
    Connect(String),
    Disconnect,
    Refresh,
}

pub struct Service {
    pub is_active: bool,
    service: Arc<CoreService>,
}

impl Global for Service {}

impl Service {
    pub fn init(cx: &mut App) {
        let core = CoreService::init();
        let service = Self {
            is_active: false,
            service: core,
        };
        cx.set_global::<Service>(service);
    }

    pub fn global(cx: &App) -> &Self {
        cx.global::<Self>()
    }

    pub fn global_mut(cx: &mut App) -> &mut Self {
        cx.global_mut::<Self>()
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

    /// Start both the proxy service and the capture service.
    /// Reads proxy configuration from `DaoSettings` via `ProxyService`.
    ///
    /// This is a static method to avoid double-borrow issues: we need
    /// mutable access to both `Service` and `ProxyService` globals.
    pub fn connect(cx: &mut App) {
        let is_active = Service::global(cx).is_active;
        if is_active {
            info!("Service is already active, skipping connect");
            return;
        }

        // Read settings before taking any mutable global borrows
        let settings = DaoSettings::global(cx).clone();

        // Start proxy with the pre-read settings
        ProxyService::global_mut(cx).start(&settings);

        // Now update Service state and start capture
        let this = Service::global_mut(cx);
        this.is_active = true;

        if let Err(err) = this.service.connect() {
            error!("Failed to connect capture service: {}", err);
        }

        info!("Service connected");
    }

    /// Stop both the proxy service and the capture service.
    pub fn disconnect(cx: &mut App) {
        let is_active = Service::global(cx).is_active;
        if !is_active {
            return;
        }

        ProxyService::global_mut(cx).stop();

        let this = Service::global_mut(cx);
        this.is_active = false;
        this.service.disconnect();

        info!("Service disconnected");
    }
}
