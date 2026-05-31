use std::collections::HashMap;
use std::fmt;
use std::rc::Rc;

use gpui::{App, AsyncApp, Global};
use serde::{Deserialize, Serialize};
use tokio::sync::broadcast;
use tracing::{debug, info, warn};

use crate::service::Service;
use settings::DaoSettings;
use settings::NetworkMode;

/// 通用原始流量记录（Pcap/VPN 共用）
#[derive(Debug, Clone)]
pub struct RawTraffic {
    pub timestamp: chrono::DateTime<chrono::Utc>,
    pub source: String,
    pub destination: String,
    pub protocol: String,
    pub size: u64,
    pub metadata: HashMap<String, String>,
}

#[derive(Debug, Clone)]
pub enum TrafficRecord {
    Pcap(RawTraffic),
    Proxy(proxy::TrafficRecord),
    Vpn(RawTraffic),
}

impl TrafficRecord {
    pub fn new_pcap() -> Self {
        TrafficRecord::Pcap(RawTraffic {
            timestamp: chrono::Utc::now(),
            source: String::new(),
            destination: String::new(),
            protocol: String::new(),
            size: 0,
            metadata: HashMap::new(),
        })
    }

    pub fn new_vpn() -> Self {
        TrafficRecord::Vpn(RawTraffic {
            timestamp: chrono::Utc::now(),
            source: String::new(),
            destination: String::new(),
            protocol: String::new(),
            size: 0,
            metadata: HashMap::new(),
        })
    }

    fn raw(&self) -> Option<&RawTraffic> {
        match self {
            TrafficRecord::Pcap(r) | TrafficRecord::Vpn(r) => Some(r),
            _ => None,
        }
    }

    pub fn title(&self) -> &str {
        match self {
            TrafficRecord::Pcap(r) if !r.destination.is_empty() => r.destination.as_str(),
            TrafficRecord::Pcap(r) => r.protocol.as_str(),
            TrafficRecord::Proxy(record) => record
                .request
                .host
                .as_deref()
                .unwrap_or(&record.request.path),
            TrafficRecord::Vpn(r) if !r.destination.is_empty() => r.destination.as_str(),
            TrafficRecord::Vpn(r) => r.protocol.as_str(),
        }
    }

    pub fn protocol_name(&self) -> &str {
        match self {
            TrafficRecord::Pcap(r) => r.protocol.as_str(),
            TrafficRecord::Proxy(record) => {
                if record.metadata.tls_enabled {
                    "HTTPS"
                } else {
                    "HTTP"
                }
            }
            TrafficRecord::Vpn(r) => r.protocol.as_str(),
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
            TrafficRecord::Pcap(r) => {
                write!(f, "[Pcap/{}] {} → {}", r.protocol, r.source, r.destination)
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
            TrafficRecord::Vpn(r) => {
                write!(f, "[VPN/{}] {} → {}", r.protocol, r.source, r.destination)
            }
        }
    }
}

/// 流量过滤器，用于按状态码/主机/TLS 等维度过滤记录
#[derive(Debug, Clone, Default)]
pub struct TrafficFilter {
    pub status_filter: Option<u16>,
    pub search: Option<String>,
    pub tls_filter: Option<bool>,
}

impl TrafficFilter {
    pub fn matches(&self, record: &TrafficRecord) -> bool {
        if let Some(code) = self.status_filter {
            if !record.status_code().map_or(false, |s| s / 100 == code / 100) {
                return false;
            }
        }
        if self.tls_filter == Some(true) {
            if !record.as_proxy().map_or(false, |p| p.metadata.tls_enabled) {
                return false;
            }
        }
        if let Some(ref search) = self.search {
            let needle = search.trim().to_lowercase();
            if !needle.is_empty() && !Self::record_matches_search(record, &needle) {
                return false;
            }
        }
        true
    }

    pub fn apply_to_records(&self, records: &[Rc<TrafficRecord>]) -> Vec<Rc<TrafficRecord>> {
        records
            .iter()
            .filter(|record| self.matches(record))
            .cloned()
            .collect()
    }

