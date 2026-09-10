use std::collections::HashMap;
use std::fmt;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tracing::{debug, info, warn};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NetworkMode {
    Pcap,
    Proxy,
    Vpn,
}

impl fmt::Display for NetworkMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NetworkMode::Pcap => write!(f, "pcap"),
            NetworkMode::Proxy => write!(f, "proxy"),
            NetworkMode::Vpn => write!(f, "vpn"),
        }
    }
}

impl NetworkMode {
    pub fn label(&self) -> &'static str {
        match self {
            NetworkMode::Pcap => "Pcap",
            NetworkMode::Proxy => "Proxy",
            NetworkMode::Vpn => "Vpn",
        }
    }
}

/// 通用原始流量记录（Pcap/VPN 共用）
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RawTraffic {
    /// Unix timestamp in milliseconds
    pub timestamp: i64,
    pub source: String,
    pub destination: String,
    pub protocol: String,
    pub size: u64,
    pub metadata: HashMap<String, String>,
    #[serde(default)]
    pub raw_bytes: Vec<u8>,
    #[serde(default)]
    pub captured_length: u64,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default)]
    pub layers: Vec<ProtocolLayer>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProtocolLayer {
    pub name: String,
    pub summary: String,
    pub offset: usize,
    pub length: usize,
    pub fields: Vec<PacketField>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PacketField {
    pub name: String,
    pub value: String,
    pub offset: usize,
    pub length: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TrafficRecord {
    Pcap(RawTraffic),
    Proxy(Box<proxy::TrafficRecord>),
    Vpn(RawTraffic),
}

impl TrafficRecord {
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

    pub fn as_proxy(&self) -> Option<&proxy::TrafficRecord> {
        match self {
            TrafficRecord::Proxy(record) => Some(record.as_ref()),
            _ => None,
        }
    }

    pub fn host(&self) -> Option<&str> {
        match self {
            TrafficRecord::Proxy(record) => record.request.host.as_deref(),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrafficListRecord {
    pub id: String,
    #[serde(rename = "type")]
    pub record_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub method: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_code: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tls_enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub response_size: Option<u64>,
    pub title: String,
    pub protocol: String,
    pub source_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tunnel_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub inspection_mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub graphql_operation: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ws_frame: Option<proxy::websocket::WsFrame>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub ws_frames: Vec<proxy::websocket::WsFrame>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw: Option<RawTraffic>,
}

impl TrafficListRecord {
    pub fn from_record(record: &TrafficRecord) -> Self {
        match record {
            TrafficRecord::Proxy(record) => Self::from_proxy(record),
            TrafficRecord::Pcap(raw) => Self::from_raw("Pcap", "pcap", raw),
            TrafficRecord::Vpn(raw) => Self::from_raw("Vpn", "vpn", raw),
        }
    }

    fn from_proxy(record: &proxy::TrafficRecord) -> Self {
        let source_type = if matches!(record.metadata.source, proxy::TrafficSource::Tunnel)
            || record.metadata.device_id.is_some()
        {
            "tunnel"
        } else {
            "proxy"
        };
        Self {
            id: record.id.clone(),
            record_type: "Proxy".to_string(),
            method: Some(record.request.method.clone()),
            path: Some(record.request.path.clone()),
            url: Some(record.request.uri.clone()),
            host: record.request.host.clone(),
            status_code: record
                .response
                .as_ref()
                .map(|response| response.status_code),
            tls_enabled: Some(record.metadata.tls_enabled),
            duration_ms: record.timing.total_duration_ms,
            response_size: record
                .response
                .as_ref()
                .and_then(|response| response.content_length)
                .or_else(|| {
                    record
                        .response
                        .as_ref()
                        .and_then(|response| response.body.as_ref().map(|body| body.size as u64))
                }),
            title: record
                .request
                .host
                .clone()
                .unwrap_or_else(|| record.request.path.clone()),
            protocol: if record.metadata.tls_enabled {
                "HTTPS".to_string()
            } else {
                "HTTP".to_string()
            },
            source_type: source_type.to_string(),
            device_id: record.metadata.device_id.clone(),
            device_name: record.metadata.device_name.clone(),
            tunnel_type: record
                .metadata
                .tunnel_type
                .and_then(|value| serde_json::to_value(value).ok())
                .and_then(|value| value.as_str().map(str::to_string)),
            inspection_mode: record
                .metadata
                .inspection_mode
                .and_then(|value| serde_json::to_value(value).ok())
                .and_then(|value| value.as_str().map(str::to_string)),
            graphql_operation: detect_graphql_operation(record),
            ws_frame: record.ws_frame.clone(),
            ws_frames: record.ws_frames.clone(),
            raw: None,
        }
    }

    fn from_raw(record_type: &str, source_type: &str, raw: &RawTraffic) -> Self {
        Self {
            id: format!("raw_{}", raw.timestamp),
            record_type: record_type.to_string(),
            method: None,
            path: None,
            url: None,
            host: None,
            status_code: None,
            tls_enabled: None,
            duration_ms: None,
            response_size: Some(raw.size),
            title: if raw.destination.is_empty() {
                raw.protocol.clone()
            } else {
                raw.destination.clone()
            },
            protocol: raw.protocol.clone(),
            source_type: source_type.to_string(),
            device_id: None,
            device_name: None,
            tunnel_type: None,
            inspection_mode: None,
            graphql_operation: None,
            ws_frame: None,
            ws_frames: Vec::new(),
            raw: Some(raw.clone()),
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

fn detect_graphql_operation(record: &proxy::TrafficRecord) -> Option<String> {
    let content_type = record.request.content_type.as_deref().unwrap_or_default();
    let path = record.request.path.as_str();
    if !content_type.contains("graphql") && !path.to_ascii_lowercase().contains("graphql") {
        return None;
    }
    let Some(body) = record.request.body.as_ref() else {
        return Some("GraphQL".to_string());
    };
    let proxy::BodyContent::Text(text) = &body.content else {
        return Some("GraphQL".to_string());
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(text) else {
        return Some("GraphQL".to_string());
    };
    let operation_name = value
        .get("operationName")
        .and_then(|value| value.as_str())
        .filter(|value| !value.is_empty() && *value != "null");
    let query = value
        .get("query")
        .and_then(|value| value.as_str())
        .unwrap_or("");
    let kind = if query.trim_start().starts_with("mutation") {
        "Mutation"
    } else if query.trim_start().starts_with("subscription") {
        "Subscription"
    } else {
        "Query"
    };
    operation_name
        .map(|name| format!("{kind}: {name}"))
        .or_else(|| Some("GraphQL".to_string()))
}

/// 流量过滤器，用于按状态码/主机/TLS 等维度过滤记录
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TrafficFilter {
    pub status_filter: Option<u16>,
    pub search: Option<String>,
    pub tls_filter: Option<bool>,
}

impl TrafficFilter {
    pub fn matches(&self, record: &TrafficRecord) -> bool {
        if let Some(code) = self.status_filter {
            if !record
                .status_code()
                .map_or(false, |s| s / 100 == code / 100)
            {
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

    pub fn apply_to_records(&self, records: &[Arc<TrafficRecord>]) -> Vec<Arc<TrafficRecord>> {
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

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PersistedRecord {
    id: String,
    method: String,
    host: Option<String>,
    path: String,
    status_code: Option<u16>,
    tls_enabled: bool,
    start_time: u64,
    #[serde(default)]
    detail: Option<proxy::TrafficRecord>,
}

pub(crate) const SESSION_STORE_FILE: &str = "session_store.json";
const STORE_FILE: &str = SESSION_STORE_FILE;
const MAX_RECORDS: usize = 5000;
/// Retained byte budget for the in-memory capture window (256 MiB). Count
/// alone cannot bound memory when a few responses are multi-megabyte, so the
/// store evicts on whichever limit is reached first. See docs/memory-budget.md.
const MAX_TRAFFIC_MEMORY_BYTES: usize = 256 * 1024 * 1024;

pub struct TrafficStore {
    records: Vec<Arc<TrafficRecord>>,
    /// Rolling approximate retained bytes of `records`; kept in sync on insert
    /// and eviction so trimming needs no re-serialization or full rescan.
    retained_bytes: usize,
    persist_path: std::path::PathBuf,
    full_persistence: bool,
}

impl TrafficStore {
    fn settings_path() -> std::path::PathBuf {
        crate::settings::config_dir().join(STORE_FILE)
    }

    pub fn new_with_persistence(full_persistence: bool) -> Self {
        // config_dir() performs one-time migration of state written by earlier
        // builds (XDG location on macOS, and the original vendored Zed
        // location) on first access.
        let path = Self::settings_path();
        // Summary-only sessions cannot provide headers or bodies in the detail
        // inspector. Only restore sessions when full persistence is requested.
        let records = if full_persistence {
            Self::load_persisted(&path)
        } else {
            Vec::new()
        };
        let retained_bytes = records
            .iter()
            .map(|record| record_memory_estimate(record.as_ref()))
            .sum();

        let store = Self {
            records,
            retained_bytes,
            persist_path: path,
            full_persistence,
        };

        info!(
            "TrafficStore initialized with {} records (~{} bytes retained)",
            store.records.len(),
            store.retained_bytes
        );
        store
    }

    pub fn set_full_persistence(&mut self, full_persistence: bool) {
        self.full_persistence = full_persistence;
    }

    fn load_persisted(path: &std::path::Path) -> Vec<Arc<TrafficRecord>> {
        match std::fs::read_to_string(path) {
            Ok(json) => match serde_json::from_str::<Vec<PersistedRecord>>(&json) {
                Ok(items) => {
                    let records: Vec<_> = items
                        .into_iter()
                        .filter_map(|persisted| persisted.detail)
                        .map(|detail| Arc::new(TrafficRecord::Proxy(Box::new(detail))))
                        .collect();
                    info!(
                        "Loaded {} complete traffic records from {:?}",
                        records.len(),
                        path
                    );
                    records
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
                    detail: self.full_persistence.then(|| record.as_ref().clone()),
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
    }

    pub fn add_traffic_record(&mut self, record: TrafficRecord) {
        self.retained_bytes = self
            .retained_bytes
            .saturating_add(record_memory_estimate(&record));
        self.records.insert(0, Arc::new(record));

        self.enforce_retention_limits();

        if self.full_persistence {
            self.persist();
        }

        if tracing::enabled!(tracing::Level::DEBUG) && self.records.len() % 256 == 0 {
            debug!(
                "TrafficStore: {} records (~{} bytes retained)",
                self.records.len(),
                self.retained_bytes
            );
        }
    }

    /// Drop oldest records (from the tail) until both the count cap and the
    /// retained-byte budget are satisfied. A single oversize record is always
    /// retained at the front so the newest event stays visible; the budget is
    /// therefore a window target rather than a hard per-insert ceiling.
    fn enforce_retention_limits(&mut self) {
        while self.records.len() > MAX_RECORDS || self.retained_bytes > MAX_TRAFFIC_MEMORY_BYTES {
            // Never evict the single newest record.
            if self.records.len() <= 1 {
                break;
            }
            let Some(evicted) = self.records.pop() else {
                break;
            };
            self.retained_bytes = self
                .retained_bytes
                .saturating_sub(record_memory_estimate(evicted.as_ref()));
        }
    }

    pub fn records(&self) -> &[Arc<TrafficRecord>] {
        &self.records
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// Approximate retained heap cost of the in-memory window in bytes. Exposed
    /// for tests and future memory/observability endpoints.
    #[allow(dead_code)]
    pub fn retained_bytes(&self) -> usize {
        self.retained_bytes
    }

    pub fn get_by_id(&self, id: &str) -> Option<&Arc<TrafficRecord>> {
        self.records.iter().find(|r| match r.as_ref() {
            TrafficRecord::Proxy(p) => p.id == id,
            _ => false,
        })
    }

    pub fn update_notes(&mut self, id: &str, notes: String) -> anyhow::Result<()> {
        let record = self
            .records
            .iter_mut()
            .find(|record| matches!(record.as_ref(), TrafficRecord::Proxy(proxy) if proxy.id == id))
            .ok_or_else(|| anyhow::anyhow!("Proxy traffic record not found: {id}"))?;
        let TrafficRecord::Proxy(proxy) = Arc::make_mut(record) else {
            anyhow::bail!("Traffic notes are only supported for proxy records");
        };
        proxy.metadata.notes = (!notes.is_empty()).then_some(notes);
        if self.full_persistence {
            self.persist();
        }
        Ok(())
    }

    pub fn clear(&mut self) {
        self.records.clear();
        self.retained_bytes = 0;
        if self.full_persistence {
            self.persist();
        }
    }

    pub fn load_mock_data(&mut self) {
        use proxy::mock::create_mock_traffic_records;
        let records = create_mock_traffic_records();
        info!(
            "Loading {} mock traffic records for UI testing",
            records.len()
        );
        for record in records {
            let record = TrafficRecord::Proxy(Box::new(record));
            self.retained_bytes = self
                .retained_bytes
                .saturating_add(record_memory_estimate(&record));
            self.records.push(Arc::new(record));
        }
        self.enforce_retention_limits();
    }
}

/// Approximate retained heap cost of either record kind. Proxy records use the
/// engine body/header accounting; raw packet records count their captured
/// bytes, layers and metadata. Used by the store byte budget only.
fn record_memory_estimate(record: &TrafficRecord) -> usize {
    match record {
        TrafficRecord::Proxy(proxy) => proxy.retained_memory_bytes(),
        TrafficRecord::Pcap(raw) | TrafficRecord::Vpn(raw) => {
            const PER_PACKET_OVERHEAD: usize = 1024;
            let mut total = PER_PACKET_OVERHEAD + raw.raw_bytes.capacity();
            total += raw.source.len() + raw.destination.len() + raw.protocol.len();
            for (key, value) in &raw.metadata {
                total += key.len() + value.len();
            }
            for layer in &raw.layers {
                total += layer.name.len() + layer.summary.len();
                for field in &layer.fields {
                    total += field.name.len() + field.value.len();
                }
            }
            total
        }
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
    ) -> Arc<TrafficRecord> {
        Arc::new(TrafficRecord::Proxy(Box::new(proxy::TrafficRecord {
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
                body_omitted: false,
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
                source: proxy::TrafficSource::Proxy,
                client_addr: String::new(),
                server_addr: String::new(),
                tls_enabled,
                tls_version: None,
                cipher_suite: None,
                http_version: "HTTP/1.1".to_string(),
                tags: Vec::new(),
                notes: None,
                device_id: None,
                device_name: None,
                connection_id: None,
                tunnel_type: None,
                inspection_mode: None,
            },
            ws_frame: None,
            ws_frames: Vec::new(),
        })))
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

    #[test]
    fn traffic_store_uses_configured_persistence_mode() {
        let ephemeral_store = TrafficStore::new_with_persistence(false);
        assert_eq!(ephemeral_store.len(), 0);

        let mut store = TrafficStore::new_with_persistence(true);
        assert!(store.full_persistence);

        store.set_full_persistence(false);
        assert!(!store.full_persistence);
    }

    #[test]
    fn traffic_detail_preserves_serialized_response_body() {
        let mut record = match proxy_record("GET", "api.example.test", "/payload", 200, true)
            .as_ref()
            .clone()
        {
            TrafficRecord::Proxy(record) => record,
            _ => panic!("proxy_record should create a proxy detail"),
        };
        let response = record
            .response
            .as_mut()
            .expect("proxy detail should contain a response");
        response.content_type = Some("application/json".to_string());
        response.body = Some(proxy::BodyRecord::new_text(
            r#"{"captured":true}"#.to_string(),
            false,
        ));
        let id = record.id.clone();

        let mut store = TrafficStore::new_with_persistence(false);
        store.add_traffic_record(TrafficRecord::Proxy(record));
        let detail = store
            .get_by_id(&id)
            .expect("detail should be addressable by id");
        let serialized = serde_json::to_value(detail.as_ref()).expect("detail should serialize");

        assert_eq!(serialized["response"]["body"]["content"]["type"], "Text");
        assert_eq!(
            serialized["response"]["body"]["content"]["data"],
            r#"{"captured":true}"#,
        );
    }

    #[test]
    fn traffic_list_record_omits_full_proxy_detail() {
        let mut record = match proxy_record("GET", "api.example.test", "/payload", 200, true)
            .as_ref()
            .clone()
        {
            TrafficRecord::Proxy(record) => record,
            _ => panic!("proxy_record should create a proxy detail"),
        };
        let response = record
            .response
            .as_mut()
            .expect("proxy detail should contain a response");
        response.body = Some(proxy::BodyRecord::new_text(
            r#"{"large":true}"#.to_string(),
            false,
        ));
        response.content_length = Some(14);

        let summary = TrafficListRecord::from_record(&TrafficRecord::Proxy(Box::new(
            record.as_ref().clone(),
        )));
        let serialized = serde_json::to_value(summary).expect("summary should serialize");

        assert_eq!(serialized["type"], "Proxy");
        assert_eq!(serialized["statusCode"], 200);
        assert_eq!(serialized["responseSize"], 14);
        assert!(serialized.get("request").is_none());
        assert!(serialized.get("response").is_none());
        assert!(serialized.get("body").is_none());
    }

    #[test]
    fn traffic_notes_update_proxy_metadata_and_reject_missing_ids() {
        let record = proxy_record("GET", "api.example.test", "/notes", 200, true);
        let id = match record.as_ref() {
            TrafficRecord::Proxy(record) => record.id.clone(),
            _ => unreachable!(),
        };
        let mut store = TrafficStore::new_with_persistence(false);
        store.add_traffic_record(record.as_ref().clone());

        store
            .update_notes(&id, "Investigate caching".to_string())
            .expect("save notes");

        let notes = store
            .get_by_id(&id)
            .and_then(|record| record.as_proxy())
            .and_then(|record| record.metadata.notes.as_deref());
        assert_eq!(notes, Some("Investigate caching"));
        assert!(store.update_notes("missing", "note".to_string()).is_err());
    }

    fn owned_proxy_record(id: &str, response_body_len: usize) -> TrafficRecord {
        let mut record = match proxy_record("GET", "big.example.test", "/", 200, true)
            .as_ref()
            .clone()
        {
            TrafficRecord::Proxy(boxed) => *boxed,
            TrafficRecord::Pcap(_) | TrafficRecord::Vpn(_) => unreachable!(),
        };
        record.id = id.to_string();
        if response_body_len > 0 {
            if let Some(response) = record.response.as_mut() {
                response.body = Some(proxy::BodyRecord::new_binary(
                    vec![0u8; response_body_len],
                    false,
                ));
            }
        }
        TrafficRecord::Proxy(Box::new(record))
    }

    #[test]
    fn store_evicts_oldest_when_byte_budget_exceeded() {
        let mut store = TrafficStore::new_with_persistence(false);
        // Each record carries ~64 MiB; two of them exceed the 256 MiB budget
        // only after the fourth, so the window must shrink well before the
        // 5000-record count cap matters.
        let chunk = 64 * 1024 * 1024;
        for index in 0..8 {
            store.add_traffic_record(owned_proxy_record(&format!("r{index}"), chunk));
        }
        // 4 * 64 MiB = 256 MiB is the boundary; newest record is always kept.
        assert!(store.len() <= 4, "len={}", store.len());
        assert!(store.len() >= 2);
        // Newest record survives; oldest was evicted.
        assert!(store.get_by_id("r7").is_some());
        assert!(store.get_by_id("r0").is_none());
        assert!(store.retained_bytes() <= MAX_TRAFFIC_MEMORY_BYTES + chunk);
    }

    #[test]
    fn store_always_keeps_newest_oversize_record() {
        let mut store = TrafficStore::new_with_persistence(false);
        // A single record larger than the whole budget stays visible rather
        // than producing an empty list.
        store.add_traffic_record(owned_proxy_record("huge", 300 * 1024 * 1024));
        assert_eq!(store.len(), 1);
        assert!(store.get_by_id("huge").is_some());
    }

    #[test]
    fn store_clear_resets_retained_bytes() {
        let mut store = TrafficStore::new_with_persistence(false);
        store.add_traffic_record(owned_proxy_record("r0", 1024));
        assert!(store.retained_bytes() > 0);
        store.clear();
        assert_eq!(store.len(), 0);
        assert_eq!(store.retained_bytes(), 0);
    }
}
