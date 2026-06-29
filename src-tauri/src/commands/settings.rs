use tauri::State;
use crate::state::AppState;
use crate::settings::DaoSettings;
use crate::settings::NetworkMode;

#[tauri::command]
pub async fn get_settings(state: State<'_, AppState>) -> Result<DaoSettings, String> {
    let s = state.settings.lock().await;
    Ok(s.clone())
}

#[tauri::command]
pub async fn update_settings(
    state: State<'_, AppState>,
    new_settings: DaoSettings,
) -> Result<(), String> {
    let full_persistence = new_settings.full_persistence;

    {
        let mut settings = state.settings.lock().await;
        *settings = new_settings;
        settings.save_to_file();
    }

    let mut traffic_store = state.traffic_store.lock().await;
    traffic_store.set_full_persistence(full_persistence);
    Ok(())
}

#[tauri::command]
pub async fn set_network_mode(
    state: State<'_, AppState>,
    mode: NetworkMode,
) -> Result<(), String> {
    let service_mode = crate::service::network_mode_from_settings(&mode);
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
