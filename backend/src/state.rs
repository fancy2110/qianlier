use std::sync::Arc;
use tokio::sync::{Mutex, broadcast};

use crate::model::traffic::{TrafficPublication, TrafficStore};
use crate::service::Service;
use crate::settings::DaoSettings;

/// 全局应用状态 (替代原 GPUI Global)
pub struct AppState {
    pub traffic_store: Arc<Mutex<TrafficStore>>,
    pub service: Arc<Mutex<Service>>,
    pub settings: Arc<Mutex<DaoSettings>>,
    pub traffic_tx: broadcast::Sender<TrafficPublication>,
    pub system_proxy: Arc<std::sync::Mutex<crate::service::system_proxy::SystemProxyManager>>,
    #[cfg(feature = "test-support")]
    fixture_context: Option<crate::ui_test_guard::UiFixtureContext>,
}

impl AppState {
    pub fn new(
        traffic_store: TrafficStore,
        service: Service,
        settings: DaoSettings,
        traffic_tx: broadcast::Sender<TrafficPublication>,
        system_proxy: crate::service::system_proxy::SystemProxyManager,
    ) -> Self {
        #[cfg(feature = "test-support")]
        {
            Self::new_with_fixture_context(
                traffic_store,
                service,
                settings,
                traffic_tx,
                system_proxy,
                None,
            )
        }
        #[cfg(not(feature = "test-support"))]
        {
            Self::new_inner(traffic_store, service, settings, traffic_tx, system_proxy)
        }
    }

    #[cfg(feature = "test-support")]
    pub fn new_with_fixture_context(
        traffic_store: TrafficStore,
        service: Service,
        settings: DaoSettings,
        traffic_tx: broadcast::Sender<TrafficPublication>,
        system_proxy: crate::service::system_proxy::SystemProxyManager,
        fixture_context: Option<crate::ui_test_guard::UiFixtureContext>,
    ) -> Self {
        let mut state = Self::new_inner(traffic_store, service, settings, traffic_tx, system_proxy);
        state.fixture_context = fixture_context;
        state
    }

    fn new_inner(
        traffic_store: TrafficStore,
        service: Service,
        settings: DaoSettings,
        traffic_tx: broadcast::Sender<TrafficPublication>,
        system_proxy: crate::service::system_proxy::SystemProxyManager,
    ) -> Self {
        let publication_epoch = traffic_store.publication_epoch();
        let mut service = service;
        service.set_publication_epoch(publication_epoch);
        Self {
            traffic_store: Arc::new(Mutex::new(traffic_store)),
            service: Arc::new(Mutex::new(service)),
            settings: Arc::new(Mutex::new(settings)),
            traffic_tx,
            system_proxy: Arc::new(std::sync::Mutex::new(system_proxy)),
            #[cfg(feature = "test-support")]
            fixture_context: None,
        }
    }

    #[cfg(feature = "test-support")]
    pub fn fixture_context(&self) -> Option<&crate::ui_test_guard::UiFixtureContext> {
        self.fixture_context.as_ref()
    }
}
