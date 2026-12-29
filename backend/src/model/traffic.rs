use std::collections::{HashMap, HashSet};
use std::fmt;
use std::io::{BufWriter, Write};
use std::sync::Arc;

use anyhow::Context;
use serde::{Deserialize, Serialize, Serializer};
use tracing::{debug, info, warn};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NetworkMode {
    #[serde(alias = "pcap")]
    Capture,
    Proxy,
    Vpn,
}

impl fmt::Display for NetworkMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            NetworkMode::Capture => write!(f, "capture"),
            NetworkMode::Proxy => write!(f, "proxy"),
            NetworkMode::Vpn => write!(f, "vpn"),
        }
    }
}

impl NetworkMode {
    pub fn label(&self) -> &'static str {
        match self {
            NetworkMode::Capture => "Capture",
            NetworkMode::Proxy => "Proxy",
            NetworkMode::Vpn => "Vpn",
        }
    }
}

// Reserved by the store so a cloned detail projects back to the same row.
const CAPTURE_ID: &str = "qianlier.capture_id";

/// 通用原始流量记录（Capture/VPN 共用）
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
    #[serde(alias = "pcap")]
    Capture(RawTraffic),
    Proxy(Box<proxy::TrafficRecord>),
    Vpn(RawTraffic),
}

impl TrafficRecord {
    pub fn as_proxy(&self) -> Option<&proxy::TrafficRecord> {
        match self {
            TrafficRecord::Proxy(record) => Some(record.as_ref()),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrafficListRecord {
    #[serde(skip)]
    pub measurement: super::measurement::Measurement,
    #[serde(skip)]
    pub http_version: String,
    // Native-only sort and filter keys. Keep legacy serialized snapshots stable.
    #[serde(skip)]
    pub start_time: u64,
    #[serde(skip)]
    pub relay_finished: bool,
    #[serde(skip)]
    pub tunnel_error: bool,
    /// Trusted native CONNECT stage shared by hot and cold projections. Not
    /// serialized, so the frozen list DTO stays unchanged.
    #[serde(skip)]
    pub connection_stage: super::status::ConnectionStage,
    #[serde(skip)]
    pub tags: Vec<String>,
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
    /// Origin record id for replay children (drives UI thread aggregation).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub replay_of: Option<String>,
    /// Stable id of the local application that opened the connection:
    /// bundle id for packaged macOS apps, otherwise `pid:<pid>`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_id: Option<String>,
    /// Human-readable application name for the originating app.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub app_label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ws_frame: Option<proxy::websocket::WsFrame>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub ws_frames: Vec<proxy::websocket::WsFrame>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub raw: Option<RawTraffic>,
}

/// A live relay replaces the provisional CONNECT/101 exactly once. This
/// flag also lets the native selection notice a terminal cold revision
/// without paging payloads in during normal list refreshes.
pub fn is_relay_update(record: &proxy::TrafficRecord) -> bool {
    if record
        .timing
        .network
        .as_ref()
        .is_some_and(|n| n.finished_stream)
    {
        return true;
    }
    if record.metadata.source != proxy::TrafficSource::Proxy {
        return false;
    }
    match record.request.method.as_str() {
        "CONNECT" => {
            record.metadata.connection_id.as_deref() == Some(record.id.as_str())
                && (record.metadata.inspection_mode == Some(proxy::InspectionMode::HttpsMitm)
                    || record
                        .response
                        .as_ref()
                        .is_some_and(|r| r.status_code == 525))
        }
        "GET" => {
            record
                .response
                .as_ref()
                .is_some_and(|r| r.status_code == 101)
                && (!record.ws_frames.is_empty()
                    || record
                        .metadata
                        .tags
                        .iter()
                        .any(|tag| tag == "ws-capture-incomplete"))
        }
        _ => false,
    }
}

impl TrafficListRecord {
    pub fn from_record(record: &TrafficRecord) -> Self {
        match record {
            TrafficRecord::Proxy(record) => Self::from_proxy(record, true),
            TrafficRecord::Capture(raw) => {
                Self::from_raw("Capture", "capture", raw, record_id(record))
            }
            TrafficRecord::Vpn(raw) => Self::from_raw("Vpn", "vpn", raw, None),
        }
    }

    fn from_proxy(record: &proxy::TrafficRecord, include_frames: bool) -> Self {
        let source_type = if matches!(record.metadata.source, proxy::TrafficSource::Tunnel)
            || record.metadata.device_id.is_some()
        {
            "tunnel"
        } else {
            "proxy"
        };
        Self {
            measurement: super::measurement::Measurement::from_record(record),
            http_version: record.metadata.http_version.clone(),
            start_time: record.timing.start_time,
            relay_finished: is_relay_update(record),
            tunnel_error: record.request.method == "CONNECT"
                && record
                    .response
                    .as_ref()
                    .is_some_and(|r| r.headers.contains_key("X-Qianlier-Tunnel-Error")),
            connection_stage: super::status::ConnectionStage::from_proxy(record),
            tags: record.metadata.tags.clone(),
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
                .and_then(|response| response.transferred_body_size(&record.request.method)),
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
            replay_of: record.metadata.replay_of.clone(),
            app_id: record.metadata.source_app.as_ref().map(|app| {
                app.bundle_id
                    .clone()
                    .unwrap_or_else(|| format!("pid:{}", app.pid.unwrap_or(0)))
            }),
            app_label: record
                .metadata
                .source_app
                .as_ref()
                .and_then(|app| app.name.clone()),
            ws_frame: if include_frames {
                record.ws_frame.clone()
            } else {
                None
            },
            ws_frames: if include_frames {
                record.ws_frames.clone()
            } else {
                Vec::new()
            },
            raw: None,
        }
    }

    fn from_raw(record_type: &str, source_type: &str, raw: &RawTraffic, id: Option<&str>) -> Self {
        Self {
            measurement: Default::default(),
            http_version: String::new(),
            start_time: 0,
            relay_finished: false,
            tunnel_error: false,
            connection_stage: Default::default(),
            tags: Vec::new(),
            // Unstored packets and VPN records retain the timestamp-only label.
            id: id
                .map(str::to_owned)
                .unwrap_or_else(|| format!("raw_{}", raw.timestamp)),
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
            replay_of: None,
            app_id: None,
            app_label: None,
            ws_frame: None,
            ws_frames: Vec::new(),
            raw: Some(raw.clone()),
        }
    }
}

impl fmt::Display for TrafficRecord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TrafficRecord::Capture(r) => {
                write!(
                    f,
                    "[Capture/{}] {} → {}",
                    r.protocol, r.source, r.destination
                )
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
    /// Filter at the list-summary level, used when combining hot full records
    /// with cold paged-out rows. Only fields carried by the summary
    /// (method/path/host/status/title/tls) participate.
    pub fn matches_summary(&self, record: &TrafficListRecord) -> bool {
        if let Some(code) = self.status_filter {
            if !record
                .status_code
                .map_or(false, |status| status / 100 == code / 100)
            {
                return false;
            }
        }
        if self.tls_filter == Some(true) && record.tls_enabled != Some(true) {
            return false;
        }
        if let Some(search) = &self.search {
            let needle = search.trim().to_lowercase();
            if needle.is_empty() {
                return true;
            }
            let method = record.method.as_deref().unwrap_or("").to_lowercase();
            let path = record.path.as_deref().unwrap_or("").to_lowercase();
            let host = record.host.as_deref().unwrap_or("").to_lowercase();
            let title = record.title.to_lowercase();
            let status = record
                .status_code
                .map(|code| code.to_string())
                .unwrap_or_default();
            return method.contains(&needle)
                || path.contains(&needle)
                || host.contains(&needle)
                || title.contains(&needle)
                || status.contains(&needle);
        }
        true
    }
}

// One wire format for owned restores and borrowed snapshot rows.
#[derive(Serialize, Deserialize)]
struct PersistedRecord<Text = String, Detail = proxy::TrafficRecord> {
    id: Text,
    method: Text,
    host: Option<Text>,
    path: Text,
    status_code: Option<u16>,
    tls_enabled: bool,
    start_time: u64,
    detail: Option<Detail>,
}

const SNAPSHOT_BUFFER_BYTES: usize = 128 * 1024;
pub(crate) const SESSION_STORE_FILE: &str = "session_store.json";
const STORE_FILE: &str = SESSION_STORE_FILE;
const MAX_RECORDS: usize = 5000;
/// Retained byte budget for the hot in-memory capture window (256 MiB). Count
/// alone cannot bound memory when a few responses are multi-megabyte, so the
/// store evicts on whichever limit is reached first. See docs/memory-budget.md.
const MAX_TRAFFIC_MEMORY_BYTES: usize = 256 * 1024 * 1024;
/// Maximum number of cold-tier summary rows retained in memory. Each is a
/// body-less [`TrafficListRecord`] (~hundreds of bytes), so this bounds the
/// cold summary list while the full records live on disk.
const MAX_COLD_RECORDS: usize = 50_000;

#[derive(Clone, Copy, PartialEq, Eq)]
enum RecordOrigin {
    Session,
    Live,
}

pub struct TrafficStore {
    // A cleared dataset may subsequently import the same proxy IDs.
    generation: u64,
    /// Hot tier: full records, newest first, byte+count bounded.
    hot: Vec<Arc<TrafficRecord>>,
    /// Rolling approximate retained bytes of `hot`.
    hot_bytes: usize,
    /// Cold tier: body-less summaries, newest first, for records whose full
    /// payload (including bodies) has been spilled to disk.
    cold: Vec<TrafficListRecord>,
    /// Avoid scanning up to 50k summaries on every new proxy arrival.
    cold_ids: HashSet<String>,
    /// Disk store for full cold records; `None` when body spill is disabled.
    spill: Option<super::spill::BodySpillStore>,
    /// Never reset on clear: stale selections must not resolve to new packets.
    capture_sequence: u64,
    config_dir: std::path::PathBuf,
    full_persistence: bool,
}

fn memory_only_replay(record: &proxy::TrafficRecord) -> bool {
    record.metadata.replay_of.is_some() && record.metadata.client_addr == "replay"
}

impl TrafficStore {
    #[cfg(feature = "test-support")]
    pub(crate) fn for_ui_tests() -> Self {
        Self::new_in(std::path::Path::new(""), false, false)
    }

    /// Construct the store. When `body_spill` is enabled, records leaving the
    /// hot window keep a cold summary in memory and their full payload is
    /// paged out to a local SQLite cache, extending history without growing
    /// resident memory.
    pub fn new(full_persistence: bool, body_spill: bool) -> Self {
        // config_dir() performs one-time migration of state written by earlier
        // builds (XDG location on macOS, and the original vendored Zed
        // location) on first access.
        Self::new_in(&crate::settings::config_dir(), full_persistence, body_spill)
    }

    /// Keep session and spill files in an explicit directory, including when
    /// spill is enabled later.
    pub fn new_in(dir: &std::path::Path, full_persistence: bool, body_spill: bool) -> Self {
        let path = dir.join(STORE_FILE);
        // Summary-only sessions cannot provide headers or bodies in the detail
        // inspector. Only restore sessions when full persistence is requested.
        let hot = if full_persistence {
            Self::load_persisted(&path)
        } else {
            Vec::new()
        };
        let hot_bytes = hot
            .iter()
            .map(|record| record_memory_estimate(record.as_ref()))
            .sum();

        let mut store = Self {
            generation: 0,
            hot,
            hot_bytes,
            cold: Vec::new(),
            cold_ids: HashSet::new(),
            spill: None,
            capture_sequence: 0,
            config_dir: dir.to_owned(),
            full_persistence,
        };
        store.set_body_spill(body_spill);
        // Restore in file order, without rewriting the source session. The
        // spill store must be available before trimming a legacy window.
        store.enforce_retention_limits(RecordOrigin::Session);
        // collect() can reuse the much larger PersistedRecord allocation.
        // Leave room for the next insert before eviction, even at the cap.
        store.hot.shrink_to(MAX_RECORDS + 1);

        info!(
            "TrafficStore initialized with {} hot records (~{} bytes retained), body_spill={}",
            store.hot.len(),
            store.hot_bytes,
            store.spill.is_some()
        );
        store
    }

    pub fn set_full_persistence(&mut self, full_persistence: bool) {
        self.full_persistence = full_persistence;
    }

    /// Enable or disable body spill at runtime (Settings toggle). Enabling
    /// lazily opens the disk cache; disabling drops the cold tier and clears
    /// the spilled rows so no on-disk data remains behind.
    pub fn set_body_spill(&mut self, enabled: bool) {
        if enabled == self.spill.is_some() {
            return;
        }
        if enabled {
            match super::spill::BodySpillStore::open(
                &self.config_dir,
                MAX_COLD_RECORDS,
                super::spill::DEFAULT_RETENTION_DAYS,
            ) {
                Ok(store) => self.spill = Some(store),
                Err(error) => {
                    warn!("Failed to enable body spill, staying hot-only: {error}");
                }
            }
        } else {
            if let Some(spill) = &self.spill {
                if let Err(error) = spill.clear() {
                    warn!("Failed to clear body spill on disable: {error}");
                }
            }
            self.spill = None;
            self.cold.clear();
            self.cold_ids.clear();
        }
    }

    fn load_persisted(path: &std::path::Path) -> Vec<Arc<TrafficRecord>> {
        match std::fs::read_to_string(path) {
            Ok(json) => match serde_json::from_str::<Vec<PersistedRecord>>(&json) {
                Ok(items) => {
                    // A session is newest first. An older duplicate must
                    // neither consume budget nor overwrite the newer detail.
                    let mut seen = HashSet::new();
                    let records: Vec<_> = items
                        .into_iter()
                        .filter_map(|persisted| persisted.detail)
                        .filter(|detail| seen.insert(detail.id.clone()))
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
                    warn!(
                        line = e.line(),
                        column = e.column(),
                        "Failed to parse session store"
                    );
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
        if let Err(error) = self.write_snapshot() {
            warn!("Failed to persist session: {error:#}");
        }
    }

    fn write_snapshot(&self) -> anyhow::Result<()> {
        std::fs::create_dir_all(&self.config_dir).context("create session directory")?;
        // Private by default (0600 on Unix), on the same filesystem as the target.
        let temporary = tempfile::NamedTempFile::new_in(&self.config_dir)
            .context("create temporary session file")?;
        let records = self
            .hot
            .iter()
            .filter_map(|row| row.as_proxy())
            // Replay drafts, explicit credentials and echoed payloads stay in memory.
            .filter(|record| !memory_only_replay(record))
            .map(|record| PersistedRecord {
                id: record.id.as_str(),
                method: record.request.method.as_str(),
                host: record.request.host.as_deref(),
                path: record.request.path.as_str(),
                status_code: record.response.as_ref().map(|res| res.status_code),
                tls_enabled: record.metadata.tls_enabled,
                start_time: record.timing.start_time,
                detail: self.full_persistence.then_some(record),
            });

        {
            let mut writer = BufWriter::with_capacity(SNAPSHOT_BUFFER_BYTES, temporary.as_file());
            serde_json::Serializer::pretty(&mut writer)
                .collect_seq(records)
                // A serde error message can include session content.
                .map_err(|error| match error.io_error_kind() {
                    Some(kind) => anyhow::anyhow!("write session: {kind}"),
                    None => anyhow::anyhow!("serialize session"),
                })?;
            writer.flush().context("flush session")?;
        }
        temporary
            .persist(self.config_dir.join(STORE_FILE))
            .map_err(|error| error.error)
            .context("replace session")?;
        Ok(())
    }

    pub fn add_traffic_record(&mut self, record: TrafficRecord) {
        self.add_traffic_records([record]);
    }

    /// Apply a validated batch in arrival order, enforcing retention per row.
    /// Publish only the final hot window while the caller still holds the lock.
    pub(crate) fn add_traffic_records(&mut self, records: impl IntoIterator<Item = TrafficRecord>) {
        let mut changed = false;
        for record in records {
            changed |= self.insert_record(record);
        }
        if changed && self.full_persistence {
            self.persist();
        }
    }

    fn insert_record(&mut self, mut record: TrafficRecord) -> bool {
        // Each packet arrival is distinct, even when a timestamp, payload or
        // previously assigned id is repeated. Assign before byte accounting.
        if let TrafficRecord::Capture(raw) = &mut record {
            self.capture_sequence += 1;
            raw.metadata.insert(
                CAPTURE_ID.to_owned(),
                format!("raw_{}_{}", raw.timestamp, self.capture_sequence),
            );
        }

        // Proxy replay and its relay can deliver the same record twice.
        let existing = record.as_proxy().and_then(|incoming| {
            self.hot
                .iter()
                .position(|item| item.as_proxy().is_some_and(|proxy| proxy.id == incoming.id))
        });
        // Only a live relay publishes terminal updates. Do not restore
        // sessions cleared or pruned while a connection was still open.
        if let TrafficRecord::Proxy(next) = &mut record {
            let incomplete = next
                .metadata
                .tags
                .iter()
                .any(|tag| tag == "ws-capture-incomplete");
            if is_relay_update(next) {
                let stored;
                let previous = if let Some(index) = existing {
                    self.hot[index].as_proxy()
                } else if self.cold_ids.contains(&next.id) {
                    stored = self.spill.as_ref().and_then(|s| {
                        s.get(&next.id).unwrap_or_else(|e| {
                            warn!("Could not load session before relay update: {e}");
                            None
                        })
                    });
                    stored.as_ref().and_then(TrafficRecord::as_proxy)
                } else {
                    None
                };
                let Some(previous) = previous else {
                    return false;
                };
                next.metadata.tags.clone_from(&previous.metadata.tags);
                if incomplete {
                    next.add_tag("ws-capture-incomplete".into());
                }
                next.metadata.notes.clone_from(&previous.metadata.notes);
                next.timing.start_time = previous.timing.start_time;
                if let Some(n) = &next.timing.network {
                    next.timing.total_duration_ms = Some(n.total / 1000);
                    next.timing.end_time =
                        Some(previous.timing.start_time.saturating_add(n.total / 1000));
                } else {
                    next.timing.total_duration_ms = next
                        .timing
                        .end_time
                        .map(|end| end.saturating_sub(previous.timing.start_time));
                }
            }
        }
        let record_bytes = record_memory_estimate(&record);
        if let Some(index) = existing {
            // A relay update keeps its arrival position. If it grew, it may
            // itself be the oldest record that must leave the window.
            let previous = std::mem::replace(&mut self.hot[index], Arc::new(record));
            self.hot_bytes = self
                .hot_bytes
                .saturating_sub(record_memory_estimate(&previous));
        } else {
            if let Some(proxy) = record.as_proxy() {
                self.remove_cold_copy(&proxy.id);
            }
            self.hot.insert(0, Arc::new(record));
        }
        self.hot_bytes = self.hot_bytes.saturating_add(record_bytes);
        self.enforce_retention_limits(RecordOrigin::Live);

        if tracing::enabled!(tracing::Level::DEBUG) && self.hot.len() % 256 == 0 {
            debug!(
                "TrafficStore: {} hot / {} cold records (~{} hot bytes retained)",
                self.hot.len(),
                self.cold.len(),
                self.hot_bytes
            );
        }
        true
    }

    // A late replay may arrive after its first copy spilled. Only retire a
    // row belonging to the current session, never arbitrary disk history.
    fn remove_cold_copy(&mut self, id: &str) {
        if self.cold_ids.remove(id) {
            self.cold.retain(|row| row.id != id);
            if let Some(spill) = &self.spill {
                if let Err(error) = spill.delete(id) {
                    warn!("Failed to remove superseded spill row {id}: {error}");
                }
            }
        }
    }

    /// Bound the hot window on both count and retained bytes. Records leaving
    /// the tail move to the cold tier: a body-less summary stays resident and
    /// the full payload is spilled to disk when available. Proxy records spill;
    /// Capture/VPN raw packets stay hot-only and are dropped on eviction.
    fn enforce_retention_limits(&mut self, origin: RecordOrigin) {
        while self.hot.len() > MAX_RECORDS || self.hot_bytes > MAX_TRAFFIC_MEMORY_BYTES {
            // Keep at least the single newest record in the hot window.
            if self.hot.len() <= 1 {
                break;
            }
            let Some(evicted) = self.hot.pop() else {
                break;
            };
            self.hot_bytes = self
                .hot_bytes
                .saturating_sub(record_memory_estimate(evicted.as_ref()));

            let (Some(spill), Some(proxy)) = (&self.spill, evicted.as_proxy()) else {
                continue;
            };
            if memory_only_replay(proxy) {
                continue;
            }
            match Self::spill_proxy(spill, proxy, origin) {
                Ok(summary) => {
                    self.cold_ids.insert(summary.id.clone());
                    self.cold.insert(0, summary);
                    self.enforce_cold_limit();
                }
                Err(error) => warn!("Failed to spill record {}: {error}", proxy.id),
            }
        }
    }

    fn spill_proxy(
        spill: &super::spill::BodySpillStore,
        proxy: &proxy::TrafficRecord,
        origin: RecordOrigin,
    ) -> std::io::Result<TrafficListRecord> {
        // Reopening an oversized session can evict the same ID again.
        // Its SQLite copy may contain newer notes or tags than the JSON.
        if origin == RecordOrigin::Session {
            if let Some(TrafficRecord::Proxy(saved)) = spill.get(&proxy.id)? {
                return Ok(TrafficListRecord::from_proxy(&saved, false));
            }
        }
        spill.put(proxy)?;
        Ok(TrafficListRecord::from_proxy(proxy, false))
    }

    /// Bound the resident cold summary list. Dropping a cold summary also
    /// removes its spilled payload so no orphan disk rows remain.
    fn enforce_cold_limit(&mut self) {
        while self.cold.len() > MAX_COLD_RECORDS {
            let Some(oldest) = self.cold.pop() else {
                break;
            };
            self.cold_ids.remove(&oldest.id);
            if let Some(spill) = &self.spill {
                if let Err(error) = spill.delete(&oldest.id) {
                    warn!("Failed to prune spilled record {}: {error}", oldest.id);
                }
            }
        }
    }

    /// All visible records as list projections: hot full records followed by
    /// cold summaries, newest first.
    pub fn list_records(&self) -> Vec<TrafficListRecord> {
        let mut records = Vec::with_capacity(self.hot.len() + self.cold.len());
        records.extend(
            self.hot
                .iter()
                .map(|record| TrafficListRecord::from_record(record.as_ref())),
        );
        records.extend(self.cold.iter().cloned());
        records
    }

    /// Hot full records (cold summaries have no bodies). Used by HAR export.
    pub fn hot_records(&self) -> &[Arc<TrafficRecord>] {
        &self.hot
    }

    /// Cold summaries whose full records were spilled to disk.
    #[allow(dead_code)]
    pub fn cold_summaries(&self) -> &[TrafficListRecord] {
        &self.cold
    }

    pub fn len(&self) -> usize {
        self.hot.len() + self.cold.len()
    }

    /// Number of full records resident in the hot window.
    #[allow(dead_code)]
    pub fn hot_len(&self) -> usize {
        self.hot.len()
    }

    /// Approximate retained heap cost of the hot window in bytes.
    #[allow(dead_code)]
    pub fn retained_bytes(&self) -> usize {
        self.hot_bytes
    }

    #[allow(dead_code)]
    pub fn is_empty(&self) -> bool {
        self.hot.is_empty() && self.cold.is_empty()
    }

    /// Resolve a record by id, paging a cold record back from disk if needed.
    /// The disk lookup is synchronous and bounded to one primary-key read.
    pub fn get_by_id(&self, id: &str) -> Option<TrafficRecord> {
        if let Some(record) = self
            .hot
            .iter()
            .find(|record| record_id(record.as_ref()) == Some(id))
        {
            return Some(record.as_ref().clone());
        }
        let spill = self.spill.as_ref()?;
        match spill.get(id) {
            Ok(record) => record,
            Err(error) => {
                warn!("Failed to read spilled record {id}: {error}");
                None
            }
        }
    }

    pub fn update_notes(&mut self, id: &str, notes: String) -> anyhow::Result<()> {
        self.annotate(id, |p| {
            p.metadata.notes = (!notes.is_empty()).then_some(notes)
        })
    }
    pub fn update_tags(&mut self, id: &str, tags: Vec<String>) -> anyhow::Result<()> {
        self.annotate(id, |p| p.metadata.tags = tags)
    }
    fn annotate(
        &mut self,
        id: &str,
        apply: impl FnOnce(&mut proxy::TrafficRecord),
    ) -> anyhow::Result<()> {
        if let Some(record) = self
            .hot
            .iter_mut()
            .find(|record| record_id(record.as_ref()) == Some(id))
        {
            let TrafficRecord::Proxy(proxy) = Arc::make_mut(record) else {
                anyhow::bail!("Traffic notes are only supported for proxy records");
            };
            apply(proxy);
            if self.full_persistence {
                self.persist();
            }
            return Ok(());
        }

        // Publish filter metadata only after a successful write.
        if let Some(summary) = self.cold.iter_mut().find(|row| row.id == id)
            && let Some(spill) = &self.spill
        {
            let mut record = spill
                .get(id)
                .map_err(|error| anyhow::anyhow!("read cold record: {error}"))?
                .ok_or_else(|| anyhow::anyhow!("Proxy traffic record not found: {id}"))?;
            if let TrafficRecord::Proxy(proxy) = &mut record {
                apply(proxy);
                spill
                    .put(proxy)
                    .map_err(|error| anyhow::anyhow!("update cold record: {error}"))?;
                summary.tags.clone_from(&proxy.metadata.tags);
            }
            return Ok(());
        }

        anyhow::bail!("Proxy traffic record not found: {id}")
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn contains_proxy(&self, id: &str) -> bool {
        self.cold_ids.contains(id)
            || self
                .hot
                .iter()
                .any(|item| item.as_proxy().is_some_and(|record| record.id == id))
    }

    pub fn clear(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.hot.clear();
        self.hot_bytes = 0;
        self.cold.clear();
        self.cold_ids.clear();
        if let Some(spill) = &self.spill {
            if let Err(error) = spill.clear() {
                warn!("Failed to clear body spill store: {error}");
            }
        }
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
            self.add_traffic_record(TrafficRecord::Proxy(Box::new(record)));
        }
    }
}

/// Identity shared by list projections and hot detail lookups.
pub fn record_id(record: &TrafficRecord) -> Option<&str> {
    match record {
        TrafficRecord::Proxy(proxy) => Some(proxy.id.as_str()),
        TrafficRecord::Capture(raw) => raw.metadata.get(CAPTURE_ID).map(String::as_str),
        TrafficRecord::Vpn(_) => None,
    }
}

/// Approximate retained heap cost of either record kind. Proxy records use the
/// engine body/header accounting; raw packet records count their captured
/// bytes, layers and metadata. Used by the store byte budget only.
fn record_memory_estimate(record: &TrafficRecord) -> usize {
    match record {
        TrafficRecord::Proxy(proxy) => proxy.retained_memory_bytes(),
        TrafficRecord::Capture(raw) | TrafficRecord::Vpn(raw) => {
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
                network: None,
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
                replay_of: None,
                source_app: None,
            },
            ws_frame: None,
            ws_frames: Vec::new(),
        })))
    }

    #[test]
    fn traffic_filter_matches_status_families() {
        let records = [
            proxy_record("GET", "api.example.test", "/ok", 200, true),
            proxy_record("POST", "api.example.test", "/missing", 404, true),
            proxy_record("GET", "api.example.test", "/error", 503, false),
        ];

        let summaries: Vec<_> = records
            .iter()
            .map(|record| TrafficListRecord::from_record(record))
            .collect();

        let filter = TrafficFilter {
            status_filter: Some(400),
            search: None,
            tls_filter: None,
        };

        let matched: Vec<_> = summaries
            .iter()
            .filter(|record| filter.matches_summary(record))
            .collect();
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].status_code, Some(404));
    }

