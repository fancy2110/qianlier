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

/// Internal publication envelope keeps the proxy store identity beside its
/// record without changing any serialized traffic DTO.
#[derive(Debug, Clone)]
pub struct TrafficEpoch(Arc<std::sync::atomic::AtomicU64>);

static NEXT_TRAFFIC_DATASET_EPOCH: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(1);

impl TrafficEpoch {
    pub fn new() -> Self {
        let generation =
            NEXT_TRAFFIC_DATASET_EPOCH.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        Self(Arc::new(std::sync::atomic::AtomicU64::new(generation)))
    }

    pub fn capture(&self) -> u64 {
        self.0.load(std::sync::atomic::Ordering::Acquire)
    }

    pub fn shared_counter(&self) -> Arc<std::sync::atomic::AtomicU64> {
        self.0.clone()
    }

    fn advance(&self) -> u64 {
        let generation =
            NEXT_TRAFFIC_DATASET_EPOCH.fetch_add(1, std::sync::atomic::Ordering::AcqRel);
        self.0
            .store(generation, std::sync::atomic::Ordering::Release);
        generation
    }
}

#[derive(Debug, Clone)]
pub struct TrafficPublication {
    pub record: TrafficRecord,
    pub proxy_instance: Option<proxy::RecordInstance>,
    pub dataset_generation: u64,
}

impl TrafficPublication {
    pub fn with_generation(
        record: TrafficRecord,
        proxy_instance: Option<proxy::RecordInstance>,
        dataset_generation: u64,
    ) -> Self {
        Self {
            record,
            proxy_instance,
            dataset_generation,
        }
    }

    pub fn tracked(
        record: TrafficRecord,
        proxy_instance: Option<proxy::RecordInstance>,
        epoch: &TrafficEpoch,
    ) -> Self {
        Self::with_generation(record, proxy_instance, epoch.capture())
    }

    pub fn untracked(record: TrafficRecord, epoch: &TrafficEpoch) -> Self {
        Self::tracked(record, None, epoch)
    }

    fn as_proxy_id(&self) -> Option<&str> {
        self.record.as_proxy().map(|record| record.id.as_str())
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

/// The path and contents stay private to the store. A retained copy may
/// still be required for manual recovery, including when persistence is off.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecoveryCopy {
    None,
    Retained,
    CleanupFailed(std::io::ErrorKind),
}

/// A capability for a single retained file in one process-local dataset.
/// It never contains a path or any captured bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecoveryTicket {
    epoch: u64,
    version: u64,
}

// Only an in-flight clear owns a removable snapshot. After handoff the
// store exposes immutable location hints, never a path for another clear.
struct RecoverySnapshot {
    ticket: RecoveryTicket,
    path: std::path::PathBuf,
    #[cfg(unix)]
    identity: Option<(std::fs::File, std::fs::Metadata)>,
}

/// Only a committed clear advances the generation and revokes record owners.
/// A pending private copy requires attention, never a repeat of the clear.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClearCommit {
    generation: u64,
    recovery_copy: RecoveryCopy,
    ticket: Option<RecoveryTicket>,
}

impl ClearCommit {
    pub fn recovery_ticket(&self) -> Option<RecoveryTicket> {
        self.ticket
    }

    pub fn generation(self) -> u64 {
        self.generation
    }

    pub fn recovery_copy(self) -> RecoveryCopy {
        self.recovery_copy
    }
}

/// All shared records, including hidden sessions and packets. The process-wide
/// epoch also distinguishes two newly constructed stores with equal counters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClearScope {
    generation: u64,
    epoch: u64,
    change_revision: u64,
    hot: usize,
    cold: usize,
    snapshot_enabled: bool,
    spill_enabled: bool,
    recovery: Option<u64>,
}

impl ClearScope {
    pub fn same_dataset(self, other: Self) -> bool {
        self.generation == other.generation && self.epoch == other.epoch
    }

    pub fn snapshot_enabled(self) -> bool {
        self.snapshot_enabled
    }

    pub fn spill_enabled(self) -> bool {
        self.spill_enabled
    }

    pub fn recovery_pending(self) -> bool {
        self.recovery.is_some()
    }

    pub fn generation(self) -> u64 {
        self.generation
    }

    pub fn change_revision(self) -> u64 {
        self.change_revision
    }

    pub fn record_count(self) -> usize {
        self.hot + self.cold
    }
}

/// Stable stage/rollback codes. All failures leave the live dataset intact.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClearFailureKind {
    ScopeChanged,
    PrepareRecovery,
    RefreshRecovery,
    ReplaceSnapshot,
    SpillWithoutSnapshot,
    SpillSnapshotRestored,
    SpillRestoreFailed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClearFailure {
    kind: ClearFailureKind,
    generation: u64,
    recovery_copy: RecoveryCopy,
    ticket: Option<RecoveryTicket>,
    // Keep injected causes available to unit tests only. Never transport
    // filesystem or SQLite messages through a native result or notification.
    #[cfg(test)]
    fixture_detail: String,
}

impl ClearFailure {
    pub fn recovery_ticket(&self) -> Option<RecoveryTicket> {
        self.ticket
    }

    pub fn kind(&self) -> ClearFailureKind {
        self.kind
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn recovery_copy(&self) -> RecoveryCopy {
        self.recovery_copy
    }

    pub fn summary(&self) -> &'static str {
        use ClearFailureKind::*;
        match self.kind {
            ScopeChanged => "Sessions changed. Review and confirm the new scope.",
            PrepareRecovery => "prepare clear recovery snapshot; clear has not started",
            RefreshRecovery => "refresh clear recovery snapshot; clear has not started",
            ReplaceSnapshot => "clear session snapshot; current sessions remain available",
            SpillWithoutSnapshot => {
                "clear temporary body cache failed; current sessions remain available"
            }
            SpillSnapshotRestored => {
                "clear temporary body cache failed; the previous session snapshot was restored and current sessions remain available"
            }
            SpillRestoreFailed => {
                "clear temporary body cache and snapshot restoration failed. Manual recovery is required before closing the app."
            }
        }
    }
}

impl fmt::Display for ClearFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.summary())?;
        #[cfg(test)]
        write!(f, ": {}", self.fixture_detail)?;
        if self.kind == ClearFailureKind::SpillRestoreFailed {
            // Keep the low-level recovery syntax without disclosing either
            // path. Workspace notices use only the fixed summary above.
            f.write_str(r#" Copy only after verifying the files (cp -p -- "$RECOVERY_COPY" "$SESSION_SNAPSHOT")."#)?;
        }
        match self.recovery_copy {
            RecoveryCopy::None => {}
            RecoveryCopy::Retained => f.write_str(" Recovery copy retained.")?,
            RecoveryCopy::CleanupFailed(_) => f.write_str(" Recovery copy cleanup failed.")?,
        }
        Ok(())
    }
}

impl std::error::Error for ClearFailure {}

pub type ClearResult = Result<ClearCommit, ClearFailure>;

pub struct TrafficStore {
    // A cleared dataset may subsequently import the same proxy IDs.
    generation: u64,
    publication_epoch: TrafficEpoch,
    // Store-wide version for consumers that freeze an aggregate export range.
    change_revision: u64,
    proxy_instances: HashMap<String, proxy::RecordInstance>,
    annotation_overrides: HashMap<String, AnnotationOverrides>,
    /// Short-lived revision cells for records currently being opened from
    /// history. Store mutation and UI adoption lock the same cell, closing
    /// the same-ID replacement gap without making unrelated arrivals stale.
    candidate_revisions: std::sync::Mutex<HashMap<String, std::sync::Weak<std::sync::Mutex<u64>>>>,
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
    retained_copies: Vec<RecoverySnapshot>,
    recovery_version: u64,
    #[cfg(feature = "test-support")]
    fixture_context: Option<crate::ui_test_guard::UiFixtureContext>,
    #[cfg(test)]
    fail_clear_keep_once: bool,
    #[cfg(any(test, feature = "test-support"))]
    fail_clear_restore_once: bool,
    #[cfg(test)]
    fail_clear_recovery_refresh_once: bool,
    #[cfg(test)]
    fail_clear_snapshot_replace_once: std::cell::Cell<bool>,
    #[cfg(any(test, feature = "test-support"))]
    fail_clear_cleanup_once: bool,
}

#[derive(Clone)]
struct AnnotationOverrides {
    instance: proxy::RecordInstance,
    notes: Option<Option<String>>,
    tags: Option<Vec<String>>,
}

fn memory_only_replay(record: &proxy::TrafficRecord) -> bool {
    record.metadata.replay_of.is_some() && record.metadata.client_addr == "replay"
}

impl TrafficStore {
    #[cfg(feature = "test-support")]
    pub(crate) fn for_ui_tests(context: crate::ui_test_guard::UiFixtureContext) -> Self {
        Self::new_with_fixture_context(false, false, context)
    }

    #[cfg(feature = "test-support")]
    pub fn new_with_fixture_context(
        full_persistence: bool,
        body_spill: bool,
        context: crate::ui_test_guard::UiFixtureContext,
    ) -> Self {
        if full_persistence || body_spill {
            context.block(crate::ui_test_guard::Boundary::TrafficRead);
        }
        let mut store = Self::new_in(std::path::Path::new(""), false, false);
        store.fixture_context = Some(context);
        store
    }

    #[cfg(feature = "test-support")]
    pub fn ui_test_remove_hot_proxy(&mut self, id: &str) -> bool {
        let Some(index) = self
            .hot
            .iter()
            .position(|record| record.as_proxy().is_some_and(|record| record.id == id))
        else {
            return false;
        };
        let record = self.hot.remove(index);
        self.hot_bytes = self
            .hot_bytes
            .saturating_sub(record_memory_estimate(record.as_ref()));
        self.bump_candidate_revision_cell(self.candidate_revision_cell(id));
        true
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
            publication_epoch: TrafficEpoch::new(),
            change_revision: 0,
            proxy_instances: HashMap::new(),
            annotation_overrides: HashMap::new(),
            candidate_revisions: std::sync::Mutex::new(HashMap::new()),
            hot,
            hot_bytes,
            cold: Vec::new(),
            cold_ids: HashSet::new(),
            spill: None,
            capture_sequence: 0,
            config_dir: dir.to_owned(),
            full_persistence,
            retained_copies: Vec::new(),
            recovery_version: 0,
            #[cfg(feature = "test-support")]
            fixture_context: None,
            #[cfg(test)]
            fail_clear_keep_once: false,
            #[cfg(any(test, feature = "test-support"))]
            fail_clear_restore_once: false,
            #[cfg(test)]
            fail_clear_recovery_refresh_once: false,
            #[cfg(test)]
            fail_clear_snapshot_replace_once: std::cell::Cell::new(false),
            #[cfg(any(test, feature = "test-support"))]
            fail_clear_cleanup_once: false,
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
        #[cfg(feature = "test-support")]
        if full_persistence {
            if let Some(context) = &self.fixture_context {
                context.block(crate::ui_test_guard::Boundary::TrafficWrite);
                return;
            }
        }
        self.full_persistence = full_persistence;
    }

    /// Enable or disable body spill at runtime (Settings toggle). Enabling
    /// lazily opens the disk cache. Disabling drops the cold tier even if
    /// deleting the spilled rows fails.
    pub fn set_body_spill(&mut self, enabled: bool) {
        #[cfg(feature = "test-support")]
        if enabled && self.spill.is_none() {
            if let Some(context) = &self.fixture_context {
                context.block(crate::ui_test_guard::Boundary::TrafficWrite);
                return;
            }
        }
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
            let removed = std::mem::take(&mut self.cold_ids);
            if !removed.is_empty() {
                // Invalidate completed reads before releasing the Store lock.
                // No cell lock spans spill I/O or affects a surviving hot ID.
                self.bump_candidate_revisions(|id| {
                    removed.contains(id) && !self.contains_proxy(id)
                });
                self.change_revision = self.change_revision.wrapping_add(1);
            }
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
        #[cfg(feature = "test-support")]
        if let Some(context) = &self.fixture_context {
            context.block(crate::ui_test_guard::Boundary::TrafficWrite);
            return;
        }
        if let Err(error) = self.write_snapshot() {
            warn!("Failed to persist session: {error:#}");
        }
    }

