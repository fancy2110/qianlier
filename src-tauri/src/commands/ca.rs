//! Root-CA lifecycle commands shared by the HTTPS inspection settings and the
//! certificate-trust notice banner.

use serde::Serialize;
use tauri::State;
use tracing::{info, warn};

use crate::state::AppState;

/// Status of the MITM root certificate used for HTTPS inspection.
#[derive(Debug, Clone, Serialize, ts_rs::TS)]
#[ts(export, export_to = "../../src/lib/types/generated/ca.ts")]
#[serde(rename_all = "camelCase")]
pub struct CaStatus {
    // `root-ca.pem` exists on disk (generated on first use).
    pub exists: bool,
    // The certificate chains to a trust anchor on this machine.
    pub trusted: bool,
    // Automatic trust verification is supported (false off macOS, where trust
    // must be configured manually).
    pub platform_supported: bool,
    // Absolute path of the PEM file, for guidance messages.
    pub path: String,
}

/// Resolve the on-disk MITM root CA certificate path. Kept in sync with
/// [`crate::commands::proxy`]'s copy; both target `~/.qianlier/ca`.
fn root_ca_path() -> std::path::PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join(".qianlier")
        .join("ca")
        .join("root-ca.pem")
}

/// Ensure the root CA has been generated (without requiring a running proxy)
/// and return its PEM path.
fn ensure_root_ca() -> Result<std::path::PathBuf, String> {
    let cert_path = root_ca_path();
    if cert_path.exists() {
        return Ok(cert_path);
    }
    info!(
        target: "qianlier_ipc",
        path = %cert_path.display(),
        "ca.not_generated_yet_creating"
    );
    proxy::ca::RootCa::load_or_create(proxy::ca::CaAlgorithm::EcdsaP256)
        .map(|_| ())
        .map_err(|error| format!("Failed to generate root CA: {error}"))?;
    Ok(cert_path)
}

/// Interpret a `security verify-cert` result. A zero exit means the
/// certificate chains to a trusted anchor; any non-zero exit (the command
/// prints e.g. `CSSMERR_TP_NOT_TRUSTED`) means the CA is not trusted yet.
fn verify_cert_exit_trusted(exit_status: Option<i32>) -> bool {
    matches!(exit_status, Some(0))
}

/// Query whether the root CA exists and is trusted for TLS inspection.
///
/// On macOS the verdict comes from `/usr/bin/security verify-cert`, which
/// consults the user's full trust settings (System and login keychains).
#[tauri::command]
pub async fn get_ca_status(_state: State<'_, AppState>) -> Result<CaStatus, String> {
    let cert_path = ensure_root_ca()?;

    if !cfg!(target_os = "macos") {
        return Ok(CaStatus {
            exists: true,
            trusted: false,
            platform_supported: false,
            path: cert_path.display().to_string(),
        });
    }

    let output = tokio::process::Command::new("/usr/bin/security")
        .args(["verify-cert", "-c"])
        .arg(&cert_path)
        .output()
        .await
        .map_err(|error| format!("Failed to run security verify-cert: {error}"))?;

    let trusted = verify_cert_exit_trusted(output.status.code());
    if !trusted {
        let detail = String::from_utf8_lossy(&output.stderr);
        info!(
            target: "qianlier_ipc",
            detail = %detail.trim(),
            "ca.untrusted"
        );
    }

    Ok(CaStatus {
        exists: true,
        trusted,
        platform_supported: true,
        path: cert_path.display().to_string(),
    })
}

/// Add and trust the MITM root CA in the user's keychain.
///
/// macOS only: invokes `/usr/bin/security add-trusted-cert`, which prompts for
/// an administrator password. On other platforms returns guidance text.
#[tauri::command]
pub async fn install_ca_trust(_state: State<'_, AppState>) -> Result<String, String> {
    info!(target: "qianlier_ipc", command = "install_ca_trust", "ipc.command.start");
    let cert_path = ensure_root_ca()?;

    if !cfg!(target_os = "macos") {
        return Err(format!(
            "Automatic trust is only supported on macOS. Install {} manually.",
            cert_path.display()
        ));
    }

    let output = tokio::process::Command::new("/usr/bin/security")
        .args([
            "add-trusted-cert",
            "-d",
            "-r",
            "trustRoot",
            "-k",
            "/Library/Keychains/System.keychain",
        ])
        .arg(&cert_path)
        .output()
        .await
        .map_err(|e| format!("Failed to run security command: {e}"))?;

    if output.status.success() {
        Ok("Root CA installed and trusted in the System keychain.".to_string())
    } else {
        let stderr = String::from_utf8_lossy(&output.stderr);
        warn!(
            target: "qianlier_ipc",
            command = "install_ca_trust",
            error = %stderr.trim(),
            "ipc.command.failed"
        );
        Err(format!(
            "Could not trust the CA (authorization declined or failed). \
             You can drag {} onto Keychain Access and mark it trusted instead.",
            cert_path.display()
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verify_cert_exit_code_maps_to_trust() {
        assert!(verify_cert_exit_trusted(Some(0)));
        // `security verify-cert` exits 1 on CSSMERR_TP_NOT_TRUSTED.
        assert!(!verify_cert_exit_trusted(Some(1)));
        // Termination by signal means no verdict; treat as untrusted.
        assert!(!verify_cert_exit_trusted(None));
    }

    #[test]
    fn untrusted_status_serializes_camel_case() {
        let status = CaStatus {
            exists: true,
            trusted: false,
            platform_supported: true,
            path: "/tmp/root-ca.pem".to_string(),
        };
        let json = serde_json::to_value(&status).expect("serialize");
        assert_eq!(json["exists"], true);
        assert_eq!(json["trusted"], false);
        assert_eq!(json["platformSupported"], true);
        assert_eq!(json["path"], "/tmp/root-ca.pem");
    }
}
