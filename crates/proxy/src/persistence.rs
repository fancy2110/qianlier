use std::fs;
use std::path::{Path, PathBuf};

use tracing::warn;

/// Legacy per-user directory used by the proxy engine for rule files and the
/// root CA. It is intentionally independent of Tauri so the engine can run in
/// tests and standalone hosts.
pub fn qianlier_config_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".qianlier")
}

pub fn save_json<T: serde::Serialize>(filename: &str, data: &T) -> Result<(), anyhow::Error> {
    save_json_in(&qianlier_config_dir(), filename, data)
}

pub fn load_json<T: serde::de::DeserializeOwned + Default>(
    filename: &str,
) -> Result<T, anyhow::Error> {
    load_json_in(&qianlier_config_dir(), filename)
}

/// Write `data` to `dir/filename`, creating `dir` when needed.
pub(crate) fn save_json_in<T: serde::Serialize>(
    dir: &Path,
    filename: &str,
    data: &T,
) -> Result<(), anyhow::Error> {
    fs::create_dir_all(dir)?;
    let path = dir.join(filename);
    let json = serde_json::to_string_pretty(data)?;
    fs::write(&path, json)?;
    Ok(())
}

/// Read `dir/filename`. A missing file yields `T::default()`; an unreadable
/// file is an error, while a corrupt file is reported and replaced by the
/// default so one bad write cannot make the proxy unusable.
fn load_json_in<T: serde::de::DeserializeOwned + Default>(
    dir: &Path,
    filename: &str,
) -> Result<T, anyhow::Error> {
    let path = dir.join(filename);
    if !path.exists() {
        return Ok(T::default());
    }
    let json = fs::read_to_string(&path)?;
    match serde_json::from_str(&json) {
        Ok(data) => Ok(data),
        Err(error) => {
            warn!(
                path = %path.display(),
                error = %error,
                "Ignoring corrupt persisted JSON and using defaults"
            );
            Ok(T::default())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};

    #[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
    struct TestData {
        name: String,
        count: u64,
    }

    #[test]
    fn save_and_load_roundtrip() {
        let dir = tempfile::tempdir().expect("temp dir");
        let data = TestData {
            name: "test".into(),
            count: 42,
        };
        save_json_in(dir.path(), "rules.json", &data).expect("save rules");
        let loaded: TestData = load_json_in(dir.path(), "rules.json").expect("load rules");
        assert_eq!(loaded, data);
    }

    #[test]
    fn load_returns_default_for_missing_file() {
        let dir = tempfile::tempdir().expect("temp dir");
        let loaded: TestData = load_json_in(dir.path(), "missing.json").expect("load missing");
        assert_eq!(loaded, TestData::default());
    }

    #[test]
    fn load_returns_default_for_corrupt_file() {
        let dir = tempfile::tempdir().expect("temp dir");
        std::fs::write(dir.path().join("corrupt.json"), "{not json").expect("write corrupt file");
        let loaded: TestData = load_json_in(dir.path(), "corrupt.json").expect("load corrupt");
        assert_eq!(loaded, TestData::default());
    }
}
