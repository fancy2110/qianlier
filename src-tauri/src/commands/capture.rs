use crate::service::{
    capture::CaptureStartOptions,
    device::{CaptureDevice, DeviceInfo},
};
use crate::state::AppState;
use tauri::{AppHandle, State};
use tracing::{debug, info, warn};

/// Pseudo-device name for the macOS Network Extension system Capture. Chosen
/// so it never collides with a real interface name (en0, p2p0, …).
pub const SYSTEM_EXTENSION_DEVICE: &str = "system-extension";

/// Human-readable label returned in `list_devices` for the pseudo-device.
#[cfg(target_os = "macos")]
const SYSTEM_EXTENSION_LABEL: &str = "System Capture (Network Extension)";

#[tauri::command]
#[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
pub async fn start_capture(
    app: AppHandle,
    state: State<'_, AppState>,
    device: String,
    filter: Option<String>,
    promiscuous: Option<bool>,
) -> Result<(), String> {
    if device.trim().is_empty() {
        warn!(target: "qianlier_ipc", command = "start_capture", "ipc.capture.rejected_empty_device");
        return Err("Select a capture device before starting capture".to_string());
    }
    info!(
        target: "qianlier_ipc",
        command = "start_capture",
        device = %device,
        filter = ?filter,
        "ipc.command.start"
    );

    let options = if device == SYSTEM_EXTENSION_DEVICE {
        #[cfg(target_os = "macos")]
        {
            ensure_system_capture_activated(&app).await?;
            CaptureStartOptions::system_extension()
        }
        #[cfg(not(target_os = "macos"))]
        {
            return Err("System Capture is only available on macOS".to_string());
        }
    } else {
        let selected = pcap::Device::list()
            .map_err(|error| {
                warn!(target: "qianlier_ipc", command = "start_capture", %error, "ipc.command.failed");
                format!("Failed to list capture devices: {error}")
            })?
            .into_iter()
            .find(|candidate| candidate.name == device)
            .ok_or_else(|| {
                warn!(target: "qianlier_ipc", command = "start_capture", %device, "ipc.capture.device_unavailable");
                format!("Capture device is unavailable: {device}")
            })?;
        CaptureStartOptions::new(
            DeviceInfo::Capture(CaptureDevice::from_device(selected)),
            filter,
            promiscuous.unwrap_or(true),
        )
    };

    // Capture and the HTTP proxy are mutually exclusive. Bind this command to
    // the Capture agent before configuring the selected device so a stale
    // persisted Proxy mode cannot make capture launch the wrong agent.
    let settings = {
        let mut locked = state.settings.lock().await;
        if locked.network_mode != crate::settings::NetworkMode::Capture {
            locked.network_mode = crate::settings::NetworkMode::Capture;
            locked.save_to_file();
        }
        locked.clone()
    };
    let mut service = state.service.lock().await;
    service
        .set_mode(crate::model::traffic::NetworkMode::Capture)
        .map_err(|e| {
            warn!(target: "qianlier_ipc", command = "start_capture", error = %e, "ipc.command.failed");
            e.to_string()
        })?;
    service.configure_capture(options).map_err(|e| {
        warn!(target: "qianlier_ipc", command = "start_capture", error = %e, "ipc.command.failed");
        e.to_string()
    })?;

    service.connect(&settings).await.map_err(|e| {
        warn!(target: "qianlier_ipc", command = "start_capture", error = %e, "ipc.command.failed");
        e.to_string()
    })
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
    // libpcap enumeration can fail on locked-down machines; on macOS the system
    // extension device must still be offered, so degrade instead of erroring.
    let devices = match pcap::Device::list() {
        Ok(devices) => devices,
        Err(error) => {
            warn!(
                target: "qianlier_ipc",
                command = "list_devices",
                error = %error,
                "libpcap device enumeration failed; returning system device only"
            );
            Vec::new()
        }
    };
    debug!(
        target: "qianlier_ipc",
        command = "list_devices",
        count = devices.len(),
        "ipc.command.complete"
    );
    let mut result: Vec<serde_json::Value> = Vec::with_capacity(devices.len() + 1);

    // The Network Extension pseudo-device is always offered first on macOS. It
    // captures system-wide without opening /dev/bpf (no root requirement).
    #[cfg(target_os = "macos")]
    {
        let system_capture_active = crate::service::ne_activation::is_enabled().await;
        result.push(serde_json::json!({
            "name": SYSTEM_EXTENSION_DEVICE,
            "description": SYSTEM_EXTENSION_LABEL,
            "addresses": Vec::<String>::new(),
            "system": true,
            "active": system_capture_active,
        }));
    }

    #[cfg(not(target_os = "macos"))]
    if devices.is_empty() {
        return Err("No capture devices available".to_string());
    }

    result.extend(devices.into_iter().map(|d| {
        serde_json::json!({
            "name": d.name,
            "description": d.desc.unwrap_or_default(),
            "addresses": d.addresses.iter().map(|a| format!("{}", a.addr)).collect::<Vec<_>>(),
            "system": false,
        })
    }));
    Ok(result)
}

#[cfg(target_os = "macos")]
async fn ensure_system_capture_activated(app: &AppHandle) -> Result<(), String> {
    if crate::service::ne_activation::is_enabled().await {
        return Ok(());
    }
    info!(target: "qianlier_ipc", command = "activate_system_capture", "ipc.command.start");
    let app = app.clone();
    crate::service::ne_activation::activate(move |slot| {
        let result = app.run_on_main_thread(move || {
            crate::service::ne_activation::submit_on_main_thread(slot);
        });
        if let Err(error) = result {
            tracing::error!(
                target: "qianlier_ipc",
                error = %error,
                "system capture activation failed to hop to main thread"
            );
        }
    })
    .await
    .map_err(|error| error.to_string())
}

/// Activate (install + enable) the packet-filter system extension. Presents the
/// system authorization dialog on first run; safe to call repeatedly. Must be
/// invoked on the main thread because the activation APIs schedule their
/// completion handlers there.
#[tauri::command]
pub async fn activate_system_capture(app: AppHandle) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        ensure_system_capture_activated(&app).await
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = app;
        Err("System Capture is only available on macOS".to_string())
    }
}

/// Whether the packet-filter system extension is currently enabled.
#[tauri::command]
pub async fn get_system_capture_status(_app: AppHandle) -> Result<bool, String> {
    #[cfg(target_os = "macos")]
    {
        Ok(crate::service::ne_activation::is_enabled().await)
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(false)
    }
}
