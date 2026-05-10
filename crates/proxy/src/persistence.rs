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

pub fn load_json<T: serde::de::DeserializeOwned + Default>(filename: &str) -> Result<T, anyhow::Error> {
    let path = qianlier_config_dir().join(filename);
    if !path.exists() {
        return Ok(T::default());
    }
    let json = fs::read_to_string(&path)?;
    let data = serde_json::from_str(&json).unwrap_or_default();
    Ok(data)
}
