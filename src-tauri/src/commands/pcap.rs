use crate::service::{
    device::{DeviceInfo, PcapDevice},
    pcap::PcapStartOptions,
};
use crate::state::AppState;
use tauri::State;
use tracing::{debug, info, warn};

#[tauri::command]
pub async fn start_capture(
    state: State<'_, AppState>,
    device: String,
    filter: Option<String>,
) -> Result<(), String> {
    if device.trim().is_empty() {
        warn!(target: "qianlier_ipc", command = "start_capture", "ipc.pcap.rejected_empty_device");
        return Err("Select a PCAP device before starting capture".to_string());
    }
    info!(
        target: "qianlier_ipc",
        command = "start_capture",
        device = %device,
        filter = ?filter,
        "ipc.command.start"
    );

    let selected = pcap::Device::list()
        .map_err(|error| format!("Failed to list PCAP devices: {error}"))?
        .into_iter()
        .find(|candidate| candidate.name == device)
        .ok_or_else(|| format!("PCAP device is unavailable: {device}"))?;

    let options = PcapStartOptions::new(
        DeviceInfo::Pcap(PcapDevice::from_pcap_device(selected)),
        filter,
    );
    let settings = state.settings.lock().await.clone();
    let mut service = state.service.lock().await;
    service.configure_pcap(options).map_err(|e| e.to_string())?;

    service.connect(&settings).await.map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn stop_capture(state: State<'_, AppState>) -> Result<(), String> {
    info!(target: "qianlier_ipc", command = "stop_capture", "ipc.command.start");
    let mut service = state.service.lock().await;
    service.disconnect().await;
    Ok(())
}

#[tauri::command]
pub async fn list_devices(_state: State<'_, AppState>) -> Result<Vec<serde_json::Value>, String> {
    debug!(target: "qianlier_ipc", command = "list_devices", "ipc.command.start");
    let devices = pcap::Device::list().map_err(|e| e.to_string())?;
    debug!(
        target: "qianlier_ipc",
        command = "list_devices",
        count = devices.len(),
        "ipc.command.complete"
    );
    let result: Vec<serde_json::Value> = devices
        .into_iter()
        .map(|d| {
            serde_json::json!({
                "name": d.name,
                "description": d.desc.unwrap_or_default(),
                "addresses": d.addresses.iter().map(|a| format!("{}", a.addr)).collect::<Vec<_>>(),
            })
        })
        .collect();
    Ok(result)
}
