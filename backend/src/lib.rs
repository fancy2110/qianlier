//! Shared inspector runtime. Call from a Tokio runtime, with one owner per process.
pub mod commands;
pub mod logging;
pub mod model;
pub mod service;
pub mod settings;
pub mod state;
#[cfg(feature = "test-support")]
pub mod ui_test_guard;

use model::traffic::TrafficStore;
use service::{
    Service,
    system_proxy::SystemProxyManager,
    tunnel::{BindPolicy, TunnelConfig, TunnelService},
};
use state::AppState;
use std::sync::Arc;
use tokio::sync::broadcast;
#[cfg(feature = "test-support")]
pub use tunnel_gateway::test_guard::TestDeviceDataDir;
#[cfg(feature = "test-support")]
pub use tunnel_gateway::test_guard::TestGatewayIo;

pub struct Backend {
    pub state: AppState,
    pub gateway: Arc<TunnelService>,
    notify: tokio::sync::watch::Sender<u64>,
    pub revision: tokio::sync::watch::Receiver<u64>,
    #[cfg(feature = "test-support")]
    listener_bind_guard: Option<proxy::ListenerBindGuard>,
    #[cfg(feature = "test-support")]
    fixture_context: Option<ui_test_guard::UiFixtureContext>,
}
impl Backend {
    #[cfg(feature = "test-support")]
    pub fn fixture_context(&self) -> Option<&ui_test_guard::UiFixtureContext> {
        self.fixture_context.as_ref()
    }

    #[cfg(feature = "test-support")]
    pub fn listener_bind_hits(&self) -> usize {
        self.listener_bind_guard
            .as_ref()
            .map_or(0, proxy::ListenerBindGuard::blocked_attempts)
    }

    pub fn open() -> Self {
        let settings = settings::DaoSettings::load_from_file();
        Self::start(settings, true)
    }
    /// Isolated, memory-only fixture viewer. Does not recover system proxies,
    /// load saved sessions or write fixtures to the user's disk cache.
    #[cfg(feature = "test-support")]
    pub fn for_ui_tests() -> Self {
        let context = ui_test_guard::UiFixtureContext::new();
        context.record_construction();
        Self::for_ui_tests_with_device_data_dir_inner(None, context, false)
    }

    /// UI fixture with persistence rooted in a directory owned by the test fixture.
    #[cfg(feature = "test-support")]
    pub fn for_ui_tests_with_device_data_dir(
        data_dir: tunnel_gateway::test_guard::TestDeviceDataDir,
    ) -> Self {
        let context = ui_test_guard::UiFixtureContext::with_test_device_directory(data_dir.clone());
        context.record_construction();
        Self::for_ui_tests_with_device_data_dir_inner(
            Some(data_dir.path().to_owned()),
            context,
            false,
        )
    }

    #[cfg(feature = "test-support")]
    pub fn for_ui_tests_with_memory_gateway(
        data_dir: tunnel_gateway::test_guard::TestDeviceDataDir,
        gateway: tunnel_gateway::test_guard::TestGatewayIo,
    ) -> Self {
        let context =
            ui_test_guard::UiFixtureContext::with_test_device_directory_and_memory_gateway(
                data_dir.clone(),
                gateway,
            );
        context.record_construction();
        Self::for_ui_tests_with_device_data_dir_inner(
            Some(data_dir.path().to_owned()),
            context,
            false,
        )
    }

    /// Fixture for tests that must exercise an isolated local proxy and an
    /// in-memory tunnel gateway. Non-loopback proxy listeners stay rejected.
    #[cfg(feature = "test-support")]
    pub fn for_ui_tests_with_loopback_proxy_and_memory_gateway(
        data_dir: tunnel_gateway::test_guard::TestDeviceDataDir,
        gateway: tunnel_gateway::test_guard::TestGatewayIo,
    ) -> Self {
        let context =
            ui_test_guard::UiFixtureContext::with_test_device_directory_and_memory_gateway(
                data_dir.clone(),
                gateway,
            );
        context.record_construction();
        Self::for_ui_tests_with_device_data_dir_inner(
            Some(data_dir.path().to_owned()),
            context,
            true,
        )
    }

