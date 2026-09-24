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

/// Absolute path of the current user's login keychain, which holds the
/// user-scope trust settings written by [`install_ca_trust`].
fn login_keychain_path() -> Result<std::path::PathBuf, String> {
    dirs::home_dir()
        .map(|home| {
            home.join("Library")
                .join("Keychains")
                .join("login.keychain-db")
        })
        .ok_or_else(|| "Could not resolve the home directory for the login keychain".to_string())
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

    let trusted = root_ca_trusted(&cert_path).await?;

    Ok(CaStatus {
        exists: true,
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
    let cert_path = ensure_root_ca()?;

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
        return Err(format!(
            "The CA was added to {} but is still not trusted. \
             Open Keychain Access, select the certificate and set it to “Always Trust”.",
            keychain.display()
        ));
    }

    info!(target: "qianlier_ipc", keychain = %keychain.display(), "ca.trust_installed");
    Ok(format!(
        "Root CA installed and trusted for this account ({}).",
        keychain.display()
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
    fn login_keychain_path_sits_under_the_user_library() {
        let path = login_keychain_path().expect("home directory resolves in tests");
        assert!(
            path.ends_with("Library/Keychains/login.keychain-db"),
            "{path:?}"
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
