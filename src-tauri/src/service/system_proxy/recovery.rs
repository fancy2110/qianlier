use std::path::Path;

use serde::{Deserialize, Serialize};

use super::model::NetworkServiceProxyState;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RecoverySnapshot {
    pub original: NetworkServiceProxyState,
    pub applied: NetworkServiceProxyState,
    #[serde(default)]
    pub environment_known: bool,
}

pub fn load(path: &Path) -> Option<RecoverySnapshot> {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|json| serde_json::from_str(&json).ok())
}

pub fn persist(path: &Path, snapshot: &RecoverySnapshot) -> anyhow::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temporary = path.with_extension("json.tmp");
    std::fs::write(&temporary, serde_json::to_vec_pretty(snapshot)?)?;
    std::fs::rename(temporary, path)?;
    Ok(())
}

pub fn clear(path: &Path) -> anyhow::Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}
