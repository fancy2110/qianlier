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
}

impl AppState {
    pub fn new(
        traffic_store: TrafficStore,
        service: Service,
        settings: DaoSettings,
    ) -> Self {
        let (traffic_tx, _) = broadcast::channel(1024);
        Self {
            traffic_store: Arc::new(Mutex::new(traffic_store)),
            service: Arc::new(Mutex::new(service)),
            settings: Arc::new(Mutex::new(settings)),
            traffic_tx,
        }
    }
}
