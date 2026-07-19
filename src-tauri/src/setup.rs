use tauri::{App, Emitter, Manager};
use tokio::sync::broadcast;
use tracing::info;

use crate::service::ServiceStatus;
use crate::service::tunnel::TunnelService;
use crate::settings::DaoSettings;
use crate::state::AppState;

struct StartupTrace {
    total_start: std::time::Instant,
    last_mark: std::time::Instant,
}

impl StartupTrace {
    fn new() -> Self {
        let now = std::time::Instant::now();
        Self {
            total_start: now,
            last_mark: now,
        }
    }

    fn mark(&mut self, stage: &str) {
        let now = std::time::Instant::now();
        let step_ms = now.duration_since(self.last_mark).as_millis();
        let total_ms = now.duration_since(self.total_start).as_millis();
        self.last_mark = now;
        tracing::info!(
            target: "qianlier_startup",
            stage,
            step_ms,
            total_ms,
            "startup.backend.{stage} step_ms={step_ms} total_ms={total_ms}"
        );
        eprintln!("startup.backend.{stage} step_ms={step_ms} total_ms={total_ms}");
    }
}

pub fn init_app(app: &mut App) -> Result<(), Box<dyn std::error::Error>> {
    let mut startup = StartupTrace::new();
    info!("Initializing Qianlier Tauri app...");

    // 1. 加载/初始化配置
    let dao_settings = DaoSettings::load_from_file();
    info!("Loaded DaoSettings: {:?}", dao_settings.network_mode);
    startup.mark("settings_loaded");

    // 2. 初始化 TrafficStore
    let mut traffic_store =
        crate::model::traffic::TrafficStore::new_with_persistence(dao_settings.full_persistence);
    #[cfg(debug_assertions)]
    if traffic_store.len() == 0 {
        traffic_store.load_mock_data();
    }
    startup.mark("traffic_store_ready");

    // 3. 创建通道
    let (traffic_tx, _traffic_rx) =
        broadcast::channel::<crate::model::traffic::TrafficRecord>(1024);
    let (status_tx, _status_rx) = broadcast::channel::<ServiceStatus>(64);
    startup.mark("channels_ready");

    // 4. 初始化 Service (with channels)
    let network_mode = dao_settings.network_mode;
    let service = crate::service::Service::new(network_mode, traffic_tx.clone(), status_tx.clone());
    let dropped_traffic = service.dropped_traffic();
    let mut breakpoint_rx = service.subscribe_breakpoints();
    startup.mark("service_ready");

    // 5. 初始化 Tunnel 网关服务
    let tunnel_config = crate::service::tunnel::TunnelConfig {
        bind_policy: crate::service::tunnel::BindPolicy {
            host: "0.0.0.0".to_string(),
            port: 9843,
        },
        cert_path: None, // P0: self-signed dev cert
        key_path: None,
    };
    let tunnel_service = std::sync::Arc::new(TunnelService::new(
        tunnel_config.clone(),
        traffic_tx.clone(),
    ));
    let session_manager = tunnel_service.session_manager();

    #[cfg(debug_assertions)]
    session_manager.authorize_device(
        tunnel_core::types::DeviceId("android-dev".to_string()),
        "Android Demo".to_string(),
    );

    // NOTE: Gateway no longer auto-starts. User enables via UI.
    startup.mark("tunnel_ready");

    // 6. 创建 AppState
    let system_proxy = crate::service::system_proxy::SystemProxyManager::new();
    startup.mark("system_proxy_manager_ready");
    let app_state = AppState::new(
        traffic_store,
        service,
        dao_settings,
        traffic_tx.clone(),
        system_proxy,
    );
    let traffic_store = app_state.traffic_store.clone();
    let system_proxy_for_recovery = app_state.system_proxy.clone();

    // 7. 注册全局状态
    app.manage(app_state);
    app.manage(session_manager);
    app.manage(tunnel_service);
    startup.mark("app_state_managed");

    if let Err(error) = std::thread::Builder::new()
        .name("qianlier-system-proxy-recovery".to_string())
        .spawn(move || match system_proxy_for_recovery.lock() {
            Ok(mut manager) => {
                let recovery_start = std::time::Instant::now();
                if let Err(error) = manager.recover_after_unclean_exit() {
                    tracing::warn!(
                        "Failed to recover system proxy from an unclean exit: {}",
                        error
                    );
                }
                let elapsed_ms = recovery_start.elapsed().as_millis();
                tracing::info!(
                    target: "qianlier_startup",
                    elapsed_ms,
                    "startup.backend.system_proxy_recovery_complete step_ms={elapsed_ms}"
                );
                eprintln!("startup.backend.system_proxy_recovery_complete step_ms={elapsed_ms}");
            }
            Err(error) => tracing::warn!("Failed to lock system proxy for recovery: {}", error),
        })
    {
        tracing::warn!("Failed to spawn system proxy recovery thread: {}", error);
    }
    startup.mark("system_proxy_recovery_spawned");

    // 8. 启动 Tauri → 前端 事件中继 (使用 tauri::async_runtime 而非 tokio::spawn)
    let app_handle = app.handle().clone();
    let dropped_from_traffic_relay = dropped_traffic.clone();
    let mut traffic_rx = traffic_tx.subscribe();
    tauri::async_runtime::spawn(async move {
        loop {
            match traffic_rx.recv().await {
                Ok(record) => {
                    traffic_store
                        .lock()
                        .await
                        .add_traffic_record(record.clone());
                    if let Err(e) = app_handle.emit("traffic-record", record) {
                        tracing::debug!("Emit traffic-record failed (no listeners): {}", e);
                    }
                }
                Err(broadcast::error::RecvError::Lagged(n)) => {
                    dropped_from_traffic_relay.record(n);
                    tracing::warn!("Tauri event relay lagged by {} records", n);
                }
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });
    startup.mark("traffic_relay_spawned");

    let breakpoint_app_handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        loop {
            match breakpoint_rx.recv().await {
                Ok(hit) => {
                    if let Err(error) = breakpoint_app_handle.emit("breakpoint-hit", hit) {
                        tracing::debug!("Emit breakpoint-hit failed: {}", error);
                    }
                }
                Err(broadcast::error::RecvError::Lagged(count)) => {
                    tracing::warn!("Breakpoint event relay lagged by {} hits", count);
                }
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });
    startup.mark("breakpoint_relay_spawned");

    let mut dropped_rx = dropped_traffic.subscribe();
    let dropped_app_handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        loop {
            match dropped_rx.recv().await {
                Ok(update) => {
                    if let Err(error) = dropped_app_handle.emit("traffic-dropped", update) {
                        tracing::debug!("Emit traffic-dropped failed: {}", error);
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });
    startup.mark("dropped_relay_spawned");

    // Status relay
    let mut status_rx = status_tx.subscribe();
    let app_handle2 = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        loop {
            match status_rx.recv().await {
                Ok(status) => {
                    app_handle2.emit("service-status-changed", status).ok();
                }
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
    });
    startup.mark("status_relay_spawned");

    info!("Qianlier Tauri app initialized successfully");
    startup.mark("init_app_complete");
    Ok(())
}