    #[test]
    fn traffic_filter_matches_https_records() {
        let records = [
            proxy_record("GET", "secure.example.test", "/ok", 200, true),
            proxy_record("GET", "plain.example.test", "/ok", 200, false),
        ];

        let summaries: Vec<_> = records
            .iter()
            .map(|record| TrafficListRecord::from_record(record))
            .collect();

        let filter = TrafficFilter {
            status_filter: None,
            search: None,
            tls_filter: Some(true),
        };

        let matched: Vec<_> = summaries
            .iter()
            .filter(|record| filter.matches_summary(record))
            .collect();
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].host.as_deref(), Some("secure.example.test"));
    }

    #[test]
    fn traffic_filter_search_is_case_insensitive_across_core_fields() {
        let records = [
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

        let summaries: Vec<_> = records
            .iter()
            .map(|record| TrafficListRecord::from_record(record))
            .collect();

        assert_eq!(
            summaries
                .iter()
                .filter(|record| host_filter.matches_summary(record))
                .count(),
            1
        );
        assert_eq!(
            summaries
                .iter()
                .filter(|record| path_filter.matches_summary(record))
                .count(),
            1
        );
        assert_eq!(
            summaries
                .iter()
                .filter(|record| method_filter.matches_summary(record))
                .count(),
            1
        );
        assert_eq!(
            summaries
                .iter()
                .filter(|record| status_filter.matches_summary(record))
                .count(),
            1
        );
    }

    #[test]
    fn traffic_store_uses_configured_persistence_mode() {
        let ephemeral_store = TrafficStore::new(false, false);
        assert_eq!(ephemeral_store.len(), 0);

        let mut store = TrafficStore::new(true, false);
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

        let mut store = TrafficStore::new(false, false);
        store.add_traffic_record(TrafficRecord::Proxy(record));
        let detail = store
            .get_by_id(&id)
            .expect("detail should be addressable by id");
        let serialized = serde_json::to_value(&detail).expect("detail should serialize");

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
        let mut store = TrafficStore::new(false, false);
        store.add_traffic_record(record.as_ref().clone());

        store
            .update_notes(&id, "Investigate caching".to_string())
            .expect("save notes");

        let detail = store
            .get_by_id(&id)
            .expect("note update resolves the record");
        let notes = detail
            .as_proxy()
            .and_then(|record| record.metadata.notes.clone());
        assert_eq!(notes.as_deref(), Some("Investigate caching"));
        assert!(store.update_notes("missing", "note".to_string()).is_err());
    }

    fn owned_proxy_record(id: &str, response_body_len: usize) -> TrafficRecord {
        let mut record = match proxy_record("GET", "big.example.test", "/", 200, true)
            .as_ref()
            .clone()
        {
            TrafficRecord::Proxy(boxed) => *boxed,
            TrafficRecord::Capture(_) | TrafficRecord::Vpn(_) => unreachable!(),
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
        // Hot-only store: eviction drops records outright.
        let mut store = TrafficStore::new(false, false);
        // Four 64 MiB bodies plus record overhead exceed the byte budget.
        let chunk = 64 * 1024 * 1024;
        for index in 0..8 {
            store.add_traffic_record(owned_proxy_record(&format!("r{index}"), chunk));
        }
        assert_eq!(store.hot_len(), 3);
        // Newest record survives; oldest was evicted.
        assert!(store.get_by_id("r7").is_some());
        assert!(store.get_by_id("r0").is_none());
        assert!(store.retained_bytes() <= MAX_TRAFFIC_MEMORY_BYTES);
    }

    #[test]
    fn replay_candidates_and_responses_never_enter_snapshot_or_spill() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let mut store = TrafficStore::new_in(dir.path(), true, true);
        let mut record = proxy::mock::create_mock_traffic_records().remove(0);
        record.id = "replay-child".into();
        record
            .request
            .headers
            .insert("Cookie".into(), vec!["private-marker".into()]);
        record.metadata.replay_of = Some("source".into());
        record.metadata.client_addr = "replay".into();
        store.add_traffic_record(TrafficRecord::Proxy(Box::new(record)));
        store.update_notes("replay-child", "updated".into())?;
        assert!(store.contains_proxy("replay-child"));
        let data = std::fs::read_to_string(dir.path().join(STORE_FILE))?;
        assert!(!data.contains("private-marker") && !data.contains("replay-child"));
        store.hot_bytes = MAX_TRAFFIC_MEMORY_BYTES;
        store.add_traffic_record(owned_proxy_record("replacement", 4));
        assert!(!store.contains_proxy("replay-child") && store.get_by_id("replay-child").is_none());
        Ok(())
    }

    #[test]
    fn store_spills_evicted_records_and_pages_body_back() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let mut store = TrafficStore::new_in(dir.path(), false, true);
        let chunk = 64 * 1024 * 1024;
        for index in 0..8 {
            store.add_traffic_record(owned_proxy_record(&format!("s{index}"), chunk));
        }
        // All eight stay visible (hot newest + cold summaries), but only the
        // last few remain fully resident.
        assert_eq!(store.len(), 8);
        assert!(store.hot_len() < 8);
        // Newest is hot; oldest paged to cold+disk.
        assert!(store.get_by_id("s7").is_some());
        let oldest = store
            .get_by_id("s0")
            .expect("spilled record pages back by id");
        let body = oldest
            .as_proxy()
            .and_then(|proxy| proxy.response.as_ref())
            .and_then(|response| response.body.as_ref())
            .expect("spilled body restored");
        assert_eq!(body.size, chunk);
        Ok(())
    }

    #[test]
    fn store_always_keeps_newest_oversize_record() {
        let mut store = TrafficStore::new(false, false);
        // A single record larger than the whole budget stays visible rather
        // than producing an empty list.
        store.add_traffic_record(owned_proxy_record("huge", 300 * 1024 * 1024));
        assert_eq!(store.len(), 1);
        assert!(store.get_by_id("huge").is_some());
    }

    #[test]
    fn legacy_pcap_network_mode_still_deserializes() {
        let mode: NetworkMode =
            serde_json::from_str("\"pcap\"").expect("legacy network mode reads back");
        assert_eq!(mode, NetworkMode::Capture);
        assert_eq!(
            serde_json::to_string(&NetworkMode::Capture).unwrap(),
            "\"capture\""
        );
    }

    #[test]
    fn legacy_pcap_traffic_record_still_deserializes() {
        let legacy = r#"{"type":"pcap","timestamp":1,"source":"s","destination":"d","protocol":"TCP","size":10,"metadata":{},"raw_bytes":[],"captured_length":0,"truncated":false,"layers":[]}"#;
        let raw: RawTraffic = match serde_json::from_str::<TrafficRecord>(legacy).unwrap() {
            TrafficRecord::Capture(raw) => raw,
            other => panic!("expected capture record, got {other:?}"),
        };
        assert_eq!(raw.protocol, "TCP");
    }

    #[test]
    fn store_clear_resets_retained_bytes() {
        let mut store = TrafficStore::new(false, false);
        store.add_traffic_record(owned_proxy_record("r0", 1024));
        assert!(store.retained_bytes() > 0);
        store.clear();
        assert_eq!(store.len(), 0);
        assert_eq!(store.retained_bytes(), 0);
    }
}

