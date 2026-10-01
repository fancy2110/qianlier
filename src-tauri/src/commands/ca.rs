//! Root-CA lifecycle commands shared by the HTTPS inspection settings and the
//! certificate-trust notice banner.

use serde::Serialize;
use tauri::State;
use tracing::{info, warn};

use crate::state::AppState;

/// Common name baked into generated root certificates; used to locate the
/// keychain item on removal. Kept in sync with [`proxy::ca`].
const ROOT_CA_COMMON_NAME: &str = "Qianlier Proxy Root CA";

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

/// Load (generating on first use) the MITM root CA.
fn ensure_root_ca() -> Result<proxy::ca::RootCa, String> {
    proxy::ca::RootCa::load_or_create(proxy::ca::CaAlgorithm::EcdsaP256)
        .map_err(|error| format!("Failed to generate root CA: {error}"))
}

/// Interpret a `security verify-cert` result. A zero exit means the
/// certificate chains to a trusted anchor; any non-zero exit (the command
/// prints e.g. `CSSMERR_TP_NOT_TRUSTED`) means the CA is not trusted yet.
fn verify_cert_exit_trusted(exit_status: Option<i32>) -> bool {
    matches!(exit_status, Some(0))
}

/// Resolve the current user's login keychain, which holds the user-scope
/// trust settings written by [`install_ca_trust`].
///
/// Prefers the output of `/usr/bin/security login-keychain` because users can
/// rename or relocate their login keychain; falls back to the conventional
/// `~/Library/Keychains/login.keychain-db` path if that lookup yields nothing.
fn login_keychain_path() -> Result<std::path::PathBuf, String> {
    let fallback = || {
        dirs::home_dir()
            .map(|home| {
                home.join("Library")
                    .join("Keychains")
                    .join("login.keychain-db")
            })
            .ok_or_else(|| {
                "Could not resolve the home directory for the login keychain".to_string()
            })
    };

    let output = match std::process::Command::new("/usr/bin/security")
        .arg("login-keychain")
        .output()
    {
        Ok(output) if output.status.success() => output,
        _ => return fallback(),
    };
    let rendered = String::from_utf8_lossy(&output.stdout);
    let parsed = parse_keychain_paths(&rendered);
    parsed
        .into_iter()
        .find(|path| path.exists())
        .map(Ok)
        .unwrap_or_else(fallback)
}

/// Parse `security login-keychain` output, which quotes each path and can list
/// several (`""/path/a" "/path/b""`), falling back to whitespace splitting for
/// unquoted output.
fn parse_keychain_paths(output: &str) -> Vec<std::path::PathBuf> {
    let trimmed = output.trim();
    if trimmed.contains('"') {
        trimmed
            .split('"')
            .skip(1)
            .step_by(2)
            .filter(|segment| !segment.trim().is_empty())
            .map(std::path::PathBuf::from)
            .collect()
    } else {
        trimmed
            .split_whitespace()
            .map(std::path::PathBuf::from)
            .collect()
    }
}

/// Build the `security add-trusted-cert` argument vector for a user-scope
/// install into `keychain`.
///
/// The admin (`-d`) domain and `/Library/Keychains/System.keychain` are
/// deliberately absent: writing them needs root, and `/usr/bin/security` does
/// not raise the Authorization Services prompt on its own. Running the command
/// from the app therefore failed with
/// `SecCertificateAddToKeychain: Write permissions error.` Keeping the argv in
/// one place lets the test assert that the privileged flags never come back.
fn add_trusted_cert_args(
    cert_path: &std::path::Path,
    keychain: &std::path::Path,
) -> Vec<std::ffi::OsString> {
    vec![
        "add-trusted-cert".into(),
        "-r".into(),
        "trustRoot".into(),
        "-k".into(),
        keychain.into(),
        cert_path.into(),
    ]
}

