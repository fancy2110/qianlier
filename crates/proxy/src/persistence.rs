use std::fs;
use std::path::PathBuf;

pub fn qianlier_config_dir() -> PathBuf {
    dirs::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".qianlier")
}

pub fn save_json<T: serde::Serialize>(filename: &str, data: &T) -> Result<(), anyhow::Error> {
    let dir = qianlier_config_dir();
    fs::create_dir_all(&dir)?;
    let path = dir.join(filename);
    let json = serde_json::to_string_pretty(data)?;
    fs::write(&path, json)?;
    Ok(())
}

pub fn load_json<T: serde::de::DeserializeOwned + Default>(
    filename: &str,
) -> Result<T, anyhow::Error> {
    let path = qianlier_config_dir().join(filename);
    if !path.exists() {
        return Ok(T::default());
    }
    let json = fs::read_to_string(&path)?;
    let data = serde_json::from_str(&json).unwrap_or_default();
    Ok(data)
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
    fn test_save_and_load_roundtrip() {
        let data = TestData {
            name: "test".into(),
            count: 42,
        };
        let _ = save_json("__test_persist.json", &data);
        let loaded: TestData = load_json("__test_persist.json").unwrap();
        assert_eq!(loaded.name, "test");
        assert_eq!(loaded.count, 42);
        let _ = std::fs::remove_file(qianlier_config_dir().join("__test_persist.json"));
    }

    #[test]
    fn test_load_default_on_missing() {
        let _ = std::fs::remove_file(qianlier_config_dir().join("__nonexistent.json"));
        let loaded: TestData = load_json("__nonexistent.json").unwrap();
        assert_eq!(loaded.name, "");
        assert_eq!(loaded.count, 0);
    }
}