    fn record_matches_search(record: &TrafficRecord, needle: &str) -> bool {
        let method = record.method().to_lowercase();
        let path = record.path().to_lowercase();
        let status = record
            .status_code()
            .map(|code| code.to_string())
            .unwrap_or_default();
        let host = record.host().unwrap_or("").to_lowercase();

        method.contains(needle)
            || path.contains(needle)
            || status.contains(needle)
            || host.contains(needle)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ViewMode {
    Tree,
    List,
}

#[derive(Debug, Clone)]
pub struct ContextMenuState {
    pub record_id: String,
    pub position: gpui::Point<gpui::Pixels>,
}

#[derive(Debug, Clone)]
pub struct TreeHost {
    pub host: String,
    pub records: Vec<Rc<TrafficRecord>>,
}

/// 为 TrafficRecord 生成稳定的标识字符串，用于树节点 ID
pub fn record_stable_id(record: &TrafficRecord) -> String {
    match record.as_proxy() {
        Some(proxy) => proxy.id.clone(),
        None => {
            let ts = record.raw().map(|r| r.timestamp.timestamp_millis()).unwrap_or(0);
            format!("{}_{}", record.source_type(), ts)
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

/// Body data persisted when full_persistence is enabled in DaoSettings.
#[derive(Serialize, Deserialize)]
struct PersistedBody {
    id: String,
    request_body: Option<String>,
    response_body: Option<String>,
}

/// Extracts a summary string from a BodyRecord, capped at 128KB.
fn body_summary(body: &proxy::BodyRecord) -> String {
    use proxy::BodyContent;
    match &body.content {
        BodyContent::Text(t) => {
            let limit = 131_072; // 128KB cap in bytes
            if t.len() > limit {
                // Use floor_char_boundary to avoid panicking on multi-byte UTF-8 boundary
                let safe_boundary = t.floor_char_boundary(limit);
                format!("{}{}", &t[..safe_boundary], "… [truncated]")
            } else {
                t.clone()
            }
        }
        BodyContent::Base64(_) => "[base64 body]".to_string(),
        BodyContent::Binary(b) => format!("[binary body, {} bytes]", b.len()),
        BodyContent::Empty => "[empty]".to_string(),
    }
}

const STORE_FILE: &str = "session_store.json";
const MAX_RECORDS: usize = 5000;

pub struct TrafficStore {
    records: Vec<Rc<TrafficRecord>>,
    persist_path: std::path::PathBuf,
    full_persistence: bool,
    dirty: bool,
    pub focus_host: Option<String>,
    pub selected_id: Option<String>,
    pub filter: TrafficFilter,
    pub view_mode: ViewMode,
    pub mode: NetworkMode,
    pub running: bool,
    pub active_tab: usize,
    pub context_menu: Option<ContextMenuState>,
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
            persist_path: path,
            full_persistence: DaoSettings::global(cx).full_persistence,
            dirty: false,
            focus_host: None,
            selected_id: None,
            filter: TrafficFilter::default(),
            view_mode: ViewMode::Tree,
            mode: NetworkMode::Proxy,
            running: false,
            active_tab: 0,
            context_menu: None,
        };

        cx.set_global::<TrafficStore>(store);

        cx.observe_global::<TrafficStore>(|cx| {
            let store = TrafficStore::global(cx);
            store.persist();
        })
        .detach();

        let mut traffic_rx = Service::global(cx).subscribe();
        cx.spawn(async move |cx: &mut AsyncApp| {
            loop {
                match traffic_rx.recv().await {
                    Ok(record) => {
                        if cx
                            .update(|cx| {
                                TrafficStore::global_mut(cx).add_traffic_record(record);
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(count)) => {
                        warn!("TrafficStore receiver lagged by {} records", count);
                    }
                    Err(broadcast::error::RecvError::Closed) => {
                        debug!("TrafficStore receiver closed");
                        break;
                    }
                }
            }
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
                    items
                        .into_iter()
                        .map(|p| {
                            let request = proxy::RequestRecord {
                                method: p.method,
                                uri: p.path.clone(),
                                scheme: None,
                                host: p.host,
                                path: p.path,
                                query: None,
                                headers: std::collections::HashMap::new(),
                                body: None,
                                content_type: None,
                                content_length: None,
                            };
                            let response = match p.status_code {
                                Some(code) => Some(proxy::ResponseRecord {
                                    status_code: code,
                                    status_text: String::new(),
                                    headers: std::collections::HashMap::new(),
                                    body: None,
                                    content_type: None,
                                    content_length: None,
                                }),
                                None => None,
                            };
                            let timing = proxy::TimingRecord {
                                start_time: p.start_time,
                                dns_end: None,
                                connect_end: None,
                                tls_end: None,
                                request_time: None,
                                ttfb: None,
                                response_time: None,
                                end_time: None,
                                total_duration_ms: None,
                            };
                            let metadata = proxy::MetadataRecord {
                                client_addr: String::new(),
                                server_addr: String::new(),
                                tls_enabled: p.tls_enabled,
                                tls_version: None,
                                cipher_suite: None,
                                http_version: String::new(),
                                tags: Vec::new(),
                                notes: None,
                            };
                            Rc::new(TrafficRecord::Proxy(proxy::TrafficRecord {
                                id: p.id,
                                request,
                                response,
                                timing,
                                metadata,
                            }))
                        })
                        .collect()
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
        // Always persist summaries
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
            if let Err(e) = std::fs::create_dir_all(parent) {
                warn!("Failed to create store directory {:?}: {}", parent, e);
                return;
            }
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

        // Full persistence: store bodies separately when enabled
        // This runs synchronously in the observer; body data is capped at 256KB per record
        // to avoid blocking the UI with large I/O operations.
        if !self.full_persistence {
            return;
        }

        let bodies_dir = self.persist_path.parent().map(|p| p.join("bodies"));
        if let Some(ref dir) = bodies_dir {
            if let Err(e) = std::fs::create_dir_all(dir) {
                warn!("Failed to create bodies directory {:?}: {}", dir, e);
                return;
            }
        }

        for record in self.records.iter().filter_map(|r| r.as_proxy()) {
            let body_data = PersistedBody {
                id: record.id.clone(),
                request_body: record
                    .request
                    .body
                    .as_ref()
                    .map(|b| body_summary(b)),
                response_body: record
                    .response
                    .as_ref()
                    .and_then(|r| r.body.as_ref())
                    .map(|b| body_summary(b)),
            };

            if let Some(ref dir) = bodies_dir {
                let path = dir.join(format!("{}.json", record.id));
                match serde_json::to_string(&body_data) {
                    Ok(json) => {
                        if json.len() > 262_144 {
                            // Skip if > 256KB to avoid I/O spikes
                            continue;
                        }
                        if let Err(e) = std::fs::write(&path, &json) {
                            warn!("Failed to persist body data for {}: {}", record.id, e);
                        }
                    }
                    Err(e) => {
                        warn!("Failed to serialize body data for {}: {}", record.id, e);
                    }
                }
            }
        }
    }

    pub fn add_traffic_record(&mut self, record: TrafficRecord) {
        self.records.insert(0, Rc::new(record));

        if self.records.len() > MAX_RECORDS {
            self.records.truncate(MAX_RECORDS);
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

    pub fn clear(&mut self) {
        self.records.clear();
        self.selected_id = None;
        self.filter = TrafficFilter::default();
        self.dirty = true;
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
        self.selected_id = None;
        self.dirty = true;
    }

    pub fn selected_record(&self) -> Option<Rc<TrafficRecord>> {
        self.selected_id
            .as_ref()
            .and_then(|id| {
                self.records.iter().find(|r| match r.as_ref() {
                    TrafficRecord::Proxy(p) => &p.id == id,
                    _ => false,
                })
            })
            .cloned()
    }

    pub fn filtered_records(&self) -> Vec<Rc<TrafficRecord>> {
        self.filter.apply_to_records(&self.records)
    }

    pub fn build_tree_data(&self, records: &[Rc<TrafficRecord>]) -> Vec<TreeHost> {
        let mut host_map: std::collections::BTreeMap<String, Vec<Rc<TrafficRecord>>> =
            std::collections::BTreeMap::new();
        for record in records {
            let host = record.host().unwrap_or("unknown").to_string();
            host_map.entry(host).or_default().push(record.clone());
        }
        host_map
            .into_iter()
            .map(|(host, records)| TreeHost { host, records })
            .collect()
    }

    pub fn select(&mut self, id: Option<String>) {
        self.selected_id = id;
    }

    pub fn set_filter_status(&mut self, code: Option<u16>) {
        self.filter.status_filter = code;
    }

    pub fn set_filter_tls(&mut self, tls: Option<bool>) {
        self.filter.tls_filter = tls;
    }

    pub fn set_filter_search(&mut self, query: Option<String>) {
        self.filter.search = query;
    }

    pub fn set_view(&mut self, mode: ViewMode) {
        self.view_mode = mode;
    }

    pub fn set_mode(&mut self, mode: NetworkMode) {
        self.mode = mode;
    }

    pub fn toggle_running(&mut self) {
        self.running = !self.running;
    }

    pub fn stop(&mut self) {
        self.running = false;
    }

    pub fn set_active_tab(&mut self, idx: usize) {
        self.active_tab = idx;
    }

    pub fn clear_all(&mut self) {
        self.records.clear();
        self.selected_id = None;
        self.filter = TrafficFilter::default();
        self.dirty = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proxy_record(
        method: &str,
        host: &str,
        path: &str,
        status_code: u16,
        tls_enabled: bool,
    ) -> Rc<TrafficRecord> {
        Rc::new(TrafficRecord::Proxy(proxy::TrafficRecord {
            id: format!("{}-{}-{}", method, host, status_code),
            request: proxy::RequestRecord {
                method: method.to_string(),
                uri: format!("https://{}{}", host, path),
                scheme: Some("https".to_string()),
                host: Some(host.to_string()),
                path: path.to_string(),
                query: None,
                headers: std::collections::HashMap::new(),
                body: None,
                content_type: None,
                content_length: None,
            },
            response: Some(proxy::ResponseRecord {
                status_code,
                status_text: String::new(),
                headers: std::collections::HashMap::new(),
                body: None,
                content_type: None,
                content_length: None,
            }),
            timing: proxy::TimingRecord {
                start_time: 0,
                dns_end: None,
                connect_end: None,
                tls_end: None,
                request_time: None,
                ttfb: None,
                response_time: None,
                end_time: None,
                total_duration_ms: None,
            },
            metadata: proxy::MetadataRecord {
                client_addr: String::new(),
                server_addr: String::new(),
                tls_enabled,
                tls_version: None,
                cipher_suite: None,
                http_version: "HTTP/1.1".to_string(),
                tags: Vec::new(),
                notes: None,
            },
        }))
    }

    #[test]
    fn traffic_filter_matches_status_families() {
        let records = vec![
            proxy_record("GET", "api.example.test", "/ok", 200, true),
            proxy_record("POST", "api.example.test", "/missing", 404, true),
            proxy_record("GET", "api.example.test", "/error", 503, false),
        ];

        let filter = TrafficFilter {
            status_filter: Some(400),
            search: None,
            tls_filter: None,
        };

        let matched = filter.apply_to_records(&records);
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].status_code(), Some(404));
    }

    #[test]
    fn traffic_filter_matches_https_records() {
        let records = vec![
            proxy_record("GET", "secure.example.test", "/ok", 200, true),
            proxy_record("GET", "plain.example.test", "/ok", 200, false),
        ];

        let filter = TrafficFilter {
            status_filter: None,
            search: None,
            tls_filter: Some(true),
        };

        let matched = filter.apply_to_records(&records);
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].host(), Some("secure.example.test"));
    }

    #[test]
    fn traffic_filter_search_is_case_insensitive_across_core_fields() {
        let records = vec![
            proxy_record("PATCH", "api.example.test", "/Users/Profile", 204, true),
            proxy_record("GET", "cdn.example.test", "/assets/app.js", 304, true),
            proxy_record("DELETE", "admin.example.test", "/sessions", 401, true),
        ];

        let host_filter = TrafficFilter {
            status_filter: None,
            search: Some("API.EXAMPLE".to_string()),
            tls_filter: None,
        };
        let path_filter = TrafficFilter {
            status_filter: None,
            search: Some("profile".to_string()),
            tls_filter: None,
        };
        let method_filter = TrafficFilter {
            status_filter: None,
            search: Some("delete".to_string()),
            tls_filter: None,
        };
        let status_filter = TrafficFilter {
            status_filter: None,
            search: Some("304".to_string()),
            tls_filter: None,
        };

        assert_eq!(host_filter.apply_to_records(&records).len(), 1);
        assert_eq!(path_filter.apply_to_records(&records).len(), 1);
        assert_eq!(method_filter.apply_to_records(&records).len(), 1);
        assert_eq!(status_filter.apply_to_records(&records).len(), 1);
    }
}