/// Guidance shown whenever the cert is already in the keychain but trust
/// settings are missing — the state in which re-running `add-trusted-cert`
/// only produces an "already exists" error.
fn manual_trust_guidance(keychain: &std::path::Path) -> String {
    format!(
        "The certificate is already in {} but is not trusted. \
         Open Keychain Access, select “{ROOT_CA_COMMON_NAME}” and set it to “Always Trust”.",
        keychain.display()
    )
}

/// Run `/usr/bin/security verify-cert` and report whether the certificate
/// currently chains to a trust anchor for this user.
async fn root_ca_trusted(cert_path: &std::path::Path) -> Result<bool, String> {
    let output = tokio::process::Command::new("/usr/bin/security")
        .args(["verify-cert", "-c"])
        .arg(cert_path)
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
    Ok(trusted)
}

/// Query whether the root CA exists and is trusted for TLS inspection.
///
/// This is a pure read: it never generates the CA. The install command owns
/// first-use generation. On macOS the verdict comes from
/// `/usr/bin/security verify-cert`, which consults the user's full trust
/// settings (System and login keychains).
#[tauri::command]
pub async fn get_ca_status(_state: State<'_, AppState>) -> Result<CaStatus, String> {
    let cert_path = proxy::ca::RootCa::default_cert_path();
    let exists = cert_path.exists();

    if !cfg!(target_os = "macos") {
        return Ok(CaStatus {
            exists,
            trusted: false,
            platform_supported: false,
            path: cert_path.display().to_string(),
        });
    }

    let trusted = if exists {
        root_ca_trusted(&cert_path).await?
    } else {
        false
    };

    Ok(CaStatus {
        exists,
        trusted,
        platform_supported: true,
        path: cert_path.display().to_string(),
    })
}

/// Add and trust the MITM root CA in the current user's login keychain.
///
/// macOS only. The install is user-scoped on purpose: the app process runs as
/// the logged-in user, so the admin domain (`-d` plus the System keychain)
/// always failed with `SecCertificateAddToKeychain: Write permissions error.`
/// The login keychain needs no elevation and no password prompt, and its trust
/// settings are honoured by Safari, Chrome and WKWebView. On other platforms
/// returns guidance text.
#[tauri::command]
pub async fn install_ca_trust(_state: State<'_, AppState>) -> Result<String, String> {
    info!(target: "qianlier_ipc", command = "install_ca_trust", "ipc.command.start");

    // Generate on first use; afterwards reuse the on-disk path directly so a
    // status query never has a key-generation side effect.
    let cert_path = if proxy::ca::RootCa::default_cert_path().exists() {
        proxy::ca::RootCa::default_cert_path()
    } else {
        let ca = ensure_root_ca()?;
        ca.cert_path()
    };

    if !cfg!(target_os = "macos") {
        return Err(format!(
            "Automatic trust is only supported on macOS. Install {} manually.",
            cert_path.display()
        ));
    }

    // Idempotent: `add-trusted-cert` errors out when the item already exists in
    // the keychain, so a second click must not look like a failure.
    if root_ca_trusted(&cert_path).await? {
        return Ok("The Qianlier root CA is already trusted for this account.".to_string());
    }

    let keychain = login_keychain_path()?;
    let output = tokio::process::Command::new("/usr/bin/security")
        .args(add_trusted_cert_args(&cert_path, &keychain))
        .output()
        .await
        .map_err(|e| format!("Failed to run security command: {e}"))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
        warn!(
            target: "qianlier_ipc",
            command = "install_ca_trust",
            keychain = %keychain.display(),
            error = %stderr,
            "ipc.command.failed"
        );
        // The cert may already sit in the keychain without trust settings: the
        // raw "item already exists" error hides the actually useful next step.
        if stderr.to_ascii_lowercase().contains("already exists") {
            return Err(format!(
                "{}. You can also drag {} onto Keychain Access first.",
                manual_trust_guidance(&keychain),
                cert_path.display()
            ));
        }
        return Err(format!(
            "Could not trust the CA: {stderr}. \
             You can drag {} onto Keychain Access and mark it trusted instead.",
            cert_path.display()
        ));
    }

    // Confirm the trust setting actually took effect instead of trusting the
    // exit code alone, so a silently ignored write is never reported as done.
    if !root_ca_trusted(&cert_path).await? {
        warn!(
            target: "qianlier_ipc",
            command = "install_ca_trust",
            keychain = %keychain.display(),
            "ca.trust_verify_failed"
        );
        return Err(manual_trust_guidance(&keychain));
    }

    info!(target: "qianlier_ipc", keychain = %keychain.display(), "ca.trust_installed");
    Ok(format!(
        "Root CA installed and trusted for this account ({}).",
        keychain.display()
    ))
}

