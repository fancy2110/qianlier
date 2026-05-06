use std::collections::HashMap;

#[derive(Debug, Clone)]
pub(crate) struct TrafficRecord {
    pub timestamp: chrono::DateTime<chrono::Utc>,
    pub source: String,
    pub destination: String,
    pub protocol: String,
    pub method: Option<String>,
    pub path: Option<String>,
    pub status_code: Option<u16>,
    pub size: u64,
    pub metadata: HashMap<String, String>,
}

impl TrafficRecord {
    pub fn new() -> Self {
        Self {
            timestamp: chrono::Utc::now(),
            source: String::new(),
            destination: String::new(),
            protocol: String::new(),
            method: None,
            path: None,
            status_code: None,
            size: 0,
            metadata: HashMap::new(),
        }
    }
}
