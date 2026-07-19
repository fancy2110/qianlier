use crate::state::AppState;
use tauri::State;

#[tauri::command]
pub async fn get_traffic_records(
    state: State<'_, AppState>,
) -> Result<Vec<crate::model::traffic::TrafficListRecord>, String> {
    let store = state.traffic_store.lock().await;
    Ok(store
        .records()
        .iter()
        .map(|record| crate::model::traffic::TrafficListRecord::from_record(record.as_ref()))
        .collect())
}

#[tauri::command]
pub async fn get_traffic_detail(
    state: State<'_, AppState>,
    id: String,
) -> Result<Option<crate::model::traffic::TrafficRecord>, String> {
    let store = state.traffic_store.lock().await;
    Ok(store.get_by_id(&id).map(|r| r.as_ref().clone()))
}

#[tauri::command]
pub async fn clear_traffic(state: State<'_, AppState>) -> Result<(), String> {
    let mut store = state.traffic_store.lock().await;
    store.clear();
    Ok(())
}

#[tauri::command]
pub async fn update_traffic_notes(
    state: State<'_, AppState>,
    id: String,
    notes: String,
) -> Result<(), String> {
    let storage = state.service.lock().await.proxy_storage();
    if let Some(storage) = storage {
        storage
            .update_notes(&id, (!notes.is_empty()).then_some(notes.as_str()))
            .await
            .map_err(|error| error.to_string())?;
    }
    state
        .traffic_store
        .lock()
        .await
        .update_notes(&id, notes)
        .map_err(|error| error.to_string())
}

#[tauri::command]
pub async fn filter_traffic(
    state: State<'_, AppState>,
    filter: crate::model::traffic::TrafficFilter,
) -> Result<Vec<crate::model::traffic::TrafficListRecord>, String> {
    let store = state.traffic_store.lock().await;
    let filtered = filter.apply_to_records(store.records());
    Ok(filtered
        .into_iter()
        .map(|record| crate::model::traffic::TrafficListRecord::from_record(record.as_ref()))
        .collect())
}
