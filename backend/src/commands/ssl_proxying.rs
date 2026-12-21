use tracing::info;

use crate::state::AppState;

pub use proxy::mitm_policy::normalize_host;

pub async fn set_ssl_proxying_for_host(
    host: String,
    enabled: bool,
    state: &AppState,
) -> Result<bool, String> {
    Ok(update_host(host, enabled, state).await?.decrypting)
}

/// Saved allow-list and applicability to new CONNECTs are distinct.
pub struct HostUpdate {
    pub running: bool,
    pub decrypting: bool,
    pub restart_required: bool,
}

pub async fn update_host(
    host: String,
    enabled: bool,
    state: &AppState,
) -> Result<HostUpdate, String> {
    let normalized = normalize_host(&host).ok_or("Invalid HTTPS host")?;

    // Persist to the allow-list first so a restart keeps the same state.
    let mut service = state.service.lock().await;
    let restart_required = {
        let mut current = state.settings.lock().await;
        let mut settings = current.clone();
        if enabled {
            if !settings
                .ssl_proxying_hosts
                .iter()
                .any(|entry| entry == &normalized)
            {
                settings.ssl_proxying_hosts.push(normalized.clone());
            }
        } else {
            settings
                .ssl_proxying_hosts
                .retain(|entry| entry != &normalized);
        }
        super::settings::commit_dedicated(
            &mut current,
            settings,
            crate::settings::DaoSettings::try_save,
        )?;
        service.proxy_restart_required(&current)
    };

    // Hot-update the running proxy (if any). When the proxy is stopped, the
    // persisted allow-list takes effect on its next start.
    if service.running_http_port().is_none() {
        return Ok(HostUpdate {
            running: false,
            decrypting: false,
            restart_required,
        });
    }
    let decrypting = service
        .set_host_decryption(&normalized, enabled)
        .map_err(|error| format!("SSL host saved, but live update failed: {error}"))?;
    info!(target: "qianlier_service",host = %normalized,enabled,decrypting,"ssl_proxying.host_updated");
    Ok(HostUpdate {
        running: true,
        decrypting,
        restart_required,
    })
}
