use tauri::State;
use crate::state::AppState;

#[tauri::command]
pub async fn start_vpn(_state: State<'_, AppState>) -> Result<(), String> {
    // TODO: 实现 VPN 启动逻辑
    Ok(())
}

#[tauri::command]
pub async fn stop_vpn(_state: State<'_, AppState>) -> Result<(), String> {
    // TODO: 实现 VPN 停止逻辑
    Ok(())
}
