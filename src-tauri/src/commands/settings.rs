use crate::settings::DaoSettings;
use crate::settings::NetworkMode;
use crate::state::AppState;
use tauri::State;
use tracing::{debug, info, warn};

#[derive(Debug, Clone, serde::Serialize)]
pub struct SettingsUpdateResult {
    pub restart_required: bool,
}

#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> Result<DaoSettings, String> {
    debug!(target: "qianlier_ipc", command = "get_settings", "ipc.command.start");
    let s = state.settings.lock().await;
    Ok(s.clone())
}

#[tauri::command]
pub async fn update_settings(
    state: State<'_, AppState>,
    new_settings: DaoSettings,
) -> Result<SettingsUpdateResult, String> {
    let full_persistence = new_settings.full_persistence;
    let body_spill = new_settings.body_spill_enabled;
    let saved_settings = new_settings.clone();
    info!(
        target: "qianlier_ipc",
        command = "update_settings",
        mode = %new_settings.network_mode,
        full_persistence = new_settings.full_persistence,
        storage_enabled = new_settings.storage_enabled,
        ssl_proxying_enabled = new_settings.ssl_proxying_enabled,
        capture_body = new_settings.capture_body,
        "ipc.command.start"
    );

    {
        let mut settings = state.settings.lock().await;
        *settings = new_settings;
        settings.save_to_file();
    }

    let mut traffic_store = state.traffic_store.lock().await;
    traffic_store.set_full_persistence(full_persistence);
    traffic_store.set_body_spill(body_spill);
    drop(traffic_store);

    let restart_required = state
        .service
        .lock()
        .await
        .proxy_restart_required(&saved_settings);
    info!(
        target: "qianlier_ipc",
        command = "update_settings",
        restart_required = restart_required,
        "ipc.command.complete"
    );
    Ok(SettingsUpdateResult { restart_required })
}

#[tauri::command]
pub async fn set_network_mode(state: State<'_, AppState>, mode: NetworkMode) -> Result<(), String> {
    info!(
        target: "qianlier_ipc",
        command = "set_network_mode",
        mode = %mode,
        "ipc.command.start"
    );
    let service_mode = mode;
    state
        .service
        .lock()
        .await
        .set_mode(service_mode)
        .map_err(|e| {
            warn!(target: "qianlier_ipc", command = "set_network_mode", error = %e, "ipc.command.failed");
            e.to_string()
        })?;

    let mut settings = state.settings.lock().await;
    settings.network_mode = mode;
    settings.save_to_file();
    Ok(())
}
