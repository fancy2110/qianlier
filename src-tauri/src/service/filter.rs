use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub(crate) struct FilterConfig {
    pub enabled: bool,
    pub source_ip: Option<String>,
    pub dest_ip: Option<String>,
    pub port: Option<u16>,
    pub protocol: Option<String>,
    pub method: Option<String>,
    pub path_pattern: Option<String>,
    pub status_range: Option<(u16, u16)>,
}

impl Default for FilterConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            source_ip: None,
            dest_ip: None,
            port: None,
            protocol: None,
            method: None,
            path_pattern: None,
            status_range: None,
        }
    }
}
