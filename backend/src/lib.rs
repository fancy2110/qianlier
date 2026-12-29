//! Shared inspector runtime. Call from a Tokio runtime, with one owner per process.
pub mod commands;
pub mod logging;
pub mod model;
pub mod service;
pub mod settings;
pub mod state;

use model::traffic::TrafficStore;
use service::{
    Service,
    system_proxy::SystemProxyManager,
    tunnel::{BindPolicy, TunnelConfig, TunnelService},
};
use state::AppState;
use std::sync::Arc;
use tokio::sync::broadcast;

pub struct Backend {
    pub state: AppState,
    pub gateway: Arc<TunnelService>,
    notify: tokio::sync::watch::Sender<u64>,
    pub revision: tokio::sync::watch::Receiver<u64>,
}
impl Backend {
    pub fn open() -> Self {
        let settings = settings::DaoSettings::load_from_file();
        Self::start(settings, true)
    }
    /// Isolated, memory-only fixture viewer. Does not recover system proxies,
    /// load saved sessions or write fixtures to the user's disk cache.
    #[cfg(feature = "test-support")]
    pub fn for_ui_tests() -> Self {
        Self::for_ui_tests_with_device_data_dir_inner(None)
    }

    /// UI fixture with device persistence rooted in a caller-owned test directory.
    #[cfg(feature = "test-support")]
    pub fn for_ui_tests_with_device_data_dir(data_dir: std::path::PathBuf) -> Self {
        Self::for_ui_tests_with_device_data_dir_inner(Some(data_dir))
    }

    #[cfg(feature = "test-support")]
    fn for_ui_tests_with_device_data_dir_inner(
        device_data_dir: Option<std::path::PathBuf>,
    ) -> Self {
        Self::start_with_system_proxy(
            settings::DaoSettings {
                body_spill_enabled: false,
                ..Default::default()
            },
            false,
            SystemProxyManager::for_ui_tests(),
            true,
            device_data_dir,
        )
    }
    fn start(settings: settings::DaoSettings, recover: bool) -> Self {
        Self::start_with_system_proxy(settings, recover, SystemProxyManager::new(), false, None)
    }
    fn start_with_system_proxy(
        settings: settings::DaoSettings,
        recover: bool,
        system_proxy: SystemProxyManager,
        ui_fixture: bool,
        device_data_dir: Option<std::path::PathBuf>,
    ) -> Self {
        #[cfg(feature = "test-support")]
        let store = if ui_fixture {
            TrafficStore::for_ui_tests()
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
                Some(data_dir) => {
                    TunnelService::for_ui_tests_with_data_dir(tunnel_config, tx.clone(), data_dir)
                }
                None => TunnelService::for_ui_tests(tunnel_config, tx.clone()),
            }
        } else {
            TunnelService::new(tunnel_config, tx.clone())
        });
        #[cfg(not(feature = "test-support"))]
        let _ = device_data_dir;
        #[cfg(not(feature = "test-support"))]
        let gateway = Arc::new(TunnelService::new(tunnel_config, tx.clone()));
        service.set_tunnel_service(gateway.clone());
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
                    Ok(record) => {
                        store.lock().await.add_traffic_record(record);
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
        }
    }
    /// Clear shared traffic and invalidate every attached inspector.
    pub async fn clear_traffic(&self) -> Result<(), String> {
        commands::traffic::clear_traffic(&self.state).await?;
        self.notify_traffic_changed();
        Ok(())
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
