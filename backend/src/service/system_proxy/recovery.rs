use std::{io::Write, path::Path};

use serde::{Deserialize, Serialize};
use tracing::{debug, warn};

use super::model::NetworkServiceProxyState;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecoverySnapshot {
    pub original: NetworkServiceProxyState,
    pub applied: NetworkServiceProxyState,
    #[serde(default)]
    pub environment_known: bool,
}

pub fn load(path: &Path) -> Option<RecoverySnapshot> {
    let json = match std::fs::read_to_string(path) {
        Ok(json) => json,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return None,
        Err(error) => {
            warn!(
                target: "qianlier_system_proxy",
                path = %path.display(),
                %error,
                "system_proxy.recovery_read_failed"
            );
            return None;
        }
    };
    match serde_json::from_str(&json) {
        Ok(snapshot) => Some(snapshot),
        Err(error) => {
            warn!(
                target: "qianlier_system_proxy",
                path = %path.display(),
                %error,
                "system_proxy.recovery_parse_failed"
            );
            None
        }
    }
}

pub fn persist(path: &Path, snapshot: &RecoverySnapshot) -> anyhow::Result<()> {
    let parent = path
        .parent()
        .ok_or_else(|| anyhow::anyhow!("No recovery directory"))?;
    std::fs::create_dir_all(parent)?;
    // Same-volume private file. Never overwrite an unreadable or foreign snapshot.
    let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
    temporary.write_all(&serde_json::to_vec_pretty(snapshot)?)?;
    temporary.as_file().sync_all()?;
    temporary.persist_noclobber(path).map_err(|e| e.error)?;
    #[cfg(unix)]
    std::fs::File::open(parent)?.sync_all()?;
    debug!(
        target: "qianlier_system_proxy",
        path = %path.display(),
        "system_proxy.recovery_persisted"
    );
    Ok(())
}

pub fn clear(path: &Path) -> anyhow::Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => {
            debug!(
                target: "qianlier_system_proxy",
                path = %path.display(),
                "system_proxy.recovery_cleared"
            );
            Ok(())
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}
