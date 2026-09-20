use tauri::{App, Emitter, Manager};
use tokio::sync::broadcast;
use tracing::{debug, info, warn};

use crate::service::ServiceStatus;
use crate::service::tunnel::TunnelService;
use crate::settings::DaoSettings;
use crate::startup_trace::StartupTimeline;
use crate::state::AppState;

struct StartupTrace {
    total_start: std::time::Instant,
    last_mark: std::time::Instant,
    timeline: StartupTimeline,
}

impl StartupTrace {
    fn new(timeline: StartupTimeline) -> Self {
        let now = std::time::Instant::now();
        Self {
            total_start: now,
            last_mark: now,
            timeline,
        }
    }

    fn mark(&mut self, stage: &str) {
        let now = std::time::Instant::now();
        let step_ms = now.duration_since(self.last_mark).as_millis();
        let total_ms = now.duration_since(self.total_start).as_millis();
        self.last_mark = now;
        self.timeline.backend(stage, step_ms, total_ms);
    }
}

pub fn init_app(
    app: &mut App,
    timeline: StartupTimeline,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut startup = StartupTrace::new(timeline);
    info!(target: "qianlier_runtime", "app.init.start");

    // 1. 加载/初始化配置
    let dao_settings = DaoSettings::load_from_file();
    info!(
        target: "qianlier_runtime",
        mode = %dao_settings.network_mode,
        full_persistence = dao_settings.full_persistence,
        body_spill_enabled = dao_settings.body_spill_enabled,
        "settings.loaded"
    );
    startup.mark("settings_loaded");

    // 2. 初始化 TrafficStore。body_spill_enabled 打开冷热分层：超出热窗口的
    // 记录仅保留无 body 摘要，完整数据外溢本地 SQLite，详情按需读回。
    let mut traffic_store = crate::model::traffic::TrafficStore::new(
        dao_settings.full_persistence,
        dao_settings.body_spill_enabled,
    );
    #[cfg(debug_assertions)]
    if traffic_store.len() == 0 {
        traffic_store.load_mock_data();
    }
    info!(
        target: "qianlier_runtime",
        records = traffic_store.len(),
        full_persistence = dao_settings.full_persistence,
        "traffic_store.ready"
    );
    startup.mark("traffic_store_ready");

    // 3. 创建通道
    let (traffic_tx, _traffic_rx) =
        broadcast::channel::<crate::model::traffic::TrafficRecord>(1024);
    let (status_tx, _status_rx) = broadcast::channel::<ServiceStatus>(64);
    debug!(
        target: "qianlier_runtime",
        traffic_capacity = 1024,
        status_capacity = 64,
        "event_channels.ready"
    );
    startup.mark("channels_ready");

    // 4. 初始化 Service (with channels)
    let network_mode = dao_settings.network_mode;
    let mut service =
        crate::service::Service::new(network_mode, traffic_tx.clone(), status_tx.clone());
    let dropped_traffic = service.dropped_traffic();
    let mut breakpoint_rx = service.subscribe_breakpoints();
    let mut notice_rx = service.subscribe_notices();
    startup.mark("service_ready");

    // 5. 初始化 Tunnel 网关服务
    let tunnel_config = crate::service::tunnel::TunnelConfig {
        bind_policy: crate::service::tunnel::BindPolicy {
            host: "0.0.0.0".to_string(),
            port: 9843,
        },
        cert_path: None,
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

    // Wire tunnel service into service so proxy+tunnel start together
    service.set_tunnel_service(tunnel_service.clone());
    info!(target: "qianlier_service", "tunnel.wired_into_service");

    info!(
        target: "qianlier_tunnel",
        host = %tunnel_config.bind_policy.host,
        port = tunnel_config.bind_policy.port,
        "tunnel.gateway.configured"
    );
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
                    warn!(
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
                // Note: runs on a background thread after the window path;
                // logged directly because the StartupTrace stays on the main thread.
            }
            Err(error) => warn!("Failed to lock system proxy for recovery: {}", error),
        })
    {
        warn!("Failed to spawn system proxy recovery thread: {}", error);
    }
    startup.mark("system_proxy_recovery_spawned");

    // 8. 启动 Tauri → 前端 事件中继 (使用 tauri::async_runtime 而非 tokio::spawn)
    let app_handle = app.handle().clone();
    let dropped_from_traffic_relay = dropped_traffic.clone();
    let mut traffic_rx = traffic_tx.subscribe();
    tauri::async_runtime::spawn(async move {
        info!(target: "qianlier_runtime", "traffic_event_relay.started");
        let mut relayed = 0u64;
        loop {
            match traffic_rx.recv().await {
                Ok(record) => {
                    traffic_store
                        .lock()
                        .await
                        .add_traffic_record(record.clone());
                    relayed += 1;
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
        info!(
            target: "qianlier_runtime",
            records = relayed,
            "traffic_event_relay.stopped"
        );
    });
    startup.mark("traffic_relay_spawned");

    let breakpoint_app_handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        info!(target: "qianlier_runtime", "breakpoint_event_relay.started");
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
        info!(target: "qianlier_runtime", "breakpoint_event_relay.stopped");
    });
    startup.mark("breakpoint_relay_spawned");

    let notice_app_handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        info!(target: "qianlier_runtime", "proxy_notice_relay.started");
        loop {
            match notice_rx.recv().await {
                Ok(notice) => {
                    if let Err(error) = notice_app_handle.emit("proxy-notice", notice) {
                        debug!("Emit proxy-notice failed: {error}");
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
        info!(target: "qianlier_runtime", "proxy_notice_relay.stopped");
    });
    startup.mark("notice_relay_spawned");

    let mut dropped_rx = dropped_traffic.subscribe();
    let dropped_app_handle = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        info!(target: "qianlier_runtime", "traffic_dropped_relay.started");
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
        info!(target: "qianlier_runtime", "traffic_dropped_relay.stopped");
    });
    startup.mark("dropped_relay_spawned");

    // Status relay
    let mut status_rx = status_tx.subscribe();
    let app_handle2 = app.handle().clone();
    tauri::async_runtime::spawn(async move {
        info!(target: "qianlier_runtime", "service_status_relay.started");
        loop {
            match status_rx.recv().await {
                Ok(status) => {
                    if let Err(error) = app_handle2.emit("service-status-changed", status) {
                        debug!("Emit service-status-changed failed: {}", error);
                    }
                }
                Err(broadcast::error::RecvError::Lagged(_)) => {}
                Err(broadcast::error::RecvError::Closed) => break,
            }
        }
        info!(target: "qianlier_runtime", "service_status_relay.stopped");
    });
    startup.mark("status_relay_spawned");

    info!(target: "qianlier_runtime", "app.init.complete");
    startup.mark("init_app_complete");
    Ok(())
}
