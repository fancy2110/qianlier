use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

use gpui::{App, Global};
use serde::{Deserialize, Serialize};
use tracing::{debug, info, warn};

#[derive(Debug, Clone)]
pub enum TrafficRecord {
    Pcap {
        timestamp: chrono::DateTime<chrono::Utc>,
        source: String,
        destination: String,
        protocol: String,
        size: u64,
        metadata: HashMap<String, String>,
    },
    Proxy(proxy::TrafficRecord),
    Vpn {
        timestamp: chrono::DateTime<chrono::Utc>,
        source: String,
        destination: String,
        protocol: String,
        size: u64,
        metadata: HashMap<String, String>,
    },
}

impl TrafficRecord {
    pub fn new_pcap() -> Self {
        TrafficRecord::Pcap {
            timestamp: chrono::Utc::now(),
            source: String::new(),
            destination: String::new(),
            protocol: String::new(),
            size: 0,
            metadata: HashMap::new(),
        }
    }

    pub fn new_vpn() -> Self {
        TrafficRecord::Vpn {
            timestamp: chrono::Utc::now(),
            source: String::new(),
            destination: String::new(),
            protocol: String::new(),
            size: 0,
            metadata: HashMap::new(),
        }
    }

    pub fn title(&self) -> &str {
        match self {
            TrafficRecord::Pcap { destination, .. } if !destination.is_empty() => {
                destination.as_str()
            }
            TrafficRecord::Pcap { protocol, .. } => protocol.as_str(),
            TrafficRecord::Proxy(record) => record
                .request
                .host
                .as_deref()
                .unwrap_or(&record.request.path),
            TrafficRecord::Vpn { destination, .. } if !destination.is_empty() => {
                destination.as_str()
            }
            TrafficRecord::Vpn { protocol, .. } => protocol.as_str(),
        }
    }

    pub fn protocol_name(&self) -> &str {
        match self {
            TrafficRecord::Pcap { protocol, .. } => protocol.as_str(),
            TrafficRecord::Proxy(record) => {
                if record.metadata.tls_enabled {
                    "HTTPS"
                } else {
                    "HTTP"
                }
            }
            TrafficRecord::Vpn { protocol, .. } => protocol.as_str(),
        }
    }

    pub fn status_code(&self) -> Option<u16> {
        match self {
            TrafficRecord::Proxy(record) => record.response.as_ref().map(|r| r.status_code),
            _ => None,
        }
    }

    pub fn method(&self) -> &str {
        match self {
            TrafficRecord::Proxy(record) => &record.request.method,
            _ => "",
        }
    }

    pub fn path(&self) -> &str {
        match self {
            TrafficRecord::Proxy(record) => &record.request.path,
            _ => "",
        }
    }

    pub fn duration_ms(&self) -> Option<u64> {
        match self {
            TrafficRecord::Proxy(record) => record.timing.total_duration_ms,
            _ => None,
        }
    }

    pub fn source_type(&self) -> &str {
        match self {
            TrafficRecord::Pcap { .. } => "pcap",
            TrafficRecord::Proxy(_) => "proxy",
            TrafficRecord::Vpn { .. } => "vpn",
        }
    }

    pub fn as_proxy(&self) -> Option<&proxy::TrafficRecord> {
        match self {
            TrafficRecord::Proxy(record) => Some(record),
            _ => None,
        }
    }

    pub fn host(&self) -> Option<&str> {
        match self {
            TrafficRecord::Proxy(record) => record.request.host.as_deref(),
            _ => None,
        }
    }

    pub fn response_size(&self) -> Option<u64> {
        match self {
            TrafficRecord::Proxy(record) => {
                let resp = record.response.as_ref()?;
                resp.content_length
                    .or_else(|| resp.body.as_ref().map(|b| b.size as u64))
            }
            _ => None,
        }
    }

    pub fn has_tag(&self, tag: &str) -> bool {
        match self {
            TrafficRecord::Proxy(record) => record.metadata.tags.iter().any(|t| t == tag),
            _ => false,
        }
    }
}

