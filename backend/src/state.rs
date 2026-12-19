use std::sync::Arc;
use tokio::sync::{Mutex, broadcast};

use crate::model::traffic::{TrafficRecord, TrafficStore};
use crate::service::Service;
use crate::settings::DaoSettings;

/// 全局应用状态 (替代原 GPUI Global)
pub struct AppState {
    pub traffic_store: Arc<Mutex<TrafficStore>>,
    pub service: Arc<Mutex<Service>>,
    pub settings: Arc<Mutex<DaoSettings>>,
    pub traffic_tx: broadcast::Sender<TrafficRecord>,
    pub system_proxy: Arc<std::sync::Mutex<crate::service::system_proxy::SystemProxyManager>>,
}

impl AppState {
    pub fn new(
        traffic_store: TrafficStore,
        service: Service,
        settings: DaoSettings,
        traffic_tx: broadcast::Sender<TrafficRecord>,
        system_proxy: crate::service::system_proxy::SystemProxyManager,
    ) -> Self {
        Self {
            traffic_store: Arc::new(Mutex::new(traffic_store)),
            service: Arc::new(Mutex::new(service)),
            settings: Arc::new(Mutex::new(settings)),
            traffic_tx,
            system_proxy: Arc::new(std::sync::Mutex::new(system_proxy)),
        }
    }
}