    pub(crate) fn persist_if_enabled(&self) {
        if self.full_persistence {
            self.persist();
        }
    }

    fn write_snapshot(&self) -> anyhow::Result<()> {
        self.write_snapshot_records(self.snapshot_records())
    }

    #[cfg(not(test))]
    fn write_empty_snapshot(&self) -> anyhow::Result<()> {
        self.write_snapshot_records(std::iter::empty())
    }

    #[cfg(test)]
    fn write_empty_snapshot(&self) -> anyhow::Result<()> {
        std::fs::create_dir_all(&self.config_dir).context("create session directory")?;
        // Match the production sequence through serialization, then inject
        // before the atomic replacement boundary for this store instance.
        let temporary = tempfile::NamedTempFile::new_in(&self.config_dir)
            .context("create temporary session file")?;
        self.serialize_snapshot_records(temporary.as_file(), std::iter::empty())?;
        if self.fail_clear_snapshot_replace_once.take() {
            anyhow::bail!(
                "replace session: injected failure immediately before clear snapshot replacement"
            );
        }
        temporary
            .persist(self.config_dir.join(STORE_FILE))
            .map_err(|error| error.error)
            .context("replace session")?;
        Ok(())
    }

    fn write_recovery_snapshot(&self) -> anyhow::Result<tempfile::NamedTempFile> {
        std::fs::create_dir_all(&self.config_dir).context("create session directory")?;
        let mut recovery = tempfile::NamedTempFile::new_in(&self.config_dir)
            .context("create session recovery copy")?;
        self.serialize_snapshot_records(recovery.as_file_mut(), self.snapshot_records())?;
        recovery
            .as_file()
            .sync_all()
            .context("sync session recovery copy")?;
        Ok(recovery)
    }

    #[cfg(any(test, feature = "test-support"))]
    fn fail_clear_snapshot_restore_once(&mut self) {
        self.fail_clear_restore_once = true;
    }

    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub fn ui_test_double_failure(&mut self, enabled: bool) -> std::io::Result<()> {
        let spill = self
            .spill
            .as_ref()
            .ok_or_else(|| std::io::Error::other("missing test spill"))?;
        if enabled {
            spill.inject_clear_failure()?;
            self.fail_clear_snapshot_restore_once();
            Ok(())
        } else {
            spill.remove_clear_failure()
        }
    }

    #[cfg(test)]
    fn fail_clear_recovery_refresh_once(&mut self) {
        self.fail_clear_recovery_refresh_once = true;
    }

    #[cfg(test)]
    pub(crate) fn fail_clear_snapshot_replace_once(&self) {
        self.fail_clear_snapshot_replace_once.set(true);
    }

    fn restore_clear_snapshot(&mut self) -> anyhow::Result<()> {
        #[cfg(any(test, feature = "test-support"))]
        if std::mem::take(&mut self.fail_clear_restore_once) {
            anyhow::bail!("injected session snapshot restoration failure");
        }
        self.write_snapshot()
    }

    #[cfg(any(test, feature = "test-support"))]
    #[doc(hidden)]
    pub fn fail_clear_recovery_cleanup_once(&mut self) {
        self.fail_clear_cleanup_once = true;
    }

    fn prepare_clear_recovery(&mut self) -> anyhow::Result<RecoverySnapshot> {
        // Refresh the snapshot of the *current* data in a fresh, exclusive file.
        // No previous recovery path is an input to this operation.
        let temporary = self.write_recovery_snapshot()?;
        #[cfg(test)]
        if std::mem::take(&mut self.fail_clear_recovery_refresh_once) {
            anyhow::bail!("injected recovery snapshot refresh failure");
        }
        #[cfg(test)]
        if std::mem::take(&mut self.fail_clear_keep_once) {
            anyhow::bail!("injected recovery keep failure");
        }
        // Disarm deletion before replacing the main snapshot. Drop must never
        // unlink a copy handed to the user, even after an unsuccessful cleanup.
        let (file, path) = temporary
            .keep()
            .map_err(|error| error.error)
            .context("keep session recovery copy")?;
        self.recovery_version = self.recovery_version.wrapping_add(1);
        #[cfg(unix)]
        let identity = match file.metadata() {
            Ok(metadata) => Some((file, metadata)),
            Err(error) => {
                warn!(kind = ?error.kind(), "Recovery location unavailable");
                None
            }
        };
        #[cfg(not(unix))]
        drop(file);
        Ok(RecoverySnapshot {
            path,
            ticket: RecoveryTicket {
                epoch: self.publication_epoch.capture(),
                version: self.recovery_version,
            },
            #[cfg(unix)]
            identity,
        })
    }

