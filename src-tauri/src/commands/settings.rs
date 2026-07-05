use crate::settings::DaoSettings;
use crate::settings::NetworkMode;
use crate::state::AppState;
use tauri::State;

#[derive(Debug, Clone, serde::Serialize)]
pub struct SettingsUpdateResult {
    pub restart_required: bool,
}

#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> Result<DaoSettings, String> {
    let s = state.settings.lock().await;
    Ok(s.clone())
}

#[tauri::command]
pub async fn update_settings(
    state: State<'_, AppState>,
    new_settings: DaoSettings,
) -> Result<SettingsUpdateResult, String> {
    let full_persistence = new_settings.full_persistence;
    let saved_settings = new_settings.clone();

    {
        let mut settings = state.settings.lock().await;
        *settings = new_settings;
        settings.save_to_file();
    }

    let mut traffic_store = state.traffic_store.lock().await;
    traffic_store.set_full_persistence(full_persistence);
    drop(traffic_store);

    let restart_required = state
        .service
        .lock()
        .await
        .proxy_restart_required(&saved_settings);
    Ok(SettingsUpdateResult { restart_required })
}

#[tauri::command]
pub async fn set_network_mode(state: State<'_, AppState>, mode: NetworkMode) -> Result<(), String> {
    let service_mode = mode;
    state
        .service
        .lock()
        .await
        .set_mode(service_mode)
        .map_err(|e| e.to_string())?;

    let mut settings = state.settings.lock().await;
    settings.network_mode = mode;
    settings.save_to_file();
    Ok(())
}
