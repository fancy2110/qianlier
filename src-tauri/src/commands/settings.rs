use tauri::State;
use crate::state::AppState;
use crate::settings::DaoSettings;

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
    let mut s = state.settings.lock().await;
    *s = new_settings;
    s.save_to_file();
    Ok(())
}