/// Remove the MITM root CA from the login keychain: drop the user trust
/// settings and delete the certificate item itself.
///
/// macOS only. Used standalone ("stop trusting") and by [`reset_root_ca`].
#[tauri::command]
pub async fn uninstall_ca_trust(_state: State<'_, AppState>) -> Result<String, String> {
    uninstall_ca_trust_inner().await
}

/// Implementation shared by the IPC command and [`reset_root_ca`].
async fn uninstall_ca_trust_inner() -> Result<String, String> {
    info!(target: "qianlier_ipc", command = "uninstall_ca_trust", "ipc.command.start");

    if !cfg!(target_os = "macos") {
        return Err("Removing trust is only supported on macOS.".to_string());
    }

    let cert_path = proxy::ca::RootCa::default_cert_path();
    if !cert_path.exists() {
        return Err("The Qianlier root CA has not been generated on this machine.".to_string());
    }

    let keychain = login_keychain_path()?;

    // 1. Remove the user-scope trust settings. Non-zero is expected when the
    //    cert was added to the keychain without ever being trusted, so only
    //    log it.
    let remove_trust = tokio::process::Command::new("/usr/bin/security")
        .arg("remove-trusted-cert")
        .arg(&cert_path)
        .output()
        .await
        .map_err(|e| format!("Failed to run security command: {e}"))?;
    if !remove_trust.status.success() {
        let detail = String::from_utf8_lossy(&remove_trust.stderr);
        info!(
            target: "qianlier_ipc",
            detail = %detail.trim(),
            "ca.remove_trust_settings_nonzero"
        );
    }

    // 2. Delete the certificate item from the login keychain by common name.
    //    "The specified item could not be found" is fine: nothing to delete.
    let delete_cert = tokio::process::Command::new("/usr/bin/security")
        .args(["delete-certificate", "-c", ROOT_CA_COMMON_NAME])
        .arg(&keychain)
        .output()
        .await
        .map_err(|e| format!("Failed to run security command: {e}"))?;
    if !delete_cert.status.success() {
        let detail = String::from_utf8_lossy(&delete_cert.stderr);
        if !detail.to_ascii_lowercase().contains("could not be found") {
            warn!(
                target: "qianlier_ipc",
                keychain = %keychain.display(),
                detail = %detail.trim(),
                "ca.delete_certificate_nonzero"
            );
        }
    }

    // 3. Confirm the cert no longer verifies before claiming removal.
    if root_ca_trusted(&cert_path).await? {
        warn!(
            target: "qianlier_ipc",
            keychain = %keychain.display(),
            "ca.untrust_verify_failed"
        );
        return Err(format!(
            "The Qianlier root CA is still trusted after removal. \
             Open Keychain Access and delete “{ROOT_CA_COMMON_NAME}” from {} manually.",
            keychain.display()
        ));
    }

    info!(target: "qianlier_ipc", keychain = %keychain.display(), "ca.trust_removed");
    Ok(format!(
        "The Qianlier root CA is no longer trusted on this account ({}).",
        keychain.display()
    ))
}

