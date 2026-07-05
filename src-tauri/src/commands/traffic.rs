use crate::state::AppState;
use tauri::State;

#[tauri::command]
pub async fn get_traffic_records(
    state: State<'_, AppState>,
) -> Result<Vec<crate::model::traffic::TrafficRecord>, String> {
    let store = state.traffic_store.lock().await;
    Ok(store
        .records()
        .to_vec()
        .into_iter()
        .map(|r| r.as_ref().clone())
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
pub async fn filter_traffic(
    state: State<'_, AppState>,
    filter: crate::model::traffic::TrafficFilter,
) -> Result<Vec<crate::model::traffic::TrafficRecord>, String> {
    let store = state.traffic_store.lock().await;
    let filtered = filter.apply_to_records(store.records());
    Ok(filtered.into_iter().map(|r| r.as_ref().clone()).collect())
}
