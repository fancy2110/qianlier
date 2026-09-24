use tauri::State;
use tracing::info;

use crate::state::AppState;

/// Normalize a host for the persistent allow-list: trim, drop a port,
/// lowercase. Kept in sync with `proxy::mitm_policy`.
fn normalize_host(raw: &str) -> String {
    let value = raw.trim();
    let value = value
        .strip_prefix('[')
        .map_or(value, |rest| rest.split(']').next().unwrap_or(rest));
    let host = match value.rfind(':') {
        Some(index) if value.matches(':').count() == 1 => &value[..index],
        _ => value,
    };
    host.to_lowercase()
}

#[tauri::command]
pub async fn set_ssl_proxying_for_host(
    host: String,
    enabled: bool,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    let normalized = normalize_host(&host);
    if normalized.is_empty() {
        return Err("Host is required".to_string());
    }

    // Persist to the allow-list first so a restart keeps the same state.
    {
        let mut settings = state.settings.lock().await;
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
        settings.save_to_file();
    }

    // Hot-update the running proxy (if any). When the proxy is stopped, the
    // persisted allow-list takes effect on its next start.
    let mut service = state.service.lock().await;
    let result = service.set_host_decryption(&normalized, enabled);
    match result {
        Ok(decrypting) => {
            info!(
                target: "qianlier_service",
                host = %normalized,
                enabled,
                decrypting,
                "ssl_proxying.host_updated"
            );
            Ok(decrypting)
        }
        Err(error) => {
            // Persistence already succeeded; report the runtime state without
            // surfacing a hard error when no proxy is running.
            if !enabled {
                Ok(false)
            } else {
                Err(error.to_string())
            }
        }
    }
}