/// Rotate the MITM root CA: remove keychain trust for the current one, delete
/// the on-disk pair and generate a fresh CA. Refuses while the proxy is
/// running, since the live proxy keeps using the old cert until restarted.
#[tauri::command]
pub async fn reset_root_ca(state: State<'_, AppState>) -> Result<String, String> {
    info!(target: "qianlier_ipc", command = "reset_root_ca", "ipc.command.start");

    if !cfg!(target_os = "macos") {
        return Err("Resetting the root CA is only supported on macOS.".to_string());
    }

    {
        let service = state.service.lock().await;
        if !matches!(
            service.status(),
            crate::service::ServiceStatus::Idle | crate::service::ServiceStatus::Failed(_)
        ) {
            return Err(
                "Stop the proxy before resetting the root CA, then start it again afterwards."
                    .to_string(),
            );
        }
    }

    // Remove trust first if a CA currently exists; a missing cert is not an
    // error for a reset.
    if proxy::ca::RootCa::default_cert_path().exists() {
        match uninstall_ca_trust_inner().await {
            Ok(_) => {}
            Err(message) => {
                warn!(target: "qianlier_ipc", error = %message, "ca.reset_uninstall_failed");
                return Err(format!(
                    "Could not remove the old root CA trust, aborting reset: {message}"
                ));
            }
        }
    }

    for path in [
        proxy::ca::RootCa::default_cert_path(),
        proxy::ca::RootCa::default_key_path(),
    ] {
        if path.exists() {
            tokio::fs::remove_file(&path)
                .await
                .map_err(|e| format!("Failed to remove {}: {e}", path.display()))?;
        }
    }
    let algo_path = proxy::ca::RootCa::ca_dir_path().join("ca-algorithm.txt");
    if let Err(error) = tokio::fs::remove_file(&algo_path).await {
        if error.kind() != std::io::ErrorKind::NotFound {
            warn!(target: "qianlier_ipc", path = %algo_path.display(), %error, "ca.reset_remove_algo_failed");
        }
    }

    let ca = ensure_root_ca()?;
    info!(
        target: "qianlier_ipc",
        cert_path = %ca.cert_path().display(),
        "ca.reset_generated"
    );
    Ok(format!(
        "A new root CA was generated at {}. It is not trusted yet — install it when you need HTTPS inspection.",
        ca.cert_path().display()
    ))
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
    fn add_trusted_cert_args_target_the_login_keychain() {
        let args = add_trusted_cert_args(
            std::path::Path::new("/Users/me/.qianlier/ca/root-ca.pem"),
            std::path::Path::new("/Users/me/Library/Keychains/login.keychain-db"),
        );
        let rendered: Vec<String> = args
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            rendered,
            vec![
                "add-trusted-cert",
                "-r",
                "trustRoot",
                "-k",
                "/Users/me/Library/Keychains/login.keychain-db",
                "/Users/me/.qianlier/ca/root-ca.pem",
            ]
        );
        // Regression guard: the privileged admin domain needs root and made the
        // command fail with "SecCertificateAddToKeychain: Write permissions error."
        assert!(!rendered.iter().any(|arg| arg == "-d"));
        assert!(!rendered.iter().any(|arg| arg.contains("System.keychain")));
    }

    #[test]
    fn parses_quoted_login_keychain_output() {
        let paths = parse_keychain_paths("    \"/Users/me/Library/Keychains/login.keychain-db\"\n");
        assert_eq!(
            paths,
            vec![std::path::PathBuf::from(
                "/Users/me/Library/Keychains/login.keychain-db"
            )]
        );
    }

    #[test]
    fn parses_multiple_quoted_keychains() {
        let paths = parse_keychain_paths(
            "\"/Users/me/Library/Keychains/login.keychain-db\" \
             \"/Users/me/Library/Keychains/other.keychain-db\"",
        );
        assert_eq!(
            paths,
            vec![
                std::path::PathBuf::from("/Users/me/Library/Keychains/login.keychain-db"),
                std::path::PathBuf::from("/Users/me/Library/Keychains/other.keychain-db"),
            ]
        );
    }

    #[test]
    fn parses_unquoted_keychain_output() {
        let paths = parse_keychain_paths("/Users/me/Library/Keychains/login.keychain-db\n");
        assert_eq!(
            paths,
            vec![std::path::PathBuf::from(
                "/Users/me/Library/Keychains/login.keychain-db"
            )]
        );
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