impl fmt::Display for TrafficRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TrafficRecord::Pcap {
                source,
                destination,
                protocol,
                ..
            } => {
                write!(f, "[Pcap/{}] {} → {}", protocol, source, destination)
            }
            TrafficRecord::Proxy(record) => {
                let status = record
                    .response
                    .as_ref()
                    .map(|r| r.status_code.to_string())
                    .unwrap_or_else(|| "...".to_string());
                write!(
                    f,
                    "[{}] {} {} → {}",
                    if record.metadata.tls_enabled {
                        "HTTPS"
                    } else {
                        "HTTP"
                    },
                    record.request.method,
                    record.request.host.as_deref().unwrap_or("unknown"),
                    status,
                )
            }
            TrafficRecord::Vpn {
                source,
                destination,
                protocol,
                ..
            } => {
                write!(f, "[VPN/{}] {} → {}", protocol, source, destination)
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedRecord {
    id: String,
    method: String,
    host: Option<String>,
    path: String,
    status_code: Option<u16>,
    tls_enabled: bool,
    start_time: u64,
}

const STORE_FILE: &str = "session_store.json";
const MAX_RECORDS: usize = 5000;

pub struct TrafficStore {
    records: Vec<Rc<TrafficRecord>>,
    selected_index: Option<usize>,
    persist_path: std::path::PathBuf,
    dirty: bool,
    pub focus_host: Option<String>,
}

impl Global for TrafficStore {}

impl TrafficStore {
    fn settings_path() -> std::path::PathBuf {
        paths::config_dir().join(STORE_FILE)
    }

    pub fn init(cx: &mut App) {
        let path = Self::settings_path();
        let records = Self::load_persisted(&path);

        let store = Self {
            records,
            selected_index: None,
            persist_path: path,
            dirty: false,
            focus_host: None,
        };

        cx.set_global::<TrafficStore>(store);

        cx.observe_global::<TrafficStore>(|cx| {
            let store = TrafficStore::global(cx);
            store.persist();
        })
        .detach();

        info!(
            "TrafficStore initialized with {} records",
            TrafficStore::global(cx).records.len()
        );
    }

    pub fn global(cx: &App) -> &Self {
        cx.global::<Self>()
    }

    pub fn global_mut(cx: &mut App) -> &mut Self {
        cx.global_mut::<Self>()
    }

    fn load_persisted(path: &std::path::Path) -> Vec<Rc<TrafficRecord>> {
        match std::fs::read_to_string(path) {
            Ok(json) => match serde_json::from_str::<Vec<PersistedRecord>>(&json) {
                Ok(items) => {
                    let count = items.len();
                    info!(
                        "Loaded {} persisted record summaries from {:?}",
                        count, path
                    );
                    vec![]
                }
                Err(e) => {
                    warn!("Failed to parse store {:?}: {}", path, e);
                    vec![]
                }
            },
            Err(_) => {
                debug!("No persisted store at {:?}", path);
                vec![]
            }
        }
    }

    pub fn persist(&self) {
        let records: Vec<PersistedRecord> = self
            .records
            .iter()
            .filter_map(|r| match r.as_ref() {
                TrafficRecord::Proxy(record) => Some(PersistedRecord {
                    id: record.id.clone(),
                    method: record.request.method.clone(),
                    host: record.request.host.clone(),
                    path: record.request.path.clone(),
                    status_code: record.response.as_ref().map(|res| res.status_code),
                    tls_enabled: record.metadata.tls_enabled,
                    start_time: record.timing.start_time,
                }),
                _ => None,
            })
            .collect();

        if let Some(parent) = self.persist_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }

        match serde_json::to_string_pretty(&records) {
            Ok(json) => {
                if let Err(e) = std::fs::write(&self.persist_path, &json) {
                    warn!("Failed to persist records: {}", e);
                }
            }
            Err(e) => {
                warn!("Failed to serialize records: {}", e);
            }
        }
    }

    pub fn add_traffic_record(&mut self, record: TrafficRecord) {
        self.records.insert(0, Rc::new(record));

        if self.records.len() > MAX_RECORDS {
            self.records.truncate(MAX_RECORDS);
        }

        if let Some(ref mut idx) = self.selected_index {
            *idx += 1;
        }

        self.dirty = true;

        debug!(
            "TrafficStore: {} records (added new record)",
            self.records.len()
        );
    }

    pub fn records(&self) -> &[Rc<TrafficRecord>] {
        &self.records
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn get(&self, index: usize) -> Option<&Rc<TrafficRecord>> {
        self.records.get(index)
    }

    pub fn selected_index(&self) -> Option<usize> {
        self.selected_index
    }

    pub fn selected_record(&self) -> Option<Rc<TrafficRecord>> {
        self.selected_index
            .and_then(|idx| self.records.get(idx))
            .cloned()
    }

    pub fn select(&mut self, index: usize) {
        if index < self.records.len() {
            self.selected_index = Some(index);
        }
    }

    pub fn clear(&mut self) {
        self.records.clear();
        self.selected_index = None;
        self.dirty = true;
    }

    pub fn clear_selection(&mut self) {
        self.selected_index = None;
    }

    pub fn load_mock_data(&mut self) {
        use proxy::mock::create_mock_traffic_records;
        let records = create_mock_traffic_records();
        info!(
            "Loading {} mock traffic records for UI testing",
            records.len()
        );
        for record in records {
            self.records.push(Rc::new(TrafficRecord::Proxy(record)));
        }
        self.dirty = true;
    }
}
