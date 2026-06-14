use tauri::State;
use crate::state::AppState;

#[tauri::command]
pub async fn start_capture(
    _state: State<'_, AppState>,
    _device: String,
    _filter: Option<String>,
) -> Result<(), String> {
    // TODO: 实现 PCAP 抓包启动逻辑
    Ok(())
}

#[tauri::command]
pub async fn stop_capture(_state: State<'_, AppState>) -> Result<(), String> {
    // TODO: 实现 PCAP 抓包停止逻辑
    Ok(())
}

#[tauri::command]
pub async fn list_devices(_state: State<'_, AppState>) -> Result<Vec<String>, String> {
    // TODO: 实现设备列表获取逻辑
    Ok(vec![
        "en0 (Ethernet)".to_string(),
        "lo0 (Loopback)".to_string(),
    ])
}
