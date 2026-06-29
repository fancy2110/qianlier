use crate::service::device::{DeviceInfo, PcapDevice};
use crate::state::AppState;
use tauri::State;

#[tauri::command]
pub async fn start_capture(
    state: State<'_, AppState>,
    device: String,
    _filter: Option<String>,
) -> Result<(), String> {
    let mut service = state.service.lock().await;
    let settings = state.settings.lock().await;

    // Set target device on the service
    if !device.is_empty() {
        if let Ok(pcap_devices) = pcap::Device::list() {
            for d in pcap_devices {
                if d.name == device {
                    let dev_info = DeviceInfo::Pcap(PcapDevice::from_pcap_device(d));
                    service.set_target_device(Some(dev_info));
                    break;
                }
            }
        }
    }

    service.connect(&settings).map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn stop_capture(state: State<'_, AppState>) -> Result<(), String> {
    let mut service = state.service.lock().await;
    service.disconnect();
    Ok(())
}

#[tauri::command]
pub async fn list_devices(_state: State<'_, AppState>) -> Result<Vec<serde_json::Value>, String> {
    let devices = pcap::Device::list().map_err(|e| e.to_string())?;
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
