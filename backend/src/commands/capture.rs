use crate::service::{
    capture::CaptureStartOptions,
    device::{CaptureDevice, DeviceInfo},
};
use crate::state::AppState;
use tracing::{debug, info, warn};

/// Pseudo-device name for the macOS Network Extension system Capture. Chosen
/// so it never collides with a real interface name (en0, p2p0, …).
pub const SYSTEM_EXTENSION_DEVICE: &str = "system-extension";

/// Human-readable label returned in `list_devices` for the pseudo-device.
#[cfg(target_os = "macos")]
const SYSTEM_EXTENSION_LABEL: &str = "System Capture (Network Extension)";

#[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
pub async fn start_capture(
    state: &AppState,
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
            ensure_system_capture_activated().await?;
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
    let mut service = state.service.lock().await;
    let settings =
        super::settings::bind_mode(state, &mut service, crate::settings::NetworkMode::Capture)
            .await?;
    let exit = service.configure_capture(options).map_err(|e| {
        warn!(target: "qianlier_ipc", command = "start_capture", error = %e, "ipc.command.failed");
        e.to_string()
    })?;

    service.connect(&settings).await.map_err(|e| {
        warn!(target: "qianlier_ipc", command = "start_capture", error = %e, "ipc.command.failed");
        e.to_string()
    })?;
    service.monitor_capture(&state.service, exit);
    Ok(())
}

pub async fn stop_capture(state: &AppState) -> Result<(), String> {
    info!(target: "qianlier_ipc", command = "stop_capture", "ipc.command.start");
    let mut service = state.service.lock().await;
    service.disconnect().await;
    if let crate::service::ServiceStatus::Failed(error) = service.status() {
        return Err(error.clone());
    }
    Ok(())
}

pub async fn list_devices(_state: &AppState) -> Result<Vec<serde_json::Value>, String> {
    let (rows, _) = list_devices_with_warning().await?;
    Ok(rows)
}

pub async fn list_devices_with_warning() -> Result<(Vec<serde_json::Value>, Option<String>), String>
{
    let enumeration = pcap::Device::list();
    let warning = enumeration
        .as_ref()
        .err()
        .map(|error| format!("libpcap: {error}"));
    #[cfg(not(target_os = "macos"))]
    if let Some(error) = warning {
        return Err(error);
    }
    let devices = interfaces(enumeration);
    debug!(
        target: "qianlier_ipc",
        command = "list_devices",
        count = devices.len(),
        "ipc.command.complete"
    );
    let rows = device_rows(
        devices,
        #[cfg(target_os = "macos")]
        crate::service::ne_activation::status().await,
    )?;
    Ok((rows, warning))
}

fn interfaces(enumeration: Result<Vec<pcap::Device>, pcap::Error>) -> Vec<pcap::Device> {
    // libpcap enumeration can fail on locked-down machines; on macOS the system
    // extension device must still be offered, so degrade instead of erroring.
    match enumeration {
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
    }
}

fn device_rows(
    devices: Vec<pcap::Device>,
    #[cfg(target_os = "macos")] status: crate::service::ne_activation::FilterStatus,
) -> Result<Vec<serde_json::Value>, String> {
    let mut result: Vec<serde_json::Value> = Vec::with_capacity(devices.len() + 1);

    // The Network Extension pseudo-device is always offered first on macOS. It
    // captures system-wide without opening /dev/bpf (no root requirement).
    #[cfg(target_os = "macos")]
    {
        use crate::service::ne_activation::FilterStatus;
        let mut system = serde_json::json!({
            "name": SYSTEM_EXTENSION_DEVICE,
            "description": SYSTEM_EXTENSION_LABEL,
            "addresses": Vec::<String>::new(),
            "system": true,
            "active": status==FilterStatus::Enabled,
        });
        if status == FilterStatus::Unavailable {
            system["available"] = false.into();
        }
        result.push(system);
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
async fn ensure_system_capture_activated() -> Result<(), String> {
    if crate::service::ne_activation::is_enabled().await {
        return Ok(());
    }
    info!(target: "qianlier_ipc", command = "activate_system_capture", "ipc.command.start");
    crate::service::ne_activation::activate(move |slot| {
        dispatch2::DispatchQueue::main()
            .exec_async(move || crate::service::ne_activation::submit_on_main_thread(slot));
    })
    .await
    .map_err(|error| error.to_string())
}

/// Activate (install + enable) the packet-filter system extension. Presents the
/// system authorization dialog on first run; safe to call repeatedly. Must be
/// invoked on the main thread because the activation APIs schedule their
/// completion handlers there.
pub async fn activate_system_capture() -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        ensure_system_capture_activated().await
    }
    #[cfg(not(target_os = "macos"))]
    {
        Err("System Capture is only available on macOS".to_string())
    }
}

/// Whether the packet-filter system extension is currently enabled.
pub async fn get_system_capture_status() -> Result<bool, String> {
    #[cfg(target_os = "macos")]
    {
        Ok(crate::service::ne_activation::is_enabled().await)
    }
    #[cfg(not(target_os = "macos"))]
    {
        Ok(false)
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use crate::service::ne_activation::FilterStatus;
    #[test]
    fn capture_devices_preserve_interfaces_and_distinguish_unavailable_from_disabled() {
        for status in [
            FilterStatus::Unavailable,
            FilterStatus::Disabled,
            FilterStatus::Enabled,
            FilterStatus::Unknown,
        ] {
            let failed = interfaces(Err(pcap::Error::PcapError("permission denied".into())));
            let system_only = device_rows(failed, status).unwrap();
            assert_eq!(system_only.len(), 1);
            let eth = pcap::Device::from("en0");
            let rows = device_rows(vec![eth], status).unwrap();
            assert_eq!(rows[0], system_only[0]);
            assert_eq!(rows[0]["name"], SYSTEM_EXTENSION_DEVICE);
            assert_eq!(rows[0]["active"], status == FilterStatus::Enabled);
            assert_eq!(
                rows[0]
                    .get("available")
                    .and_then(serde_json::Value::as_bool),
                (status == FilterStatus::Unavailable).then_some(false)
            );
            assert_eq!(rows[1]["name"], "en0");
            assert_eq!(rows[1]["system"], false);
        }
    }
}
