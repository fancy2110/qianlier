use std::sync::Arc;

use gpui::{App, Global};
use settings::DaoSettings;
use tracing::{debug, error, info};

use crate::service::{core::CoreService, device::DeviceInfo, proxy::ProxyService};

pub mod capture_context;
pub mod capture_source;
pub mod core;
pub mod device;
pub mod proxy;

pub const NETWORK_MODE_PCAP: &str = "pcap";
pub const NETWORK_MODE_PROXY: &str = "proxy";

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

    fn new(service: Arc<CoreService>) -> Self {
        Self {
            is_active: false,
            service,
        }
    }

    pub fn send(&self, _message: Message) {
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

    pub fn connect_global(cx: &mut App) {
        let mode = DaoSettings::global(cx).network_mode.clone();

        if Service::global(cx).is_active {
            debug!("Service is already active, disconnecting first");
            Self::disconnect_global(cx);
        }

        info!("Connecting with network mode: {}", mode);

        match mode.as_str() {
            NETWORK_MODE_PROXY => {
                let dao = DaoSettings::global(cx);
                let config = ::proxy::ProxyConfig::builder()
                    .http_port(dao.http_port.unwrap_or(8080))
                    .https_port(dao.https_port.unwrap_or(8443))
                    .keepalive(dao.keepalive)
                    .sni_consistency(dao.sni_consistency)
                    .max_clients(dao.max_clients)
                    .max_concurrent_streams(dao.max_concurrent_streams)
                    .capture_body(dao.capture_body)
                    .max_body_capture_size(dao.max_body_capture_size)
                    .build();

                let start_result = ProxyService::global_mut(cx).start(config);
                match start_result {
                    Ok(()) => {
                        Service::global_mut(cx).is_active = true;
                        debug!("Proxy service started");
                    }
                    Err(err) => {
                        error!("Failed to start proxy service: {}", err);
                    }
                }
            }
            _ => {
                let service = Service::global_mut(cx);
                service.is_active = true;
                if let Err(err) = service.service.connect() {
                    error!("Failed to connect pcap: {}", err);
                }
                debug!("Pcap capture started");
            }
        }
    }

    pub fn disconnect_global(cx: &mut App) {
        if !Service::global(cx).is_active {
            return;
        }

        let mode = DaoSettings::global(cx).network_mode.clone();
        info!("Disconnecting from mode: {}", mode);

        match mode.as_str() {
            NETWORK_MODE_PROXY => {
                ProxyService::global_mut(cx).stop();
            }
            _ => {
                let service = Service::global_mut(cx);
                service.service.disconnect();
            }
        }

        Service::global_mut(cx).is_active = false;
        debug!("Service disconnected");
    }
}