    /// Borrow only for a user-requested local location hint. Never put the
    /// result into history, command events, logs or the clipboard.
    pub fn recovery_location(&self, ticket: RecoveryTicket) -> Option<&std::path::Path> {
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            // Match the original epoch, including after later clears of this
            // store. A new store cannot issue or resolve that epoch.
            let copy = self
                .retained_copies
                .iter()
                .find(|copy| copy.ticket == ticket)?;
            let path = copy.path.as_path();
            let (_, original) = copy.identity.as_ref()?;
            let current = std::fs::symlink_metadata(path).ok()?;
            (path.is_absolute()
                && current.is_file()
                && original.dev() == current.dev()
                && original.ino() == current.ino()
                && original.ctime() == current.ctime()
                && original.ctime_nsec() == current.ctime_nsec()
                && original.len() == current.len()
                && current.nlink() == 1)
                .then_some(path)
        }
        #[cfg(not(unix))]
        {
            let _ = ticket;
            None
        }
    }

    fn finish_clear_copy(
        &mut self,
        copy: Option<RecoverySnapshot>,
        preserve: bool,
    ) -> (RecoveryCopy, Option<RecoveryTicket>) {
        let Some(copy) = copy else {
            return (RecoveryCopy::None, None);
        };
        let status = if preserve {
            RecoveryCopy::Retained
        } else {
            // Only this attempt's newly created file can reach cleanup. There
            // is no check-then-delete on a previously retained name.
            #[cfg(any(test, feature = "test-support"))]
            let injected = std::mem::take(&mut self.fail_clear_cleanup_once);
            #[cfg(not(any(test, feature = "test-support")))]
            let injected = false;
            let cleanup = if injected {
                Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
            } else {
                std::fs::remove_file(&copy.path)
            };
            match cleanup {
                Ok(()) => return (RecoveryCopy::None, None),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    return (RecoveryCopy::None, None);
                }
                Err(error) => RecoveryCopy::CleanupFailed(error.kind()),
            }
        };
        let ticket = copy.ticket;
        self.retained_copies.push(copy);
        (status, Some(ticket))
    }

    fn snapshot_records(&self) -> impl Iterator<Item = &proxy::TrafficRecord> {
        self.hot
            .iter()
            .filter_map(|row| row.as_proxy())
            // Replay drafts, explicit credentials and echoed payloads stay in memory.
            .filter(|record| !memory_only_replay(record))
    }

    fn write_snapshot_records<'a>(
        &self,
        records: impl Iterator<Item = &'a proxy::TrafficRecord>,
    ) -> anyhow::Result<()> {
        std::fs::create_dir_all(&self.config_dir).context("create session directory")?;
        // Private by default (0600 on Unix), on the same filesystem as the target.
        let temporary = tempfile::NamedTempFile::new_in(&self.config_dir)
            .context("create temporary session file")?;
        self.serialize_snapshot_records(temporary.as_file(), records)?;
        temporary
            .persist(self.config_dir.join(STORE_FILE))
            .map_err(|error| error.error)
            .context("replace session")?;
        Ok(())
    }

    fn serialize_snapshot_records<'a>(
        &self,
        file: &std::fs::File,
        records: impl Iterator<Item = &'a proxy::TrafficRecord>,
    ) -> anyhow::Result<()> {
        let records = records.map(|record| PersistedRecord {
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
            let mut writer = BufWriter::with_capacity(SNAPSHOT_BUFFER_BYTES, file);
            serde_json::Serializer::pretty(&mut writer)
                .collect_seq(records)
                // A serde error message can include session content.
                .map_err(|error| match error.io_error_kind() {
                    Some(kind) => anyhow::anyhow!("write session: {kind}"),
                    None => anyhow::anyhow!("serialize session"),
                })?;
            writer.flush().context("flush session")?;
        }
        Ok(())
    }

    pub fn add_traffic_record(&mut self, record: TrafficRecord) {
        self.add_traffic_records([record]);
    }

    pub fn add_publication(&mut self, publication: TrafficPublication) {
        if publication.dataset_generation != self.publication_epoch.capture() {
            return;
        }
        let id = publication.as_proxy_id().map(str::to_owned);
        let same_instance = id
            .as_deref()
            .and_then(|id| self.proxy_instances.get(id).copied())
            == publication.proxy_instance;
        if let Some(id) = id.as_deref()
            && let Some(current) = self.proxy_instances.get(id).copied()
        {
            match publication.proxy_instance {
                Some(incoming) if incoming == current => {}
                Some(incoming) if incoming.is_newer_than(current) => {}
                _ => return,
            }
        }
        let incoming_instance = publication.proxy_instance;
        let mut record = publication.record;
        if let Some(id) = id.as_deref()
            && let Some(instance) = incoming_instance
            && let Some(overrides) = self.annotation_overrides.get(id)
            && overrides.instance == instance
            && let TrafficRecord::Proxy(proxy_record) = &mut record
        {
            if let Some(notes) = &overrides.notes {
                proxy_record.metadata.notes.clone_from(notes);
            }
            if let Some(tags) = &overrides.tags {
                proxy_record.metadata.tags.clone_from(tags);
            }
        }
        let tracked = {
            let mut revisions = self
                .candidate_revisions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            revisions.retain(|_, revision| revision.strong_count() > 0);
            revisions
                .iter()
                .filter_map(|(id, revision)| revision.upgrade().map(|cell| (id.clone(), cell)))
                .collect::<Vec<_>>()
        };
        let before = tracked
            .iter()
            .map(|(id, _)| self.contains_proxy(id))
            .collect::<Vec<_>>();
        let inserted_id = record.as_proxy().map(|proxy| proxy.id.clone());
        let changed = self.insert_record(record, same_instance);
        if changed {
            for (index, (tracked_id, cell)) in tracked.iter().enumerate() {
                if inserted_id.as_deref() == Some(tracked_id.as_str())
                    || (before[index] && !self.contains_proxy(tracked_id))
                {
                    let mut revision = cell
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner);
                    *revision = revision.wrapping_add(1);
                }
            }
        }
        if changed && self.full_persistence {
            self.persist();
        }
        if changed {
            self.change_revision = self.change_revision.wrapping_add(1);
        }
        if let Some(id) = id {
            match incoming_instance {
                Some(instance) => {
                    self.proxy_instances.insert(id.clone(), instance);
                    if self
                        .annotation_overrides
                        .get(&id)
                        .is_some_and(|overrides| overrides.instance != instance)
                    {
                        self.annotation_overrides.remove(&id);
                    }
                }
                None => {
                    self.proxy_instances.remove(&id);
                    self.annotation_overrides.remove(&id);
                }
            }
            self.prune_record_identities();
        }
    }

    pub fn publication_epoch(&self) -> TrafficEpoch {
        self.publication_epoch.clone()
    }

    pub fn proxy_instance(&self, id: &str) -> Option<proxy::RecordInstance> {
        self.proxy_instances.get(id).copied()
    }

    /// Apply a validated batch in arrival order, enforcing retention per row.
    /// Publish only the final hot window while the caller still holds the lock.
    pub(crate) fn add_traffic_records(&mut self, records: impl IntoIterator<Item = TrafficRecord>) {
        let mut changed = false;
        for record in records {
            // Pending history reads retain per-ID revision cells. Advance
            // affected cells after insertion/retention so the mutation and a
            // UI adoption have a clear order without locking across spill I/O.
            let tracked = {
                let mut revisions = self
                    .candidate_revisions
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                revisions.retain(|_, revision| revision.strong_count() > 0);
                revisions
                    .iter()
                    .filter_map(|(id, revision)| revision.upgrade().map(|cell| (id.clone(), cell)))
                    .collect::<Vec<_>>()
            };
            let before = tracked
                .iter()
                .map(|(id, _)| self.contains_proxy(id))
                .collect::<Vec<_>>();
            let inserted_id = record.as_proxy().map(|proxy| proxy.id.clone());
            let inserted = self.insert_record(record, true);
            if inserted {
                // The mutation finishes before the revision cell advances. A
                // UI commit that gets the cell first linearizes before this
                // insertion; no cell lock spans retention or spill I/O.
                for (index, (id, cell)) in tracked.iter().enumerate() {
                    if inserted_id.as_deref() == Some(id.as_str())
                        || (before[index] && !self.contains_proxy(id))
                    {
                        let mut revision = cell
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        *revision = revision.wrapping_add(1);
                    }
                }
            }
            changed |= inserted;
        }
        if changed && self.full_persistence {
            self.persist();
        }
        if changed {
            self.change_revision = self.change_revision.wrapping_add(1);
            self.prune_record_identities();
        }
    }

    fn prune_record_identities(&mut self) {
        let retained: HashSet<_> = self
            .list_records()
            .into_iter()
            .map(|record| record.id)
            .collect();
        self.proxy_instances.retain(|id, _| retained.contains(id));
        self.annotation_overrides.retain(|id, overrides| {
            retained.contains(id) && self.proxy_instances.get(id) == Some(&overrides.instance)
        });
    }

    fn insert_record(
        &mut self,
        mut record: TrafficRecord,
        preserve_relay_annotations: bool,
    ) -> bool {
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
            if is_relay_update(next) && preserve_relay_annotations {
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
        self.try_get_by_id(id).unwrap_or_else(|error| {
            warn!(kind = ?error.kind(), "Failed to read spilled record");
            None
        })
    }

    /// Keep missing rows distinct from failed reads for bounded history searches.
    pub fn try_get_by_id(&self, id: &str) -> std::io::Result<Option<TrafficRecord>> {
        if let Some(record) = self
            .hot
            .iter()
            .find(|record| record_id(record.as_ref()) == Some(id))
        {
            return Ok(Some(record.as_ref().clone()));
        }
        match &self.spill {
            Some(spill) => spill.get(id),
            None => Ok(None),
        }
    }

    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub fn ui_test_seed_cold(&mut self, record: &proxy::TrafficRecord) -> std::io::Result<()> {
        let spill = self
            .spill
            .as_ref()
            .ok_or_else(|| std::io::Error::other("missing test spill"))?;
        let summary = Self::spill_proxy(spill, record, RecordOrigin::Live)?;
        self.cold_ids.insert(summary.id.clone());
        self.cold.insert(0, summary);
        Ok(())
    }

    #[cfg(feature = "test-support")]
    #[doc(hidden)]
    pub fn ui_test_break_cold_detail(&self, id: &str, remove: bool) -> std::io::Result<()> {
        let spill = self
            .spill
            .as_ref()
            .ok_or_else(|| std::io::Error::other("missing test spill"))?;
        if remove {
            spill.delete(id)
        } else {
            spill.corrupt_test_payload(id)
        }
    }

    pub fn update_notes(&mut self, id: &str, notes: String) -> anyhow::Result<()> {
        self.annotate(id, |p| {
            p.metadata.notes = (!notes.is_empty()).then_some(notes)
        })
    }
    pub fn update_notes_for_generation(
        &mut self,
        generation: u64,
        id: &str,
        notes: String,
    ) -> anyhow::Result<()> {
        self.ensure_generation(generation)?;
        self.update_notes(id, notes)
    }
    pub fn update_notes_for_identity(
        &mut self,
        generation: u64,
        id: &str,
        instance: Option<proxy::RecordInstance>,
        notes: String,
    ) -> anyhow::Result<()> {
        self.update_annotations_for_identity(generation, id, instance, None, Some(notes))
    }
    pub fn update_tags(&mut self, id: &str, tags: Vec<String>) -> anyhow::Result<()> {
        self.annotate(id, |p| p.metadata.tags = tags)
    }
    pub fn update_tags_for_generation(
        &mut self,
        generation: u64,
        id: &str,
        tags: Vec<String>,
    ) -> anyhow::Result<()> {
        self.ensure_generation(generation)?;
        self.update_tags(id, tags)
    }
    pub fn update_tags_for_identity(
        &mut self,
        generation: u64,
        id: &str,
        instance: Option<proxy::RecordInstance>,
        tags: Vec<String>,
    ) -> anyhow::Result<()> {
        self.update_annotations_for_identity(generation, id, instance, Some(tags), None)
    }
    /// Update all requested annotation fields in one Store mutation. A cold
    /// record is read, changed and written to the spill row once, so a note
    /// failure cannot leave only its tag half applied.
    pub fn update_annotations_for_identity(
        &mut self,
        generation: u64,
        id: &str,
        instance: Option<proxy::RecordInstance>,
        tags: Option<Vec<String>>,
        notes: Option<String>,
    ) -> anyhow::Result<()> {
        self.update_annotations_for_identity_inner(generation, id, instance, tags, notes, true)
    }
    pub(crate) fn update_annotations_for_identity_deferred_snapshot(
        &mut self,
        generation: u64,
        id: &str,
        instance: Option<proxy::RecordInstance>,
        tags: Option<Vec<String>>,
        notes: Option<String>,
    ) -> anyhow::Result<()> {
        self.update_annotations_for_identity_inner(generation, id, instance, tags, notes, false)
    }
    fn update_annotations_for_identity_inner(
        &mut self,
        generation: u64,
        id: &str,
        instance: Option<proxy::RecordInstance>,
        tags: Option<Vec<String>>,
        notes: Option<String>,
        persist_snapshot: bool,
    ) -> anyhow::Result<()> {
        self.ensure_generation(generation)?;
        anyhow::ensure!(
            self.proxy_instances.get(id).copied() == instance,
            "Traffic record changed while saving session annotation"
        );
        self.annotate_with_snapshot(
            id,
            |record| {
                if let Some(tags) = &tags {
                    record.metadata.tags.clone_from(tags);
                }
                if let Some(notes) = &notes {
                    record.metadata.notes = (!notes.is_empty()).then(|| notes.clone());
                }
            },
            persist_snapshot,
        )?;
        if let Some(instance) = instance {
            if tags.is_some() || notes.is_some() {
                let overrides = self
                    .annotation_overrides
                    .entry(id.to_owned())
                    .or_insert_with(|| AnnotationOverrides {
                        instance,
                        notes: None,
                        tags: None,
                    });
                if overrides.instance != instance {
                    *overrides = AnnotationOverrides {
                        instance,
                        notes: None,
                        tags: None,
                    };
                }
                if let Some(tags) = tags {
                    overrides.tags = Some(tags);
                }
                if let Some(notes) = notes {
                    overrides.notes = Some((!notes.is_empty()).then_some(notes));
                }
            }
        }
        Ok(())
    }
    fn ensure_generation(&self, generation: u64) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.generation == generation,
            "Traffic dataset changed while saving session annotation"
        );
        Ok(())
    }
    fn annotate(
        &mut self,
        id: &str,
        apply: impl FnOnce(&mut proxy::TrafficRecord),
    ) -> anyhow::Result<()> {
        self.annotate_with_snapshot(id, apply, true)
    }
    fn annotate_with_snapshot(
        &mut self,
        id: &str,
        apply: impl FnOnce(&mut proxy::TrafficRecord),
        persist_snapshot: bool,
    ) -> anyhow::Result<()> {
        let revision_cell = self.candidate_revision_cell(id);
        if let Some(record) = self
            .hot
            .iter_mut()
            .find(|record| record_id(record.as_ref()) == Some(id))
        {
            let TrafficRecord::Proxy(proxy) = Arc::make_mut(record) else {
                anyhow::bail!("Traffic notes are only supported for proxy records");
            };
            if let Some(cell) = &revision_cell {
                let mut revision = cell
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                apply(proxy);
                *revision = revision.wrapping_add(1);
            } else {
                apply(proxy);
            }
            if persist_snapshot && self.full_persistence {
                self.persist();
            }
            self.change_revision = self.change_revision.wrapping_add(1);
            return Ok(());
        }
        // Publish filter metadata and its candidate revision only after a
        // successful cold-store write; no revision mutex spans disk access.
        if let Some(index) = self.cold.iter().position(|row| row.id == id)
            && let Some(spill) = &self.spill
        {
            let mut record = spill
                .get(id)
                .map_err(|error| anyhow::anyhow!("read cold record: {error}"))?
                .ok_or_else(|| anyhow::anyhow!("Proxy traffic record not found: {id}"))?;
            if let TrafficRecord::Proxy(proxy) = &mut record {
                apply(proxy);
                let tags = proxy.metadata.tags.clone();
                spill
                    .put(proxy)
                    .map_err(|error| anyhow::anyhow!("update cold record: {error}"))?;
                self.cold[index].tags = tags;
            }
            self.bump_candidate_revision_cell(revision_cell);
            self.change_revision = self.change_revision.wrapping_add(1);
            return Ok(());
        }

        anyhow::bail!("Proxy traffic record not found: {id}")
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Version accepted traffic mutations independently from clear/reuse generations.
    pub fn change_revision(&self) -> u64 {
        self.change_revision
    }

    /// Track a stored history candidate while a UI request is in flight.
    /// The cell is shared by concurrent requests for the same ID and updated
    /// only when that ID changes or leaves retention.
    fn candidate_revision_cell(&self, id: &str) -> Option<std::sync::Arc<std::sync::Mutex<u64>>> {
        self.candidate_revisions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(id)
            .and_then(std::sync::Weak::upgrade)
    }

    fn bump_candidate_revision_cell(&self, cell: Option<std::sync::Arc<std::sync::Mutex<u64>>>) {
        if let Some(cell) = cell {
            let mut revision = cell
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            *revision = revision.wrapping_add(1);
        }
    }

    fn bump_candidate_revisions(&self, affected: impl Fn(&str) -> bool) {
        let cells = {
            let mut revisions = self
                .candidate_revisions
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            revisions.retain(|_, revision| revision.strong_count() > 0);
            revisions
                .iter()
                .filter(|(id, _)| affected(id))
                .filter_map(|(_, revision)| revision.upgrade())
                .collect::<Vec<_>>()
        };
        for cell in cells {
            self.bump_candidate_revision_cell(Some(cell));
        }
    }

    /// Track a stored history candidate while a UI request is in flight.
    /// The cell is shared by concurrent requests for the same ID and updated
    /// when that ID changes, its annotations change, or it leaves retention.
    pub fn track_candidate_revision(
        &self,
        id: &str,
    ) -> Option<(std::sync::Arc<std::sync::Mutex<u64>>, u64)> {
        if !self.contains_proxy(id) {
            return None;
        }
        let mut revisions = self
            .candidate_revisions
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        revisions.retain(|_, revision| revision.strong_count() > 0);
        let cell = revisions
            .get(id)
            .and_then(std::sync::Weak::upgrade)
            .unwrap_or_else(|| {
                let cell = std::sync::Arc::new(std::sync::Mutex::new(0));
                revisions.insert(id.to_owned(), std::sync::Arc::downgrade(&cell));
                cell
            });
        let revision = *cell
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        Some((cell, revision))
    }

    pub fn contains_proxy(&self, id: &str) -> bool {
        self.cold_ids.contains(id)
            || self
                .hot
                .iter()
                .any(|item| item.as_proxy().is_some_and(|record| record.id == id))
    }

    fn clear_failure(
        &mut self,
        kind: ClearFailureKind,
        copy: Option<RecoverySnapshot>,
        _cause: impl fmt::Display,
    ) -> ClearFailure {
        let (recovery_copy, ticket) =
            self.finish_clear_copy(copy, kind == ClearFailureKind::SpillRestoreFailed);
        ClearFailure {
            kind,
            generation: self.generation,
            recovery_copy,
            ticket,
            #[cfg(test)]
            fixture_detail: format!("{_cause:#}"),
        }
    }

    pub fn clear_scope(&self) -> ClearScope {
        ClearScope {
            generation: self.generation,
            epoch: self.publication_epoch.capture(),
            change_revision: self.change_revision,
            hot: self.hot.len(),
            cold: self.cold.len(),
            snapshot_enabled: self.full_persistence,
            spill_enabled: self.spill.is_some(),
            recovery: self
                .retained_copies
                .last()
                .filter(|copy| copy.ticket.epoch == self.publication_epoch.capture())
                .map(|copy| copy.ticket.version),
        }
    }

    /// The caller holds the same store guard through comparison and commit.
    pub fn clear_if_unchanged(&mut self, expected: ClearScope) -> ClearResult {
        if self.clear_scope() != expected {
            return Err(self.clear_failure(
                ClearFailureKind::ScopeChanged,
                None,
                "stale confirmation",
            ));
        }
        self.clear()
    }

    pub fn clear(&mut self) -> ClearResult {
        use ClearFailureKind::*;
        let copy = if self.full_persistence {
            let stage = if self.clear_scope().recovery_pending() {
                RefreshRecovery
            } else {
                PrepareRecovery
            };
            let copy = self
                .prepare_clear_recovery()
                .map_err(|cause| self.clear_failure(stage, None, cause))?;
            if let Err(cause) = self.write_empty_snapshot() {
                return Err(self.clear_failure(ReplaceSnapshot, Some(copy), cause));
            }
            Some(copy)
        } else {
            None
        };
        if let Some(spill) = &self.spill
            && let Err(cause) = spill.clear()
        {
            if !self.full_persistence {
                return Err(self.clear_failure(SpillWithoutSnapshot, None, cause));
            }
            if let Err(restore) = self.restore_clear_snapshot() {
                return Err(self.clear_failure(
                    SpillRestoreFailed,
                    copy,
                    format_args!("{cause}; {restore:#}"),
                ));
            }
            return Err(self.clear_failure(SpillSnapshotRestored, copy, cause));
        }

        // The SQLite DELETE has committed (or no spill was enabled). There is
        // no rollback from here. Retire all references before residual cleanup.
        self.publication_epoch.advance();
        self.generation = self.generation.wrapping_add(1);
        self.change_revision = self.change_revision.wrapping_add(1);
        self.proxy_instances.clear();
        self.annotation_overrides.clear();
        self.hot.clear();
        self.hot_bytes = 0;
        self.cold.clear();
        self.cold_ids.clear();
        self.bump_candidate_revisions(|_| true);

        let (recovery_copy, ticket) = self.finish_clear_copy(copy, false);
        Ok(ClearCommit {
            generation: self.generation,
            recovery_copy,
            ticket,
        })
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

    fn store_with_clear_fixture(dir: &std::path::Path) -> anyhow::Result<TrafficStore> {
        let mut store = TrafficStore::new_in(dir, true, true);
        store.add_traffic_record(owned_proxy_record("clear-hot", 8));
        let cold = owned_proxy_record("clear-cold", 32);
        let summary = TrafficStore::spill_proxy(
            store.spill.as_ref().expect("isolated spill database"),
            cold.as_proxy().expect("proxy fixture"),
            RecordOrigin::Live,
        )?;
        store.cold_ids.insert(summary.id.clone());
        store.cold.push(summary);
        Ok(store)
    }

    #[test]
    fn disabling_spill_invalidates_only_removed_candidates_even_if_delete_fails()
    -> anyhow::Result<()> {
        for fail in [false, true] {
            let dir = tempfile::tempdir()?;
            let mut store = store_with_clear_fixture(dir.path())?;
            let scope = store.clear_scope();
            let (hot, before_hot) = store.track_candidate_revision("clear-hot").unwrap();
            let (cold, before_cold) = store.track_candidate_revision("clear-cold").unwrap();
            if fail {
                store.spill.as_ref().unwrap().inject_clear_failure()?;
            }
            store.set_body_spill(false);
            assert!(scope.same_dataset(store.clear_scope()));
            assert_eq!(store.change_revision(), scope.change_revision() + 1);
            assert_eq!(*cold.lock().unwrap(), before_cold + 1);
            assert!(store.track_candidate_revision("clear-cold").is_none());
            assert!(store.get_by_id("clear-cold").is_none());
            assert!(store.get_by_id("clear-hot").is_some());
            let (current, after_hot) = store.track_candidate_revision("clear-hot").unwrap();
            assert!(Arc::ptr_eq(&hot, &current));
            assert_eq!(after_hot, before_hot);

            store.set_body_spill(false);
            store.set_body_spill(true);
            assert!(store.clear_scope().spill_enabled());
            assert!(store.cold_summaries().is_empty());
            store.set_body_spill(false);
            assert_eq!(store.change_revision(), scope.change_revision() + 1);
            assert_eq!(*cold.lock().unwrap(), before_cold + 1);
            assert_eq!(*hot.lock().unwrap(), before_hot);
        }
        Ok(())
    }

    #[test]
    fn clear_scope_covers_cold_rows_settings_and_store_identity() -> anyhow::Result<()> {
        let a = tempfile::tempdir()?;
        let b = tempfile::tempdir()?;
        let mut first = store_with_clear_fixture(a.path())?;
        let mut second = store_with_clear_fixture(b.path())?;
        let scope = first.clear_scope();
        assert_eq!(scope.record_count(), 2);
        assert_eq!(scope.generation(), second.generation());
        assert_eq!(scope.change_revision(), second.change_revision());
        assert_eq!(
            second.clear_if_unchanged(scope).unwrap_err().kind(),
            ClearFailureKind::ScopeChanged
        );
        assert!(second.get_by_id("clear-cold").is_some());
        first.set_full_persistence(false);
        assert_eq!(
            first.clear_if_unchanged(scope).unwrap_err().kind(),
            ClearFailureKind::ScopeChanged
        );
        assert!(first.get_by_id("clear-cold").is_some());
        assert!(first.get_by_id("clear-hot").is_some());
        Ok(())
    }

    #[cfg(unix)]
    #[test]
    fn manual_recovery_ticket_rejects_another_store_refresh_replacement_and_removal()
    -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let mut store = store_with_clear_fixture(dir.path())?;
        store.spill.as_ref().unwrap().inject_clear_failure()?;
        store.fail_clear_snapshot_restore_once();
        let failure = store.clear().unwrap_err();
        assert_eq!(failure.kind(), ClearFailureKind::SpillRestoreFailed);
        let ticket = failure.recovery_ticket().unwrap();
        let path = store
            .recovery_location(ticket)
            .expect("owned copy")
            .to_owned();
        assert!(path.starts_with(dir.path()));
        assert!(std::fs::read_to_string(&path)?.contains("clear-hot"));
        assert_eq!(std::fs::read_to_string(dir.path().join(STORE_FILE))?, "[]");
        let second_dir = tempfile::tempdir()?;
        let mut second = store_with_clear_fixture(second_dir.path())?;
        second.fail_clear_recovery_cleanup_once();
        let residual = second.clear()?.recovery_ticket().unwrap();
        assert!(second.recovery_location(ticket).is_none());
        assert!(second.recovery_location(residual).is_some());
        store.fail_clear_snapshot_restore_once();
        let next = store.clear().unwrap_err().recovery_ticket().unwrap();
        assert_ne!(ticket, next);
        assert_eq!(store.recovery_location(ticket), Some(path.as_path()));
        let second_path = store.recovery_location(next).unwrap().to_owned();
        assert_ne!(path, second_path);
        let saved = dir.path().join("secured");
        std::fs::rename(&path, &saved)?;
        assert!(store.recovery_location(ticket).is_none());
        std::fs::write(&path, "unrelated")?;
        assert!(store.recovery_location(ticket).is_none());
        assert_eq!(std::fs::read_to_string(&path)?, "unrelated");
        // Ordinary clear cannot replace or delete a same-name sentinel.
        store.spill.as_ref().unwrap().remove_clear_failure()?;
        assert_eq!(store.clear()?.recovery_ticket(), None);
        assert_eq!(std::fs::read_to_string(&path)?, "unrelated");
        assert_eq!(store.recovery_location(next), Some(second_path.as_path()));
        std::fs::remove_file(&path)?;
        std::os::unix::fs::symlink(&saved, &path)?;
        assert!(store.recovery_location(ticket).is_none());
        store.add_traffic_record(owned_proxy_record("new-generation", 8));
        store.clear()?;
        assert_eq!(std::fs::read_link(&path)?, saved);
        assert!(std::fs::read_to_string(saved)?.contains("clear-hot"));
        assert!(store.recovery_location(ticket).is_none());
        assert_eq!(store.recovery_location(next), Some(second_path.as_path()));
        Ok(())
    }

    #[test]
    fn wrong_scope_never_grants_a_ticket_and_a_new_confirmation_keeps_the_original()
    -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let mut store = store_with_clear_fixture(dir.path())?;
        let stale = store.clear_scope();
        store.spill.as_ref().unwrap().inject_clear_failure()?;
        store.fail_clear_snapshot_restore_once();
        let failed = store.clear_if_unchanged(stale).unwrap_err();
        let ticket = failed.recovery_ticket().unwrap();
        let path = store.retained_copies.last().unwrap().path.clone();
        let original = std::fs::read(&path)?;
        let current = store.clear_scope();
        assert_ne!(stale, current);
        let foreign = tempfile::tempdir()?;
        let other = store_with_clear_fixture(foreign.path())?;
        for scope in [stale, other.clear_scope()] {
            let error = store.clear_if_unchanged(scope).unwrap_err();
            assert_eq!(error.kind(), ClearFailureKind::ScopeChanged);
            assert_eq!(error.recovery_ticket(), None);
            assert_eq!(error.recovery_copy(), RecoveryCopy::None);
            assert_eq!(store.clear_scope(), current);
        }
        store.spill.as_ref().unwrap().remove_clear_failure()?;
        store.add_traffic_record(owned_proxy_record("next-activity", 16));
        assert_eq!(
            store.clear_if_unchanged(current).unwrap_err().kind(),
            ClearFailureKind::ScopeChanged
        );
        store.fail_clear_recovery_cleanup_once();
        let fresh = store.clear_scope();
        let residual = store.clear_if_unchanged(fresh)?.recovery_ticket().unwrap();
        assert_ne!(ticket, residual);
        assert_eq!(ticket.epoch, residual.epoch);
        assert_ne!(ticket.epoch, store.clear_scope().epoch);
        assert_eq!(std::fs::read(&path)?, original);
        let residual_path = &store.retained_copies.last().unwrap().path;
        assert_ne!(residual_path, &path);
        assert!(std::fs::read_to_string(residual_path)?.contains("next-activity"));
        #[cfg(unix)]
        {
            assert_eq!(store.recovery_location(ticket), Some(path.as_path()));
            assert_eq!(
                store.recovery_location(residual),
                Some(residual_path.as_path())
            );
        }
        Ok(())
    }

    #[test]
    fn committed_clear_cleanup_failure_retires_cold_index_and_epoch() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let mut store = store_with_clear_fixture(dir.path())?;
        let epoch = store.publication_epoch();
        let old_epoch = epoch.capture();
        let revision = store.change_revision();
        let generation = store.generation();
        let delayed = TrafficPublication::tracked(owned_proxy_record("clear-hot", 8), None, &epoch);
        assert!(store.get_by_id("clear-cold").is_some());
        store.fail_clear_recovery_cleanup_once();
        let receipt = store.clear()?;
        assert_eq!(
            receipt.recovery_copy(),
            RecoveryCopy::CleanupFailed(std::io::ErrorKind::PermissionDenied)
        );
        assert_eq!(receipt.generation(), generation + 1);
        assert_eq!(store.generation(), receipt.generation());
        assert_eq!(store.change_revision(), revision + 1);
        assert_ne!(epoch.capture(), old_epoch);
        store.add_publication(delayed);
        assert!(store.is_empty());
        assert!(store.cold_ids.is_empty());
        assert!(store.get_by_id("clear-cold").is_none());
        assert_eq!(store.spill.as_ref().expect("spill").count()?, 0);
        let copy = store
            .retained_copies
            .last()
            .expect("copy left for cleanup")
            .path
            .clone();
        assert!(std::fs::read_to_string(&copy)?.contains("clear-hot"));
        assert_eq!(std::fs::read_to_string(dir.path().join(STORE_FILE))?, "[]");
        drop(store);
        let reopened = TrafficStore::new_in(dir.path(), true, true);
        assert!(reopened.is_empty());
        assert!(reopened.get_by_id("clear-cold").is_none());
        assert!(copy.is_file());
        Ok(())
    }

    #[test]
    fn clear_keep_and_rollback_cleanup_failures_preserve_live_details() -> anyhow::Result<()> {
        let dir = tempfile::tempdir()?;
        let mut store = store_with_clear_fixture(dir.path())?;
        let active = dir.path().join(STORE_FILE);
        let snapshot = std::fs::read(&active)?;
        let epoch = store.publication_epoch().capture();
        let revision = store.change_revision();
        store
            .spill
            .as_ref()
            .expect("spill")
            .inject_clear_failure()?;
        store.fail_clear_keep_once = true;
        let prepare = store.clear().expect_err("abort before replacing snapshot");
        assert_eq!(prepare.kind(), ClearFailureKind::PrepareRecovery);
        assert_eq!(prepare.recovery_copy(), RecoveryCopy::None);
        assert_eq!(std::fs::read(&active)?, snapshot);

        store.fail_clear_recovery_cleanup_once();
        let rollback = store.clear().expect_err("spill delete failed");
        assert_eq!(rollback.kind(), ClearFailureKind::SpillSnapshotRestored);
        assert!(matches!(
            rollback.recovery_copy(),
            RecoveryCopy::CleanupFailed(_)
        ));
        assert_eq!(std::fs::read(&active)?, snapshot);
        assert_eq!(store.publication_epoch().capture(), epoch);
        assert_eq!(store.change_revision(), revision);
        assert_eq!(store.generation(), 0);
        assert!(store.get_by_id("clear-hot").is_some());
        assert!(store.get_by_id("clear-cold").is_some());
        let copy = store
            .retained_copies
            .last()
            .expect("retained copy")
            .path
            .clone();
        assert_eq!(std::fs::read(&copy)?, snapshot);

        store.fail_clear_snapshot_restore_once();
        let failed = store.clear().expect_err("restore also failed");
        assert_eq!(failed.kind(), ClearFailureKind::SpillRestoreFailed);
        assert_eq!(failed.recovery_copy(), RecoveryCopy::Retained);
        assert_eq!(std::fs::read_to_string(&active)?, "[]");
        store.set_full_persistence(false);
        assert_eq!(
            store.clear().expect_err("no rollback needed").kind(),
            ClearFailureKind::SpillWithoutSnapshot
        );
        assert_eq!(store.publication_epoch().capture(), epoch);
        assert!(store.get_by_id("clear-cold").is_some());
        store
            .spill
            .as_ref()
            .expect("spill")
            .remove_clear_failure()?;
        let retained = failed.recovery_ticket().unwrap();
        let origin = store.retained_copies.last().unwrap().path.clone();
        assert_eq!(retained.epoch, epoch);
        assert_ne!(origin, copy);
        assert!(store.clear_scope().recovery_pending());
        let commit = store.clear()?;
        assert_eq!(commit.recovery_copy(), RecoveryCopy::None);
        assert_eq!(commit.recovery_ticket(), None);
        assert!(!store.clear_scope().recovery_pending());
        assert_eq!(std::fs::read(copy)?, snapshot);
        assert_eq!(std::fs::read(&origin)?, snapshot);
        #[cfg(unix)]
        assert_eq!(store.recovery_location(retained), Some(origin.as_path()));
        Ok(())
    }

    #[test]
    fn clear_preserves_recovery_copy_when_snapshot_restore_fails() {
        let fixture_root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../target/clear-restart");
        std::fs::create_dir_all(&fixture_root).expect("create owned clear fixture root");
        let directory = tempfile::tempdir_in(&fixture_root).expect("create isolated clear fixture");
        let id = "clear-restore-failure";
        let spilled_id = "clear-restore-spilled-detail";
        let mut store = TrafficStore::new_in(directory.path(), true, true);
        let record = proxy_record("GET", "clear.example.test", "/", 200, false)
            .as_ref()
            .clone();
        let record = match record {
            TrafficRecord::Proxy(mut record) => {
                record.id = id.to_owned();
                TrafficRecord::Proxy(record)
            }
            _ => unreachable!(),
        };
        let instance = proxy::TrafficStorage::new_record_instance().expect("record identity");
        let epoch = store.publication_epoch();
        store.add_publication(TrafficPublication::tracked(
            record.clone(),
            Some(instance),
            &epoch,
        ));
        let spilled = proxy_record("POST", "clear.example.test", "/spilled", 201, false)
            .as_ref()
            .clone();
        let TrafficRecord::Proxy(mut spilled) = spilled else {
            unreachable!()
        };
        spilled.id = spilled_id.to_owned();
        spilled.timing.start_time = time::Timestamp::now().as_milliseconds() as u64;
        store
            .spill
            .as_ref()
            .expect("spill store enabled")
            .put(&spilled)
            .expect("seed persisted spill detail");
        store
            .cold
            .push(TrafficListRecord::from_record(&TrafficRecord::Proxy(
                spilled,
            )));
        store.cold_ids.insert(spilled_id.to_owned());
        store
            .spill
            .as_ref()
            .expect("spill store enabled")
            .inject_clear_failure()
            .expect("install isolated spill failure");
        store.fail_clear_snapshot_restore_once();

        let original_generation = store.generation();
        let error = store
            .clear()
            .expect_err("spill and restore failures must surface");
        assert!(error.to_string().contains("injected spill clear failure"));
        assert!(
            error
                .to_string()
                .contains("injected session snapshot restoration failure")
        );
        assert!(error.to_string().contains("cp -p --"));
        let recovery = store
            .retained_copies
            .last()
            .expect("failed restore keeps a recovery copy")
            .path
            .clone();
        assert!(
            std::fs::read_to_string(&recovery)
                .expect("read preserved recovery snapshot")
                .contains(id)
        );
        assert_eq!(
            std::fs::read_to_string(directory.path().join(STORE_FILE))
                .expect("read successfully cleared snapshot"),
            "[]"
        );
        assert_eq!(store.generation(), original_generation);
        assert!(store.contains_proxy(id));
        assert_eq!(store.proxy_instance(id), Some(instance));
        assert!(store.get_by_id(id).is_some());
        assert!(store.get_by_id(spilled_id).is_some());

        let reopened = TrafficStore::new_in(directory.path(), true, true);
        assert!(reopened.list_records().is_empty());
        assert!(reopened.get_by_id(id).is_none());
        assert!(reopened.get_by_id(spilled_id).is_some());
        assert_eq!(
            store
                .spill
                .as_ref()
                .expect("spill store enabled")
                .count()
                .unwrap(),
            1
        );
        drop(reopened);

        let new_id = "clear-restore-new-session";
        let new_record = proxy_record("PUT", "clear.example.test", "/new", 202, false)
            .as_ref()
            .clone();
        let new_record = match new_record {
            TrafficRecord::Proxy(mut record) => {
                record.id = new_id.to_owned();
                TrafficRecord::Proxy(record)
            }
            _ => unreachable!(),
        };
        let new_instance = proxy::TrafficStorage::new_record_instance().expect("new identity");
        let epoch = store.publication_epoch();
        store.add_publication(TrafficPublication::tracked(
            new_record,
            Some(new_instance),
            &epoch,
        ));
        let prior_recovery = std::fs::read(&recovery).expect("read first recovery copy");
        let active_snapshot = std::fs::read(directory.path().join(STORE_FILE))
            .expect("read snapshot with newly persisted activity");
        assert!(String::from_utf8_lossy(&active_snapshot).contains(new_id));

        store.fail_clear_recovery_refresh_once();
        let refresh_error = store
            .clear()
            .expect_err("recovery refresh failure stops clear before replacement");
        let refresh_error_chain = format!("{refresh_error:#}");
        assert!(
            refresh_error_chain.contains("refresh clear recovery snapshot; clear has not started")
        );
        assert!(refresh_error_chain.contains("injected recovery snapshot refresh failure"));
        assert_eq!(
            std::fs::read(directory.path().join(STORE_FILE))
                .expect("original active snapshot survives refresh failure"),
            active_snapshot
        );
        assert_eq!(
            std::fs::read(&recovery).expect("original recovery copy survives refresh failure"),
            prior_recovery
        );
        assert_eq!(store.proxy_instance(new_id), Some(new_instance));

        store.fail_clear_snapshot_restore_once();
        let second_error = store
            .clear()
            .expect_err("second spill and restore failures surface");
        assert!(
            second_error
                .to_string()
                .contains("injected spill clear failure")
        );
        assert!(
            second_error
                .to_string()
                .contains("injected session snapshot restoration failure")
        );
        let refreshed = store.retained_copies.last().unwrap().path.clone();
        assert_ne!(recovery, refreshed);
        assert_eq!(std::fs::read(&recovery).unwrap(), prior_recovery);
        let refreshed_recovery = std::fs::read_to_string(&refreshed)
            .expect("read independent recovery copy made before second clear");
        assert!(refreshed_recovery.contains(id));
        assert!(refreshed_recovery.contains(new_id));
        assert_eq!(
            std::fs::read_to_string(directory.path().join(STORE_FILE))
                .expect("read empty main snapshot after second double failure"),
            "[]"
        );
        assert!(store.contains_proxy(id));
        assert!(store.contains_proxy(new_id));
        assert_eq!(store.proxy_instance(new_id), Some(new_instance));
        let reopened_after_second_failure = TrafficStore::new_in(directory.path(), true, true);
        assert!(reopened_after_second_failure.list_records().is_empty());
        assert!(
            reopened_after_second_failure
                .get_by_id(spilled_id)
                .is_some()
        );
        drop(reopened_after_second_failure);

        store
            .spill
            .as_ref()
            .expect("spill store enabled")
            .remove_clear_failure()
            .expect("remove isolated spill failure");
        store
            .clear()
            .expect("retry clear through the same entry point");
        assert!(store.is_empty());
        assert_eq!(store.proxy_instance(id), None);
        assert_eq!(store.retained_copies.len(), 2);
        assert_eq!(std::fs::read(&recovery).unwrap(), prior_recovery);
        assert_eq!(
            std::fs::read_to_string(&refreshed).unwrap(),
            refreshed_recovery
        );
        #[cfg(unix)]
        {
            assert_eq!(
                store.recovery_location(error.recovery_ticket().unwrap()),
                Some(recovery.as_path())
            );
            assert_eq!(
                store.recovery_location(second_error.recovery_ticket().unwrap()),
                Some(refreshed.as_path())
            );
        }
        let reopened = TrafficStore::new_in(directory.path(), true, true);
        assert!(reopened.list_records().is_empty());
        assert!(reopened.get_by_id(id).is_none());
        assert!(reopened.get_by_id(spilled_id).is_none());
        assert!(reopened.get_by_id(new_id).is_none());
        assert_eq!(
            store
                .spill
                .as_ref()
                .expect("spill store enabled")
                .count()
                .unwrap(),
            0
        );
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

    #[test]
    fn generation_guard_rejects_hung_old_annotation_after_same_id_reappears() {
        let directory = tempfile::tempdir().expect("isolated test directory");
        let mut store = TrafficStore::new_in(directory.path(), false, false);
        let first = proxy_record("GET", "same.example.test", "/first", 200, true);
        let id = first.as_proxy().expect("fixture proxy record").id.clone();
        store.add_traffic_record(first.as_ref().clone());
        let old_generation = store.generation();

        // A's save is delayed while clear/re-import installs B with the same ID.
        store.clear().expect("clear before reimport");
        let mut second = first.as_ref().clone();
        if let TrafficRecord::Proxy(record) = &mut second {
            record.request.path = "/second".to_owned();
        }
        store.add_traffic_record(second);

        assert!(
            store
                .update_notes_for_generation(old_generation, &id, "stale A".into())
                .is_err()
        );
        let current = store.get_by_id(&id).expect("B remains available");
        assert_eq!(
            current.as_proxy().and_then(|r| r.metadata.notes.as_deref()),
            None
        );

        let generation = store.generation();
        store
            .update_notes_for_generation(generation, &id, "current B".into())
            .expect("current generation can save");
        assert_eq!(
            store
                .get_by_id(&id)
                .and_then(|r| r.as_proxy().and_then(|p| p.metadata.notes.clone())),
            Some("current B".into())
        );
    }

    #[test]
    fn delayed_old_proxy_publication_cannot_replace_newer_same_id_record() {
        let directory = tempfile::tempdir().expect("isolated test directory");
        let mut store = TrafficStore::new_in(directory.path(), false, false);
        let mut record_a = (*proxy_record("GET", "same.example.test", "/A", 200, true)).clone();
        let id = record_a.as_proxy().expect("A proxy").id.clone();
        if let TrafficRecord::Proxy(record) = &mut record_a {
            record.id.clone_from(&id);
        }
        let instance_a = proxy::TrafficStorage::new_record_instance().expect("A identity");
        let instance_b = proxy::TrafficStorage::new_record_instance().expect("B identity");
        let epoch = store.publication_epoch();
        store.add_publication(TrafficPublication::tracked(
            record_a,
            Some(instance_a),
            &epoch,
        ));

        let mut record_b = (*proxy_record("GET", "same.example.test", "/B", 201, true)).clone();
        if let TrafficRecord::Proxy(record) = &mut record_b {
            record.id.clone_from(&id);
        }
        store.add_publication(TrafficPublication::tracked(
            record_b,
            Some(instance_b),
            &epoch,
        ));
        let mut delayed_a =
            (*proxy_record("GET", "same.example.test", "/late-A", 202, true)).clone();
        if let TrafficRecord::Proxy(record) = &mut delayed_a {
            record.id.clone_from(&id);
        }
        store.add_publication(TrafficPublication::tracked(
            delayed_a,
            Some(instance_a),
            &epoch,
        ));

        let current = store.get_by_id(&id).expect("B remains available");
        let current = current.as_proxy().expect("B proxy");
        assert_eq!(current.request.path, "/B");
        assert_eq!(store.proxy_instance(&id), Some(instance_b));
    }

    #[test]
    fn clear_epoch_rejects_delayed_tracked_and_untracked_publications() {
        let directory = tempfile::tempdir().expect("isolated store directory");
        let mut store = TrafficStore::new_in(directory.path(), false, false);
        let epoch = store.publication_epoch();
        let old_generation = epoch.capture();
        let old_id = "delayed-old-a";
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let mut old_proxy =
            (*proxy_record("GET", "same.example.test", "/old-a", 200, true)).clone();
        if let TrafficRecord::Proxy(record) = &mut old_proxy {
            record.id = old_id.into();
        }
        tx.send(TrafficPublication::with_generation(
            old_proxy,
            Some(proxy::TrafficStorage::new_record_instance().expect("old identity")),
            old_generation,
        ))
        .expect("enqueue old A");
        let mut failed_save =
            (*proxy_record("GET", "same.example.test", "/failed-save-a", 500, true)).clone();
        if let TrafficRecord::Proxy(record) = &mut failed_save {
            record.id = old_id.into();
        }
        tx.send(TrafficPublication::with_generation(
            failed_save,
            Some(proxy::TrafficStorage::new_record_instance().expect("failed-save identity")),
            old_generation,
        ))
        .expect("enqueue failed-save-shaped A");
        tx.send(TrafficPublication::with_generation(
            TrafficRecord::Capture(RawTraffic {
                timestamp: 1,
                source: "source".into(),
                destination: "destination".into(),
                protocol: "tcp".into(),
                size: 1,
                metadata: HashMap::new(),
                raw_bytes: Vec::new(),
                captured_length: 0,
                truncated: false,
                layers: Vec::new(),
            }),
            None,
            old_generation,
        ))
        .expect("enqueue old untracked A");

        store.clear().expect("first clear");
        store.clear().expect("second clear");
        while let Ok(publication) = rx.try_recv() {
            store.add_publication(publication);
        }
        assert!(store.get_by_id(old_id).is_none());
        assert!(store.list_records().is_empty());

        let new_generation = epoch.capture();
        let mut new_record =
            (*proxy_record("GET", "same.example.test", "/new-b", 201, true)).clone();
        if let TrafficRecord::Proxy(record) = &mut new_record {
            record.id = old_id.into();
            record.metadata.notes = Some("B note".into());
        }
        tx.send(TrafficPublication::with_generation(
            new_record,
            None,
            new_generation,
        ))
        .expect("enqueue new B");
        store.add_publication(rx.try_recv().expect("receive new B"));
        assert_eq!(
            store.get_by_id(old_id).and_then(|record| record
                .as_proxy()
                .and_then(|record| record.metadata.notes.clone())),
            Some("B note".into())
        );
        let mut delayed_after_b =
            (*proxy_record("GET", "same.example.test", "/late-old-a", 202, true)).clone();
        if let TrafficRecord::Proxy(record) = &mut delayed_after_b {
            record.id = old_id.into();
        }
        tx.send(TrafficPublication::with_generation(
            delayed_after_b,
            None,
            old_generation,
        ))
        .expect("enqueue old A after B");
        store.add_publication(rx.try_recv().expect("receive old A after B"));
        assert_eq!(
            store
                .get_by_id(old_id)
                .and_then(|record| record.as_proxy().map(|record| record.request.path.clone())),
            Some("/new-b".into())
        );
        let mut rebuilt = TrafficStore::new_in(directory.path(), false, false);
        assert_ne!(rebuilt.publication_epoch().capture(), old_generation);
        let stale_after_rebuild = TrafficPublication::with_generation(
            (*proxy_record("GET", "same.example.test", "/old-after-rebuild", 203, true)).clone(),
            None,
            old_generation,
        );
        rebuilt.add_publication(stale_after_rebuild);
        assert!(rebuilt.list_records().is_empty());
    }

    #[test]
    fn actual_proxy_and_tunnel_ingress_queues_fence_old_a_and_accept_new_b() {
        let directory = tempfile::tempdir().expect("isolated store directory");
        let mut proxy_store = TrafficStore::new_in(directory.path(), false, false);
        let proxy_epoch = proxy_store.publication_epoch();
        let (proxy_tx, mut proxy_rx) = tokio::sync::mpsc::unbounded_channel();
        let proxy_sender = proxy::TrafficRecordSender::new(proxy_tx, proxy_epoch.shared_counter());
        let flow_sender = proxy_sender.capture();
        let id = "same-proxy-id";
        let mut old_a = proxy_record("GET", "epoch.test", "/A", 200, true)
            .as_proxy()
            .expect("proxy A")
            .clone();
        old_a.id = id.into();
        flow_sender.send(old_a).expect("queue proxy A");

        proxy_store.clear().expect("clear proxy store");
        let old_a = proxy_rx.try_recv().expect("release proxy A after clear");
        proxy_store.add_publication(TrafficPublication::with_generation(
            TrafficRecord::Proxy(Box::new(old_a.record)),
            None,
            old_a.dataset_generation,
        ));
        assert!(proxy_store.get_by_id(id).is_none());

        let mut new_b = proxy_record("GET", "epoch.test", "/B", 201, true)
            .as_proxy()
            .expect("proxy B")
            .clone();
        new_b.id = id.into();
        proxy_sender.capture().send(new_b).expect("queue proxy B");
        let new_b = proxy_rx.try_recv().expect("receive proxy B");
        proxy_store.add_publication(TrafficPublication::with_generation(
            TrafficRecord::Proxy(Box::new(new_b.record)),
            None,
            new_b.dataset_generation,
        ));
        let mut old_terminal = proxy_record("GET", "epoch.test", "/A-terminal", 202, true)
            .as_proxy()
            .expect("proxy A terminal")
            .clone();
        old_terminal.id = id.into();
        flow_sender
            .send(old_terminal)
            .expect("queue old proxy A terminal");
        let old_terminal = proxy_rx.try_recv().expect("release old A terminal");
        proxy_store.add_publication(TrafficPublication::with_generation(
            TrafficRecord::Proxy(Box::new(old_terminal.record)),
            None,
            old_terminal.dataset_generation,
        ));
        assert_eq!(
            proxy_store
                .get_by_id(id)
                .and_then(|record| record.as_proxy().map(|record| record.request.path.clone())),
            Some("/B".into())
        );

        let mut tunnel_store = TrafficStore::new_in(directory.path(), false, false);
        let tunnel_epoch = tunnel_store.publication_epoch();
        let (tunnel_tx, mut tunnel_rx) = tokio::sync::mpsc::unbounded_channel();
        let tunnel_sender =
            tunnel_gateway::TunnelRecordSender::new(tunnel_tx, tunnel_epoch.shared_counter());
        let mut tunnel_a = proxy_record("GET", "epoch.test", "/tunnel-A", 210, true)
            .as_proxy()
            .expect("tunnel A")
            .clone();
        tunnel_a.id = id.into();
        tunnel_sender.send(tunnel_a).expect("queue tunnel A");
        tunnel_store.clear().expect("first tunnel clear");
        tunnel_store.clear().expect("second tunnel clear");
        let tunnel_a = tunnel_rx.try_recv().expect("release tunnel A after clears");
        tunnel_store.add_publication(TrafficPublication::with_generation(
            TrafficRecord::Proxy(Box::new(tunnel_a.record)),
            None,
            tunnel_a.dataset_generation,
        ));
        assert!(tunnel_store.get_by_id(id).is_none());
        let mut tunnel_b = proxy_record("GET", "epoch.test", "/tunnel-B", 211, true)
            .as_proxy()
            .expect("tunnel B")
            .clone();
        tunnel_b.id = id.into();
        tunnel_sender.send(tunnel_b).expect("queue tunnel B");
        let tunnel_b = tunnel_rx.try_recv().expect("receive tunnel B");
        tunnel_store.add_publication(TrafficPublication::with_generation(
            TrafficRecord::Proxy(Box::new(tunnel_b.record)),
            None,
            tunnel_b.dataset_generation,
        ));
        assert_eq!(
            tunnel_store
                .get_by_id(id)
                .and_then(|record| record.as_proxy().map(|record| record.request.path.clone())),
            Some("/tunnel-B".into())
        );
    }

    #[tokio::test]
    async fn clear_and_proxy_queue_receive_share_store_mutex() {
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            let directory = tempfile::tempdir().expect("isolated store directory");
            let store = std::sync::Arc::new(tokio::sync::Mutex::new(TrafficStore::new_in(
                directory.path(),
                false,
                false,
            )));
            let epoch = store.lock().await.publication_epoch();
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            let sender = proxy::TrafficRecordSender::new(tx, epoch.shared_counter());
            let mut old_a = proxy_record("GET", "mutex.test", "/A", 220, true)
                .as_proxy()
                .expect("proxy A")
                .clone();
            old_a.id = "mutex-shared-id".into();
            sender
                .capture()
                .send(old_a)
                .expect("enqueue A before clear");

            store.lock().await.clear().expect("clear test store");
            let mut new_b = proxy_record("GET", "mutex.test", "/B", 221, true)
                .as_proxy()
                .expect("proxy B")
                .clone();
            new_b.id = "mutex-shared-id".into();
            sender.capture().send(new_b).expect("enqueue B after clear");

            let queued_a = rx.recv().await.expect("receive delayed A");
            store
                .lock()
                .await
                .add_publication(TrafficPublication::with_generation(
                    TrafficRecord::Proxy(Box::new(queued_a.record)),
                    None,
                    queued_a.dataset_generation,
                ));
            assert!(store.lock().await.get_by_id("mutex-shared-id").is_none());

            let queued_b = rx.recv().await.expect("receive B");
            store
                .lock()
                .await
                .add_publication(TrafficPublication::with_generation(
                    TrafficRecord::Proxy(Box::new(queued_b.record)),
                    None,
                    queued_b.dataset_generation,
                ));
            assert_eq!(
                store
                    .lock()
                    .await
                    .get_by_id("mutex-shared-id")
                    .and_then(|record| record.as_proxy().map(|record| record.request.path.clone())),
                Some("/B".into())
            );
        })
        .await
        .expect("in-memory store/queue synchronization test timed out");
    }

    #[tokio::test]
    async fn delayed_first_proxy_save_cannot_reserve_or_replace_after_clear() {
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            let directory = tempfile::tempdir().expect("isolated store directory");
            let store = std::sync::Arc::new(tokio::sync::Mutex::new(TrafficStore::new_in(
                directory.path(),
                false,
                false,
            )));
            let storage = proxy::TrafficStorage::memory_for_tests(1).await;
            let epoch = store.lock().await.publication_epoch();
            let epoch_counter = epoch.shared_counter();
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            let sender = proxy::TrafficRecordSender::new(tx, epoch_counter.clone());

            let mut old_a = proxy_record("GET", "first-save.test", "/old-A", 230, true)
                .as_proxy()
                .expect("old A")
                .clone();
            old_a.id = "synthetic-first-save-shared-id".into();
            let old_a_id = old_a.id.clone();
            sender
                .capture()
                .send(old_a)
                .expect("enqueue old A before clear");
            let old_a = rx.try_recv().expect("retain pre-clear A without token");
            let old_generation = old_a.dataset_generation;
            let mut b_instances = std::collections::HashMap::new();
            let mut b_instance_generation = None;
            let mut prior_same_id = proxy_record("GET", "first-save.test", "/prior-A", 229, true)
                .as_proxy()
                .expect("prior A")
                .clone();
            prior_same_id.id.clone_from(&old_a_id);
            let prior = proxy::persist_proxy_record(
                &storage,
                &mut b_instances,
                &mut b_instance_generation,
                proxy::StampedTrafficRecord {
                    record: prior_same_id,
                    dataset_generation: old_generation,
                },
                &epoch_counter,
            )
            .await;
            let prior_instance = prior.instance.expect("prior same-ID owner");

            storage
                .clear_dataset(|| async { store.lock().await.clear() })
                .await
                .expect("clear test traffic store");
            let new_generation = store.lock().await.publication_epoch().capture();
            assert_ne!(old_generation, new_generation);

            let mut b = proxy_record("GET", "first-save.test", "/new-B", 231, true)
                .as_proxy()
                .expect("new B")
                .clone();
            b.id.clone_from(&old_a_id);
            sender.send(b).expect("enqueue B after clear");
            let b = rx.try_recv().expect("receive B");
            let pending_b = proxy::persist_proxy_record(
                &storage,
                &mut b_instances,
                &mut b_instance_generation,
                b,
                &epoch_counter,
            )
            .await;
            let b_instance = pending_b.instance.expect("B identity");
            assert!(b_instance.is_newer_than(prior_instance));
            store
                .lock()
                .await
                .add_publication(TrafficPublication::with_generation(
                    TrafficRecord::Proxy(Box::new(pending_b.record)),
                    Some(b_instance),
                    pending_b.dataset_generation,
                ));

            let mut a_instances = std::collections::HashMap::new();
            let mut a_instance_generation = None;
            let stale_same_id = proxy::persist_proxy_record(
                &storage,
                &mut a_instances,
                &mut a_instance_generation,
                old_a,
                &epoch_counter,
            )
            .await;
            assert_eq!(stale_same_id.instance, None);
            assert!(
                a_instances.is_empty(),
                "rejected A must not seed its local token map"
            );
            let sql_b = storage
                .get(&old_a_id)
                .await
                .expect("read preserved B SQL")
                .expect("B SQL row");
            assert_eq!(sql_b.request.path, "/new-B");
            assert!(
                storage
                    .update_notes_for_instance(&old_a_id, b_instance, Some("B note"))
                    .await
                    .expect("B's identity remains valid")
            );

            let mut distinct_old =
                proxy_record("GET", "first-save.test", "/distinct-old-A", 232, true)
                    .as_proxy()
                    .expect("distinct old A")
                    .clone();
            distinct_old.id = "synthetic-distinct-old-id".into();
            let distinct_id = distinct_old.id.clone();
            let stale_distinct = proxy::persist_proxy_record(
                &storage,
                &mut a_instances,
                &mut a_instance_generation,
                proxy::StampedTrafficRecord {
                    record: distinct_old,
                    dataset_generation: old_generation,
                },
                &epoch_counter,
            )
            .await;
            assert_eq!(stale_distinct.instance, None);
            assert!(
                storage
                    .get(&distinct_id)
                    .await
                    .expect("read distinct ID")
                    .is_none()
            );

            let sql_b = storage
                .get(&old_a_id)
                .await
                .expect("read B after stale A")
                .expect("B row");
            assert_eq!(sql_b.request.path, "/new-B");
            assert_eq!(sql_b.metadata.notes.as_deref(), Some("B note"));
            let session_b = store
                .lock()
                .await
                .get_by_id(&old_a_id)
                .and_then(|record| record.as_proxy().map(|record| record.request.path.clone()));
            assert_eq!(session_b, Some("/new-B".into()));
        })
        .await
        .expect("first-save clear test timed out");
    }

    #[tokio::test]
    async fn clear_fifo_fences_old_a_and_pre_captured_c_but_keeps_p_and_new_b() {
        tokio::time::timeout(std::time::Duration::from_secs(10), async {
            let directory = tempfile::tempdir().expect("isolated store directory");
            let store = std::sync::Arc::new(tokio::sync::Mutex::new(TrafficStore::new_in(
                directory.path(),
                false,
                false,
            )));
            let storage = proxy::TrafficStorage::memory_for_tests(8).await;
            let epoch = store.lock().await.publication_epoch();
            let epoch_counter = epoch.shared_counter();
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
            let sender = proxy::TrafficRecordSender::new(tx, epoch_counter.clone());
            let mut instances = std::collections::HashMap::new();
            let mut instance_generation = None;

            let p = proxy_record("GET", "fifo.test", "/P", 240, true)
                .as_proxy()
                .expect("retained P")
                .clone();
            let p_id = p.id.clone();
            let pending_p = proxy::persist_proxy_record(
                &storage,
                &mut instances,
                &mut instance_generation,
                proxy::StampedTrafficRecord {
                    record: p,
                    dataset_generation: epoch.capture(),
                },
                &epoch_counter,
            )
            .await;
            let p_instance = pending_p.instance.expect("P identity");
            store
                .lock()
                .await
                .add_publication(TrafficPublication::with_generation(
                    TrafficRecord::Proxy(Box::new(pending_p.record)),
                    Some(p_instance),
                    pending_p.dataset_generation,
                ));

            let a = proxy_record("GET", "fifo.test", "/A", 241, true)
                .as_proxy()
                .expect("queued old A")
                .clone();
            let a_id = a.id.clone();
            sender
                .capture()
                .send(a)
                .expect("enqueue old A before clear");
            let flow_c = sender.capture();
            let c = proxy_record("GET", "fifo.test", "/C", 242, true)
                .as_proxy()
                .expect("pre-captured C")
                .clone();
            let c_id = c.id.clone();
            let old_generation = epoch.capture();
            let p_store_generation = store.lock().await.generation();

            storage
                .clear_dataset(|| async { store.lock().await.clear() })
                .await
                .expect("clear test traffic store");
            assert!(store.lock().await.get_by_id(&p_id).is_none());
            flow_c
                .send(c)
                .expect("first send C after clear keeps captured generation");
            let b = proxy_record("GET", "fifo.test", "/B", 243, true)
                .as_proxy()
                .expect("new B")
                .clone();
            let b_id = b.id.clone();
            sender.capture().send(b.clone()).expect("enqueue new B");
            assert_eq!(a_id != c_id && c_id != b_id && a_id != b_id, true);

            let queued_a = rx.recv().await.expect("receive queued A first");
            assert_eq!(queued_a.record.request.path, "/A");
            let stale_a = proxy::persist_proxy_record(
                &storage,
                &mut instances,
                &mut instance_generation,
                queued_a,
                &epoch_counter,
            )
            .await;
            assert_eq!(stale_a.instance, None);
            store
                .lock()
                .await
                .add_publication(TrafficPublication::with_generation(
                    TrafficRecord::Proxy(Box::new(stale_a.record)),
                    stale_a.instance,
                    stale_a.dataset_generation,
                ));
            assert!(storage.get(&a_id).await.expect("read A SQL").is_none());

            let queued_c = rx.recv().await.expect("receive delayed C second");
            assert_eq!(queued_c.dataset_generation, old_generation);
            let stale_c = proxy::persist_proxy_record(
                &storage,
                &mut instances,
                &mut instance_generation,
                queued_c,
                &epoch_counter,
            )
            .await;
            assert_eq!(stale_c.instance, None);
            store
                .lock()
                .await
                .add_publication(TrafficPublication::with_generation(
                    TrafficRecord::Proxy(Box::new(stale_c.record)),
                    stale_c.instance,
                    stale_c.dataset_generation,
                ));
            assert!(storage.get(&c_id).await.expect("read C SQL").is_none());

            let queued_b = rx.recv().await.expect("receive B third");
            let pending_b = proxy::persist_proxy_record(
                &storage,
                &mut instances,
                &mut instance_generation,
                queued_b,
                &epoch_counter,
            )
            .await;
            let b_instance = pending_b.instance.expect("B token");
            store
                .lock()
                .await
                .add_publication(TrafficPublication::with_generation(
                    TrafficRecord::Proxy(Box::new(pending_b.record)),
                    Some(b_instance),
                    pending_b.dataset_generation,
                ));
            assert!(
                storage
                    .update_notes_for_instance(&b_id, b_instance, Some("B note"))
                    .await
                    .expect("B SQL note")
            );
            {
                let mut guard = store.lock().await;
                let generation = guard.generation();
                guard
                    .update_notes_for_identity(generation, &b_id, Some(b_instance), "B note".into())
                    .expect("B store note");
            }

            let p_sql = storage
                .get(&p_id)
                .await
                .expect("read retained P")
                .expect("P row remains");
            assert_eq!(p_sql.request.path, "/P");
            assert!(
                storage
                    .update_notes_for_instance(&p_id, p_instance, Some("stale P"))
                    .await
                    .is_err()
            );
            let b_sql = storage.get(&b_id).await.expect("read B").expect("B row");
            assert_eq!(b_sql.metadata.notes.as_deref(), Some("B note"));
            let session = store.lock().await;
            assert!(session.get_by_id(&a_id).is_none());
            assert!(session.get_by_id(&c_id).is_none());
            assert!(session.get_by_id(&p_id).is_none());
            let session_b = session.get_by_id(&b_id).expect("B session row");
            assert_eq!(
                session_b
                    .as_proxy()
                    .and_then(|record| record.metadata.notes.as_deref()),
                Some("B note")
            );
            assert!(session.generation() > p_store_generation);
        })
        .await
        .expect("FIFO clear test timed out");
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
        store.clear().expect("clear store");
        assert_eq!(store.len(), 0);
        assert_eq!(store.retained_bytes(), 0);
    }
    #[test]
    fn untracked_same_id_publication_cannot_replace_owned_proxy_record() {
        let directory = tempfile::tempdir().expect("isolated test directory");
        let mut store = TrafficStore::new_in(directory.path(), false, false);
        let mut record_a =
            (*proxy_record("GET", "same.example.test", "/owned-A", 200, true)).clone();
        let id = record_a.as_proxy().expect("A proxy").id.clone();
        if let TrafficRecord::Proxy(record) = &mut record_a {
            record.id.clone_from(&id);
        }
        let instance_a = proxy::TrafficStorage::new_record_instance().expect("A identity");
        let epoch = store.publication_epoch();
        store.add_publication(TrafficPublication::tracked(
            record_a,
            Some(instance_a),
            &epoch,
        ));

        let mut untracked_b =
            (*proxy_record("GET", "same.example.test", "/untracked-B", 201, true)).clone();
        if let TrafficRecord::Proxy(record) = &mut untracked_b {
            record.id.clone_from(&id);
        }
        store.add_publication(TrafficPublication::untracked(untracked_b, &epoch));

        let current = store.get_by_id(&id).expect("owned A remains");
        assert_eq!(current.as_proxy().expect("proxy").request.path, "/owned-A");
        assert_eq!(store.proxy_instance(&id), Some(instance_a));
    }

    #[test]
    fn deferred_annotation_snapshot_changes_only_after_commit_and_reopens() {
        let directory = tempfile::tempdir().expect("isolated snapshot directory");
        let mut store = TrafficStore::new_in(directory.path(), true, false);
        let fixture = proxy_record("GET", "snapshot.example.test", "/commit", 200, true);
        let record_id = fixture.as_proxy().expect("proxy fixture").id.clone();
        let instance = proxy::TrafficStorage::new_record_instance().expect("fixture instance");
        let epoch = store.publication_epoch();
        store.add_publication(TrafficPublication::tracked(
            fixture.as_ref().clone(),
            Some(instance),
            &epoch,
        ));
        let generation = store.generation();
        assert_eq!(store.proxy_instance(&record_id), Some(instance));
        let snapshot_path = directory.path().join(STORE_FILE);
        let original_snapshot = std::fs::read_to_string(&snapshot_path).expect("initial snapshot");
        assert!(!original_snapshot.contains("uncommitted marker"));
        assert!(!original_snapshot.contains("committed marker"));

        // This models the Store callback before SQLite COMMIT. Its value is
        // visible in memory but must not leak into the durable session snapshot.
        store
            .update_annotations_for_identity_deferred_snapshot(
                generation,
                &record_id,
                Some(instance),
                Some(vec!["uncommitted marker".into()]),
                Some("uncommitted marker".into()),
            )
            .expect("deferred Store callback");
        let in_memory = store
            .get_by_id(&record_id)
            .expect("updated in-memory record");
        assert_eq!(
            in_memory
                .as_proxy()
                .and_then(|record| record.metadata.notes.as_deref()),
            Some("uncommitted marker")
        );
        let during_commit =
            std::fs::read_to_string(&snapshot_path).expect("snapshot before commit");
        assert_eq!(
            during_commit, original_snapshot,
            "no snapshot write is attempted before SQL COMMIT"
        );

        // On COMMIT failure the production rollback closure applies the prior
        // values through the same deferred path. The snapshot stays untouched.
        store
            .update_annotations_for_identity_deferred_snapshot(
                generation,
                &record_id,
                Some(instance),
                Some(Vec::new()),
                Some(String::new()),
            )
            .expect("deferred Store rollback");
        let after_rollback =
            std::fs::read_to_string(&snapshot_path).expect("snapshot after rollback");
        assert_eq!(
            after_rollback, original_snapshot,
            "rollback does not write a transient snapshot"
        );
        let reopened_after_failure = TrafficStore::new_in(directory.path(), true, false);
        let restored = reopened_after_failure
            .get_by_id(&record_id)
            .expect("reopened baseline record");
        assert_eq!(
            restored
                .as_proxy()
                .and_then(|record| record.metadata.notes.as_deref()),
            None
        );

        // Successful SQL COMMIT is followed by the command's existing best-effort
        // persist call, which writes the current Store state once.
        store
            .update_annotations_for_identity_deferred_snapshot(
                generation,
                &record_id,
                Some(instance),
                Some(vec!["committed marker".into()]),
                Some("committed marker".into()),
            )
            .expect("committed Store callback");
        let before_persist =
            std::fs::read_to_string(&snapshot_path).expect("snapshot before post-commit persist");
        assert_eq!(
            before_persist, original_snapshot,
            "Store callback itself does not persist"
        );
        store.persist();
        let committed_snapshot =
            std::fs::read_to_string(&snapshot_path).expect("committed snapshot");
        assert!(committed_snapshot.contains("committed marker"));
        assert!(!committed_snapshot.contains("uncommitted marker"));
        let reopened_after_success = TrafficStore::new_in(directory.path(), true, false);
        let restored = reopened_after_success
            .get_by_id(&record_id)
            .expect("reopened committed record");
        assert_eq!(
            restored
                .as_proxy()
                .and_then(|record| record.metadata.notes.as_deref()),
            Some("committed marker")
        );
        assert_eq!(
            restored
                .as_proxy()
                .map(|record| record.metadata.tags.clone()),
            Some(vec!["committed marker".to_string()])
        );
    }

    #[test]
    fn same_instance_publications_preserve_user_annotation_edits_and_clear() {
        let directory = tempfile::tempdir().expect("isolated test directory");
        let mut store = TrafficStore::new_in(directory.path(), false, false);
        let epoch = store.publication_epoch();
        let mut initial = (*proxy_record("GET", "same.example.test", "/live", 200, true)).clone();
        let id = initial.as_proxy().expect("proxy record").id.clone();
        let instance_a = proxy::TrafficStorage::new_record_instance().expect("A identity");
        if let TrafficRecord::Proxy(record) = &mut initial {
            record.metadata.notes = Some("source note".into());
            record.metadata.tags = vec!["source tag".into()];
        }
        store.add_publication(TrafficPublication::tracked(
            initial,
            Some(instance_a),
            &epoch,
        ));
        let generation = store.generation();
        let mut ordinary = (*proxy_record("GET", "same.example.test", "/live", 200, true)).clone();
        if let TrafficRecord::Proxy(record) = &mut ordinary {
            record.id.clone_from(&id);
            record.metadata.notes = Some("normal source note".into());
            record.metadata.tags = vec!["normal source tag".into()];
        }
        store.add_publication(TrafficPublication::tracked(
            ordinary,
            Some(instance_a),
            &epoch,
        ));
        let normal = store.get_by_id(&id).expect("normal update");
        let normal = normal.as_proxy().expect("proxy record");
        assert_eq!(normal.metadata.notes.as_deref(), Some("normal source note"));
        assert_eq!(normal.metadata.tags, vec!["normal source tag"]);

        store
            .update_notes_for_identity(generation, &id, Some(instance_a), String::new())
            .expect("clear note");
        store
            .update_tags_for_identity(generation, &id, Some(instance_a), Vec::new())
            .expect("clear tags");

        let mut terminal = (*proxy_record("GET", "same.example.test", "/live", 200, true)).clone();
        if let TrafficRecord::Proxy(record) = &mut terminal {
            record.id.clone_from(&id);
            record.metadata.notes = Some("stale source note".into());
            record.metadata.tags = vec!["stale source tag".into()];
            record.timing.network = Some(Box::new(proxy::timing::NetworkTiming {
                finished_stream: true,
                ..Default::default()
            }));
        }
        store.add_publication(TrafficPublication::tracked(
            terminal,
            Some(instance_a),
            &epoch,
        ));
        let current = store.get_by_id(&id).expect("same record");
        let current = current.as_proxy().expect("proxy record");
        assert_eq!(current.metadata.notes, None);
        assert!(current.metadata.tags.is_empty());

        store
            .update_notes_for_identity(generation, &id, Some(instance_a), "local note".into())
            .expect("edit note");
        store
            .update_tags_for_identity(generation, &id, Some(instance_a), vec!["local tag".into()])
            .expect("edit tags");
        let mut continuation =
            (*proxy_record("GET", "same.example.test", "/live", 200, true)).clone();
        if let TrafficRecord::Proxy(record) = &mut continuation {
            record.id.clone_from(&id);
            record.metadata.notes = Some("stale note".into());
            record.metadata.tags = vec!["stale tag".into()];
        }
        store.add_publication(TrafficPublication::tracked(
            continuation,
            Some(instance_a),
            &epoch,
        ));
        let current = store.get_by_id(&id).expect("edited record");
        let current = current.as_proxy().expect("proxy record");
        assert_eq!(current.metadata.notes.as_deref(), Some("local note"));
        assert_eq!(current.metadata.tags, vec!["local tag"]);

        let instance_b = proxy::TrafficStorage::new_record_instance().expect("B identity");
        let mut replacement =
            (*proxy_record("GET", "same.example.test", "/replacement", 201, true)).clone();
        if let TrafficRecord::Proxy(record) = &mut replacement {
            record.id.clone_from(&id);
            record.metadata.notes = Some("B source note".into());
            record.metadata.tags = vec!["B source tag".into()];
            record.timing.network = Some(Box::new(proxy::timing::NetworkTiming {
                finished_stream: true,
                ..Default::default()
            }));
        }
        store.add_publication(TrafficPublication::tracked(
            replacement,
            Some(instance_b),
            &epoch,
        ));
        let current = store.get_by_id(&id).expect("replacement B");
        let current = current.as_proxy().expect("proxy record");
        assert_eq!(current.request.path, "/replacement");
        assert_eq!(current.metadata.notes.as_deref(), Some("B source note"));
        assert_eq!(current.metadata.tags, vec!["B source tag"]);
    }
    #[test]
    fn ordinary_same_instance_update_keeps_explicitly_cleared_note() {
        let directory = tempfile::tempdir().expect("isolated test directory");
        let mut store = TrafficStore::new_in(directory.path(), false, false);
        let epoch = store.publication_epoch();
        let initial = proxy_record("GET", "same.example.test", "/before", 200, true);
        let id = initial.as_proxy().expect("proxy record").id.clone();
        let instance = proxy::TrafficStorage::new_record_instance().expect("identity");
        store.add_publication(TrafficPublication::tracked(
            initial.as_ref().clone(),
            Some(instance),
            &epoch,
        ));
        let generation = store.generation();
        store
            .update_notes_for_identity(generation, &id, Some(instance), "saved note".into())
            .expect("save old note");
        store
            .update_notes_for_identity(generation, &id, Some(instance), String::new())
            .expect("clear note");

        let mut ordinary =
            (*proxy_record("GET", "same.example.test", "/ordinary-update", 201, true)).clone();
        if let TrafficRecord::Proxy(record) = &mut ordinary {
            record.id.clone_from(&id);
            record.metadata.notes = Some("stale note".into());
        }
        assert!(!is_relay_update(
            ordinary.as_proxy().expect("ordinary proxy")
        ));
        store.add_publication(TrafficPublication::tracked(
            ordinary,
            Some(instance),
            &epoch,
        ));
        let current = store.get_by_id(&id).expect("updated record");
        let current = current.as_proxy().expect("proxy record");
        assert_eq!(current.request.path, "/ordinary-update");
        assert_eq!(
            current
                .response
                .as_ref()
                .map(|response| response.status_code),
            Some(201)
        );
        assert_eq!(current.metadata.notes, None);
    }

    #[test]
    fn terminal_same_instance_update_keeps_explicitly_cleared_note() {
        let directory = tempfile::tempdir().expect("isolated test directory");
        let mut store = TrafficStore::new_in(directory.path(), false, false);
        let epoch = store.publication_epoch();
        let initial = proxy_record("GET", "same.example.test", "/before", 200, true);
        let id = initial.as_proxy().expect("proxy record").id.clone();
        let instance = proxy::TrafficStorage::new_record_instance().expect("identity");
        store.add_publication(TrafficPublication::tracked(
            initial.as_ref().clone(),
            Some(instance),
            &epoch,
        ));
        let generation = store.generation();
        store
            .update_notes_for_identity(generation, &id, Some(instance), "saved note".into())
            .expect("save old note");
        store
            .update_notes_for_identity(generation, &id, Some(instance), String::new())
            .expect("clear note");

        let mut terminal =
            (*proxy_record("GET", "same.example.test", "/terminal-update", 202, true)).clone();
        if let TrafficRecord::Proxy(record) = &mut terminal {
            record.id.clone_from(&id);
            record.metadata.notes = Some("stale note".into());
            record.timing.network = Some(Box::new(proxy::timing::NetworkTiming {
                finished_stream: true,
                ..Default::default()
            }));
        }
        assert!(is_relay_update(
            terminal.as_proxy().expect("terminal proxy")
        ));
        store.add_publication(TrafficPublication::tracked(
            terminal,
            Some(instance),
            &epoch,
        ));
        let current = store.get_by_id(&id).expect("updated record");
        let current = current.as_proxy().expect("proxy record");
        assert_eq!(current.request.path, "/terminal-update");
        assert_eq!(
            current
                .response
                .as_ref()
                .map(|response| response.status_code),
            Some(202)
        );
        assert_eq!(current.metadata.notes, None);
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