    #[cfg(feature = "test-support")]
    fn for_ui_tests_with_device_data_dir_inner(
        device_data_dir: Option<std::path::PathBuf>,
        context: ui_test_guard::UiFixtureContext,
        loopback_proxy_for_tests: bool,
    ) -> Self {
        Self::start_with_system_proxy(
            settings::DaoSettings {
                body_spill_enabled: false,
                ..Default::default()
            },
            false,
            SystemProxyManager::for_ui_tests(context.clone()),
            true,
            device_data_dir,
            Some(context),
            loopback_proxy_for_tests,
        )
    }
    fn start(settings: settings::DaoSettings, recover: bool) -> Self {
        Self::start_with_system_proxy(
            settings,
            recover,
            SystemProxyManager::new(),
            false,
            None,
            #[cfg(feature = "test-support")]
            None,
            #[cfg(feature = "test-support")]
            false,
        )
    }
    fn start_with_system_proxy(
        settings: settings::DaoSettings,
        recover: bool,
        system_proxy: SystemProxyManager,
        ui_fixture: bool,
        device_data_dir: Option<std::path::PathBuf>,
        #[cfg(feature = "test-support")] fixture_context: Option<ui_test_guard::UiFixtureContext>,
        #[cfg(feature = "test-support")] loopback_proxy_for_tests: bool,
    ) -> Self {
        #[cfg(feature = "test-support")]
        let store = if ui_fixture {
            TrafficStore::for_ui_tests(
                fixture_context
                    .as_ref()
                    .expect("UI fixture must own a context")
                    .clone(),
            )
        } else {
            TrafficStore::new(settings.full_persistence, settings.body_spill_enabled)
        };
        #[cfg(not(feature = "test-support"))]
        let store = {
            let _ = ui_fixture;
            TrafficStore::new(settings.full_persistence, settings.body_spill_enabled)
        };
        let (tx, mut rx) = broadcast::channel(1024);
        let (status, _) = broadcast::channel(64);
        let mut service = Service::new(settings.network_mode, tx.clone(), status);
        #[cfg(feature = "test-support")]
        let listener_bind_guard = ui_fixture.then(|| {
            if loopback_proxy_for_tests {
                proxy::ListenerBindGuard::loopback_only()
            } else {
                proxy::ListenerBindGuard::blocking()
            }
        });
        #[cfg(feature = "test-support")]
        if let Some(guard) = listener_bind_guard.as_ref() {
            service.set_proxy_listener_bind_guard(guard.clone());
        }
        #[cfg(feature = "test-support")]
        if let Some(context) = fixture_context.as_ref() {
            service.set_ui_fixture_context(context.clone());
        }
        let dropped = service.dropped_traffic();
        // Only the production owner wires the historical LAN policy. A
        // fixture backend must stay loopback-only even on automatic start,
        // before any Devices form has supplied its own bind address.
        let bind_policy = if recover && !cfg!(test) {
            BindPolicy {
                host: "0.0.0.0".into(),
                port: 9843,
            }
        } else {
            BindPolicy::default()
        };
        let tunnel_config = TunnelConfig {
            bind_policy,
            cert_path: None,
            key_path: None,
        };
        #[cfg(feature = "test-support")]
        let gateway = Arc::new(if ui_fixture {
            match device_data_dir {
                Some(_) => TunnelService::for_ui_tests_with_data_dir(
                    tunnel_config,
                    tx.clone(),
                    fixture_context
                        .as_ref()
                        .expect("UI fixture context")
                        .test_device_directory()
                        .expect("explicit device fixture directory"),
                    fixture_context
                        .as_ref()
                        .expect("UI fixture context")
                        .device_io_guard(),
                ),
                None => TunnelService::for_ui_tests(
                    tunnel_config,
                    tx.clone(),
                    fixture_context
                        .as_ref()
                        .expect("UI fixture context")
                        .device_io_guard(),
                ),
            }
        } else {
            TunnelService::new(tunnel_config, tx.clone())
        });
        #[cfg(not(feature = "test-support"))]
        let _ = device_data_dir;
        #[cfg(not(feature = "test-support"))]
        let gateway = Arc::new(TunnelService::new(tunnel_config, tx.clone()));
        service.set_tunnel_service(gateway.clone());
        #[cfg(feature = "test-support")]
        let state = AppState::new_with_fixture_context(
            store,
            service,
            settings,
            tx,
            system_proxy,
            fixture_context.clone(),
        );
        #[cfg(not(feature = "test-support"))]
        let state = AppState::new(store, service, settings, tx, system_proxy);
        if recover {
            let manager = state.system_proxy.clone();
            tokio::task::spawn_blocking(move || {
                if let Err(error) = manager
                    .lock()
                    .map_err(|e| e.to_string())
                    .and_then(|mut m| m.recover_after_unclean_exit().map_err(|e| e.to_string()))
                {
                    tracing::error!("Proxy recovery failed: {error}");
                }
            });
        }
        let store = state.traffic_store.clone();
        let (notify, revision) = tokio::sync::watch::channel(0u64);
        let relay = notify.clone();
        tokio::spawn(async move {
            loop {
                match rx.recv().await {
                    Ok(publication) => {
                        store.lock().await.add_publication(publication);
                        relay.send_modify(|n| *n = n.wrapping_add(1));
                    }
                    Err(broadcast::error::RecvError::Lagged(n)) => {
                        dropped.record(n);
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        });
        Self {
            state,
            gateway,
            revision,
            notify,
            #[cfg(feature = "test-support")]
            listener_bind_guard,
            #[cfg(feature = "test-support")]
            fixture_context,
        }
    }
    /// Clear shared traffic and invalidate every attached inspector.
    pub async fn clear_traffic(&self) -> model::traffic::ClearResult {
        self.clear_with_scope(None).await
    }

    pub async fn clear_traffic_if_unchanged(
        &self,
        scope: model::traffic::ClearScope,
    ) -> model::traffic::ClearResult {
        self.clear_with_scope(Some(scope)).await
    }

    async fn clear_with_scope(
        &self,
        scope: Option<model::traffic::ClearScope>,
    ) -> model::traffic::ClearResult {
        let commit = commands::traffic::clear_traffic_with_scope(&self.state, scope).await?;
        self.notify_traffic_changed();
        Ok(commit)
    }
    /// Announce store mutations outside the live service relay, such as HAR imports.
    pub fn notify_traffic_changed(&self) {
        self.notify.send_modify(|n| *n = n.wrapping_add(1));
    }
    pub async fn shutdown(&self) -> Result<(), String> {
        tracing::info!("backend.shutdown.start");
        // Keep the same service -> manager lock order as enable_for_listener.
        // No enable may slip between restoration and listener shutdown.
        let mut service = self.state.service.lock().await;
        let restored = commands::system_proxy::disable_system_proxy(&self.state).await;
        service.disconnect().await;
        drop(service);
        self.gateway.stop().await;
        tracing::info!(restored = restored.is_ok(), "backend.shutdown.complete");
        restored
    }
}

#[cfg(test)]
mod tests {
    #[cfg(feature = "test-support")]
    #[test]
    fn fixture_contexts_are_independent_and_store_protection_is_instance_scoped() {
        let first = super::ui_test_guard::UiFixtureContext::new();
        let second = super::ui_test_guard::UiFixtureContext::new();
        let mut first_store = super::model::traffic::TrafficStore::for_ui_tests(first.clone());
        let second_store = super::model::traffic::TrafficStore::new_with_fixture_context(
            true,
            true,
            second.clone(),
        );

        first_store.set_full_persistence(true);
        first_store.set_body_spill(true);

        assert_eq!(
            first.counts().0[super::ui_test_guard::Boundary::TrafficWrite as usize],
            2
        );
        assert_eq!(
            second.counts().0[super::ui_test_guard::Boundary::TrafficRead as usize],
            1
        );
        assert_eq!(
            second.counts().0[super::ui_test_guard::Boundary::TrafficWrite as usize],
            0
        );
        assert_eq!(first_store.hot_records().len(), 0);
        assert_eq!(second_store.hot_records().len(), 0);
    }

    #[cfg(feature = "test-support")]
    #[tokio::test]
    async fn ui_fixture_gateway_blocks_before_bind_and_task_clone_keeps_counts() {
        use std::net::TcpListener;
        let owner = super::Backend::for_ui_tests();
        let context = owner.fixture_context().expect("fixture context").clone();
        let reservation = TcpListener::bind("127.0.0.1:0").expect("reserve local port");
        let port = reservation.local_addr().expect("read local port").port();
        drop(reservation);
        let gateway = owner.gateway.clone();

        let task = tokio::spawn(async move {
            gateway
                .start_with_policy(super::service::tunnel::BindPolicy {
                    host: "127.0.0.1".into(),
                    port,
                })
                .await
        });
        assert!(task.await.expect("gateway task join").is_err());
        assert_eq!(context.device_io_counts(), [0, 0, 1]);
        let listener =
            TcpListener::bind(("127.0.0.1", port)).expect("blocked gateway left OS port free");
        drop(listener);
        drop(owner);
        assert_eq!(context.device_io_counts(), [0, 0, 1]);
    }

    #[cfg(feature = "test-support")]
    #[test]
    fn ui_system_proxy_block_is_counted_on_own_fixture() {
        let first = super::ui_test_guard::UiFixtureContext::new();
        let second = super::ui_test_guard::UiFixtureContext::new();
        let mut manager =
            super::service::system_proxy::SystemProxyManager::for_ui_tests(first.clone());
        assert!(manager.enable("Wi-Fi", "127.0.0.1", 8080).is_err());
        assert_eq!(
            first.counts().0[super::ui_test_guard::Boundary::SystemProvider as usize],
            1
        );
        assert_eq!(
            second.counts().0[super::ui_test_guard::Boundary::SystemProvider as usize],
            0
        );
    }

    #[cfg(feature = "test-support")]
    #[tokio::test]
    async fn ui_backend_guard_reaches_its_proxy_listener() {
        let owner = super::Backend::for_ui_tests();
        let context = owner.fixture_context().expect("fixture context");
        let mut settings = owner.state.settings.lock().await.clone();
        settings.network_mode = super::settings::NetworkMode::Proxy;
        let mut service = owner.state.service.lock().await;
        service
            .set_mode(super::settings::NetworkMode::Proxy)
            .expect("idle UI fixture can select proxy mode");
        let result = service.connect(&settings).await;

        assert!(result.is_err(), "UI fixture proxy startup must be blocked");
        assert_eq!(owner.listener_bind_hits(), 1);
        assert_eq!(context.counts().0, [0; 10]);
    }

    #[tokio::test]
    async fn fixture_gateway_defaults_to_loopback_before_any_start() {
        let owner = super::Backend::start(
            super::settings::DaoSettings {
                body_spill_enabled: false,
                ..Default::default()
            },
            false,
        );
        let addr = owner.gateway.bind_policy().to_socket_addr().unwrap();
        assert!(addr.ip().is_loopback());
        assert_eq!(owner.gateway.state().as_str(), "idle");
    }
}