#[cfg(test)]
pub(crate) mod tests_support {
    use super::*;
    use proxy::BodyRecord;

    /// Build an owned proxy record with a fixed id and a binary response body
    /// of the requested size. Test-only helper shared with the spill tests.
    pub fn proxy_record_with_body(id: &str, response_body_len: usize) -> TrafficRecord {
        let now = time::Timestamp::now().as_milliseconds() as u64;
        let record = proxy::TrafficRecord {
            id: id.to_string(),
            request: proxy::RequestRecord {
                method: "GET".to_string(),
                uri: format!("https://big.example.test/{id}"),
                scheme: Some("https".to_string()),
                host: Some("big.example.test".to_string()),
                path: "/".to_string(),
                query: None,
                headers: std::collections::HashMap::new(),
                body: None,
                content_type: None,
                content_length: None,
            },
            response: Some(proxy::ResponseRecord {
                status_code: 200,
                status_text: "OK".to_string(),
                headers: std::collections::HashMap::new(),
                body: Some(BodyRecord::new_binary(vec![0u8; response_body_len], false)),
                content_type: Some("application/octet-stream".to_string()),
                content_length: Some(response_body_len as u64),
                body_omitted: false,
            }),
            timing: proxy::TimingRecord {
                network: None,
                start_time: now,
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
                tls_enabled: true,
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
                replay_of: None,
                source_app: None,
            },
            ws_frame: None,
            ws_frames: Vec::new(),
        };
        TrafficRecord::Proxy(Box::new(record))
    }
}
