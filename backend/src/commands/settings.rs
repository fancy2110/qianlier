use crate::settings::DaoSettings;
use crate::settings::NetworkMode;
use crate::state::AppState;
use tracing::{debug, info};

#[derive(Debug, Clone, serde::Serialize)]
pub struct SettingsUpdateResult {
    pub restart_required: bool,
}

pub async fn get_settings(state: &AppState) -> Result<DaoSettings, String> {
    debug!(target: "qianlier_ipc", command = "get_settings", "ipc.command.start");
    let s = state.settings.lock().await;
    Ok(s.clone())
}

/// Edit only the fields owned by this view on the latest locked snapshot.
/// Network mode and the live MITM policy have dedicated commands.
pub async fn patch_settings(
    state: &AppState,
    edit: impl FnOnce(&mut DaoSettings) -> Result<(), String>,
) -> Result<SettingsUpdateResult, String> {
    let next = commit_settings_patch(state, edit).await?;
    let restart_required = state.service.lock().await.proxy_restart_required(&next);
    Ok(SettingsUpdateResult { restart_required })
}

/// Return the exact snapshot this edit persisted, even if another edit follows.
pub async fn commit_settings_patch(
    state: &AppState,
    edit: impl FnOnce(&mut DaoSettings) -> Result<(), String>,
) -> Result<DaoSettings, String> {
    let mut current = state.settings.lock().await;
    let next = validated_patch(&current, edit)?;
    next.try_save().map_err(|e| e.to_string())?;
    let persistence_changed = current.full_persistence != next.full_persistence;
    let spill_changed = current.body_spill_enabled != next.body_spill_enabled;
    *current = next.clone();
    if persistence_changed || spill_changed {
        let mut store = state.traffic_store.lock().await;
        if persistence_changed {
            store.set_full_persistence(next.full_persistence);
        }
        if spill_changed {
            store.set_body_spill(next.body_spill_enabled);
        }
    }
    Ok(next)
}

/// Read the current configuration and its restart hint together, in service lock order.
pub async fn settings_for_display(state: &AppState) -> (DaoSettings, bool) {
    let service = state.service.lock().await;
    let current = state.settings.lock().await;
    (current.clone(), service.proxy_restart_required(&current))
}

fn validated_patch(
    current: &DaoSettings,
    edit: impl FnOnce(&mut DaoSettings) -> Result<(), String>,
) -> Result<DaoSettings, String> {
    let mut next = current.clone();
    edit(&mut next)?;
    if current.network_mode != next.network_mode
        || current.ssl_proxying_hosts != next.ssl_proxying_hosts
    {
        return Err("Use the dedicated network mode or SSL host command".into());
    }
    crate::service::proxy::ProxyLaunchConfig::try_from(&next).map_err(|e| e.to_string())?;
    Ok(next)
}

pub async fn set_network_mode(state: &AppState, mode: NetworkMode) -> Result<(), String> {
    info!(
        target: "qianlier_ipc",
        command = "set_network_mode",
        mode = %mode,
        "ipc.command.start"
    );
    let mut service = state.service.lock().await;
    bind_mode(state, &mut service, mode).await.map(|_| ())
}

// Serialize with start/stop and host policy updates. Never change the active
// service, capture options or shared snapshot before a successful disk write.
pub(super) async fn bind_mode(
    state: &AppState,
    service: &mut crate::service::Service,
    mode: NetworkMode,
) -> Result<DaoSettings, String> {
    if service.is_active {
        return Err("Stop the active service before changing network mode".into());
    }
    if service.mode() == NetworkMode::Proxy && mode != NetworkMode::Proxy {
        super::system_proxy::disable_system_proxy(state).await?;
    }
    let mut current = state.settings.lock().await;
    if current.network_mode != mode {
        let mut next = current.clone();
        next.network_mode = mode;
        commit_dedicated(&mut current, next, DaoSettings::try_save)?;
    }
    service.set_mode(mode).map_err(|e| e.to_string())?;
    Ok(current.clone())
}

pub(super) fn commit_dedicated(
    current: &mut DaoSettings,
    next: DaoSettings,
    write: impl FnOnce(&DaoSettings) -> anyhow::Result<()>,
) -> Result<(), String> {
    write(&next).map_err(|e| format!("Could not save settings: {e}"))?;
    *current = next;
    Ok(())
}

#[test]
fn mode_and_ssl_save_failure_does_not_publish_changes() {
    let mut current = DaoSettings::default();
    let initial = current.network_mode;
    let mut next = current.clone();
    next.network_mode = NetworkMode::Capture;
    next.ssl_proxying_hosts.push("local.test".into());
    let result = commit_dedicated(&mut current, next, |_| anyhow::bail!("read-only"));
    assert!(result.unwrap_err().contains("read-only"));
    assert_eq!(current.network_mode, initial);
    assert!(!current.ssl_proxying_hosts.iter().any(|h| h == "local.test"));
}

#[cfg(test)]
mod patch_tests {
    use super::*;
    #[test]
    fn merges_owned_fields_and_rejects_invalid_edits() {
        let original = DaoSettings::default();
        let one = validated_patch(&original, |s| {
            s.http_port = Some(9876);
            Ok(())
        })
        .unwrap();
        let two = validated_patch(&one, |s| {
            s.breakpoints_enabled = true;
            Ok(())
        })
        .unwrap();
        assert_eq!(two.http_port, Some(9876));
        assert!(two.breakpoints_enabled);
        assert!(
            validated_patch(&two, |s| {
                s.https_port = s.http_port;
                Ok(())
            })
            .is_err()
        );
        assert!(
            validated_patch(&two, |s| {
                s.ssl_proxying_hosts.push("example.test".into());
                Ok(())
            })
            .is_err()
        );
        assert!(
            validated_patch(&two, |s| {
                s.network_mode = NetworkMode::Vpn;
                Ok(())
            })
            .is_err()
        );
    }
}
