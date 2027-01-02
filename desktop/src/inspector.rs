mod annotation_drafts;
mod list;
mod network;
pub(crate) use network::NetworkTool;
mod overview;
mod replay;
mod ssl;
mod status;
mod tree;
pub(super) mod ws_selection;
use super::*;
mod filters;
use filters::Filters;
#[cfg(test)]
use gpui_kit::test::TestSupportExt;
use qianlier::model::status::ListenerState;
use std::collections::HashSet;

#[cfg(test)]
static HAR_BEFORE_FILE_WRITE_GATE: std::sync::Mutex<Option<tokio::sync::oneshot::Receiver<()>>> =
    std::sync::Mutex::new(None);
#[cfg(test)]
static HAR_FAIL_AFTER_PREFIX: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
mod body_view;
#[cfg(test)]
mod tree_projection_tests;

#[derive(Clone, Debug, Default)]
pub(super) struct HostTitleCandidates {
    pub(super) literal: Vec<String>,
}

#[cfg(test)]
struct ObservedSslNotification<'a> {
    message: &'static str,
    sent_payloads: &'a mut Vec<String>,
}

#[cfg(test)]
impl From<ObservedSslNotification<'_>> for gpui_kit::component::notification::Notification {
    fn from(observed: ObservedSslNotification<'_>) -> Self {
        observed.sent_payloads.push(observed.message.to_owned());
        Self::new().message(observed.message)
    }
}

// The compatibility DTO includes full packets and WS payloads. Project one
// record at a time, retaining only the server-issued ID and summary fields.
#[derive(Clone, Default)]
struct Row {
    measurement: qianlier::model::measurement::Measurement,
    http_version: String,
    start_time: u64,
    tags: Vec<String>,
    tunnel_error: bool,
    connection_stage: qianlier::model::status::ConnectionStage,
    target_context: TargetContext,
    depth: usize,
    count: usize,
    added: usize,
    id: String,
    record_type: String,
    method: Option<String>,
    title: String,
    display_title: Option<HostTitleCandidates>,
    url: Option<String>,
    path: Option<String>,
    status_code: Option<u16>,
    app_label: Option<String>,
    app_id: Option<String>,
    device_id: Option<String>,
    device_hint: Option<SharedString>,
    tunnel: bool,
    inspection: Option<proxy::InspectionMode>,
    host: Option<String>,
    device_name: Option<String>,
    protocol: String,
    duration_ms: Option<u64>,
    response_size: Option<u64>,
    captured_length: Option<u64>,
    replay_of: Option<String>,
    graphql: bool,
    capture: Option<Endpoints>,
    group: Option<tree::GroupKey>,
    bucket: Option<tree::TunnelBucketInfo>,
}
#[derive(Clone)]
struct Endpoints {
    timestamp: i64,
    source: String,
    destination: String,
}

/// Per-host target facts computed after filtering. Path shortening and scheme
/// or port disambiguation depend on the whole visible host group, never on
/// serialized fields alone.
#[derive(Clone, Copy, Default)]
struct TargetContext {
    mixed_port: bool,
    mixed_scheme: bool,
    ambiguous_leaf: bool,
}
// The hot snapshot shares Arcs. Do not materialize a TrafficListRecord,
// which includes the full raw packet, protocol tree and WS payloads.
fn hot_summary(record: &TrafficRecord, capture: bool) -> Option<Row> {
    let id = qianlier::model::traffic::record_id(record)?;
    match record {
        TrafficRecord::Capture(raw) if capture => Some(Row {
            id: id.into(),
            record_type: "Capture".into(),
            method: None,
            title: if raw.destination.is_empty() {
                raw.protocol.clone()
            } else {
                raw.destination.clone()
            },
            url: None,
            path: None,
            status_code: None,
            app_label: None,
            app_id: None,
            device_id: None,
            device_hint: None,
            tunnel: false,
            inspection: None,
            host: None,
            device_name: None,
            protocol: raw.protocol.clone(),
            duration_ms: None,
            response_size: Some(raw.size),
            captured_length: Some(raw.captured_length),
            replay_of: None,
            graphql: false,
            capture: Some(Endpoints {
                timestamp: raw.timestamp,
                source: raw.source.clone(),
                destination: raw.destination.clone(),
            }),
            ..Default::default()
        }),
        TrafficRecord::Proxy(r) if !capture => Some(Row {
            measurement: qianlier::model::measurement::Measurement::from_record(r),
            http_version: r.metadata.http_version.clone(),
            id: id.into(),
            record_type: "Proxy".into(),
            method: Some(r.request.method.clone()),
            title: r.request.host.as_ref().unwrap_or(&r.request.path).clone(),
            url: Some(r.request.uri.clone()),
            path: Some(r.request.path.clone()),
            status_code: r.response.as_ref().map(|v| v.status_code),
            app_id: r.metadata.source_app.as_ref().map(|app| {
                app.bundle_id
                    .clone()
                    .unwrap_or_else(|| format!("pid:{}", app.pid.unwrap_or(0)))
            }),
            device_id: r.metadata.device_id.clone(),
            device_hint: None,
            tunnel: r.metadata.source == proxy::TrafficSource::Tunnel
                || r.metadata.device_id.is_some(),
            inspection: r.metadata.inspection_mode,
            app_label: r.metadata.source_app.as_ref().and_then(|v| v.name.clone()),
            host: r.request.host.clone(),
            device_name: r.metadata.device_name.clone(),
            protocol: if r.metadata.tls_enabled {
                "HTTPS"
            } else {
                "HTTP"
            }
            .into(),
            duration_ms: r.timing.total_duration_ms,
            captured_length: None,
            response_size: r
                .response
                .as_ref()
                .and_then(|v| v.transferred_body_size(&r.request.method)),
            replay_of: r.metadata.replay_of.clone(),
            graphql: r.request.path.contains("graphql")
                || r.request
                    .content_type
                    .as_deref()
                    .is_some_and(|v| v.contains("graphql")),
            start_time: r.timing.start_time,
            tags: r.metadata.tags.clone(),
            tunnel_error: r.request.method == "CONNECT"
                && r.response
                    .as_ref()
                    .is_some_and(|r| r.headers.contains_key("X-Qianlier-Tunnel-Error")),
            connection_stage: qianlier::model::status::ConnectionStage::from_proxy(r),
            ..Default::default()
        }),
        _ => None,
    }
}

// Cold history only contains proxy records. Copy display fields, never frames.
fn cold_summary(r: &TrafficListRecord) -> Row {
    Row {
        measurement: r.measurement,
        http_version: r.http_version.clone(),
        id: r.id.clone(),
        record_type: r.record_type.clone(),
        method: r.method.clone(),
        title: r.title.clone(),
        url: r.url.clone(),
        path: r.path.clone(),
        status_code: r.status_code,
        app_label: r.app_label.clone(),
        app_id: r.app_id.clone(),
        device_id: r.device_id.clone(),
        device_hint: None,
        tunnel: r.source_type == "tunnel" || r.device_id.is_some(),
        inspection: match r.inspection_mode.as_deref() {
            Some("http") => Some(proxy::InspectionMode::Http),
            Some("https_mitm") => Some(proxy::InspectionMode::HttpsMitm),
            Some("tls_passthrough") => Some(proxy::InspectionMode::TlsPassthrough),
            Some("raw_tcp") => Some(proxy::InspectionMode::RawTcp),
            Some("udp_unsupported") => Some(proxy::InspectionMode::UdpUnsupported),
            _ => None,
        },
        host: r.host.clone(),
        device_name: r.device_name.clone(),
        protocol: r.protocol.clone(),
        duration_ms: r.duration_ms,
        response_size: r.response_size,
        captured_length: None,
        replay_of: r.replay_of.clone(),
        graphql: r.graphql_operation.is_some(),
        start_time: r.start_time,
        tags: r.tags.clone(),
        tunnel_error: r.tunnel_error,
        connection_stage: r.connection_stage,
        ..Default::default()
    }
}

#[cfg(test)]
#[derive(Clone)]
struct RefreshStageEvidence {
    request_revision: u64,
    callback_order: usize,
    callback_accepted: bool,
    dataset_generation: u64,
    source_revision: u64,
    store_revision: u64,
    capture: bool,
    query: String,
    tree: bool,
    filters_active: bool,
    favorites_only: bool,
    oldest_first: bool,
    favorites: Vec<String>,
    hot_records: Vec<(String, usize, Option<String>)>,
    raw_rows: Vec<(String, String)>,
    matched: usize,
    projected_rows: Vec<(String, String)>,
}

#[cfg(test)]
impl std::fmt::Debug for RefreshStageEvidence {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RefreshStageEvidence")
            .field("request_revision", &self.request_revision)
            .field("callback_order", &self.callback_order)
            .field("callback_accepted", &self.callback_accepted)
            .field("dataset_generation", &self.dataset_generation)
            .field("source_revision", &self.source_revision)
            .field("store_revision", &self.store_revision)
            .field("capture", &self.capture)
            .field("query", &self.query)
            .field("tree", &self.tree)
            .field("filters_active", &self.filters_active)
            .field("favorites_only", &self.favorites_only)
            .field("oldest_first", &self.oldest_first)
            .field("favorites", &self.favorites)
            .field("hot_records", &self.hot_records)
            .field("raw_rows", &self.raw_rows)
            .field("matched", &self.matched)
            .field("projected_rows", &self.projected_rows)
            .finish()
    }
}

/// A retained revision cell distinguishes same-ID replacements, including
/// imported records without engine instances. It contains no payload.
#[derive(Clone, Debug)]
struct HistoryRecord {
    id: String,
    dataset: u64,
    instance: Option<proxy::RecordInstance>,
    cell: Arc<std::sync::Mutex<u64>>,
    revision: u64,
}

impl HistoryRecord {
    fn track(store: &qianlier::model::traffic::TrafficStore, id: &str) -> Option<Self> {
        let (cell, revision) = store.track_candidate_revision(id)?;
        Some(Self {
            id: id.to_owned(),
            dataset: store.generation(),
            instance: store.proxy_instance(id),
            cell,
            revision,
        })
    }

    fn current_in(&self, store: &qianlier::model::traffic::TrafficStore) -> bool {
        Self::track(store, &self.id).is_some_and(|current| self.same_version(&current))
    }

    fn same_version(&self, other: &Self) -> bool {
        self.id == other.id
            && self.dataset == other.dataset
            && self.instance == other.instance
            && Arc::ptr_eq(&self.cell, &other.cell)
            && self.revision == other.revision
    }

    fn guard(&self) -> Option<std::sync::MutexGuard<'_, u64>> {
        let guard = self
            .cell
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        (*guard == self.revision).then_some(guard)
    }
}

#[derive(Clone)]
struct HistoryOperation {
    tab: usize,
    sequence: u64,
    request: u64,
    selection: u64,
    dataset: u64,
    instance: Option<proxy::RecordInstance>,
    record: Arc<TrafficRecord>,
}

struct ClearConfirmation {
    focus: FocusHandle,
    scope: qianlier::model::traffic::ClearScope,
}

#[derive(Default)]
pub(super) struct Inspector {
    annotation_drafts: annotation_drafts::AnnotationDrafts,
    tools: network::Tools,
    filters: Filters,
    devices: filters::Devices,
    scopes: filters::Scopes,
    library: filters::Library,
    editor: Option<filters::Editor>,
    matched: usize,
    export_ids: Vec<String>,
    all_export_ids: Vec<String>,
    hidden_count: usize,
    hidden_favorites: usize,
    scope_ready: bool,
    source_revision: u64,
    store_revision: u64,
    secure_packets: usize,
    download: u64,
    tunnel: bool,
    threads: replay::Threads,
    difference: Option<replay::Difference>,
    comparing: bool,
    show_difference: bool,
    return_to: Option<String>,
    target_expanded: bool,
    selection_epoch: u64,
    pending_action: Option<list::RowAction>,
    reconcile_favorite: bool,
    total: usize,
    pub(super) clearing: bool,
    confirm_clear: Option<ClearConfirmation>,
    selected_ix: Option<usize>,
    selected_row: Option<Row>,
    sending: bool,
    replay_cancel: Option<Subscription>,
    replay: Option<Entity<replay::Editor>>,
    drafts: std::collections::HashMap<String, Entity<replay::Editor>>,
    replay_sequence: u64,
    dataset: u64,
    replay_return: Option<FocusHandle>,
    rows: Vec<Row>,
    groups: tree::Tree,
    reveal_selection: bool,
    tree: bool,
    show_details: bool,
    headers_open: bool,
    show_find: bool,
    packet_expanded: bool,
    scroll: UniformListScrollHandle,
    response_scroll: ScrollHandle,
    sidebar_width: Option<Pixels>,
    revision: u64,
    selected: String,
    pub(super) ssl_feedback: Option<(bool, commands::ssl_proxying::HostUpdate)>,
    ssl_error_feedback: Option<String>,
    #[cfg(test)]
    ssl_result: Option<commands::ssl_proxying::HostUpdate>,
    #[cfg(test)]
    ssl_error: Option<(String, bool)>,
    #[cfg(test)]
    ssl_delayed_result:
        Option<tokio::sync::oneshot::Receiver<Result<commands::ssl_proxying::HostUpdate, String>>>,
    #[cfg(test)]
    ssl_notification_payloads: Vec<String>,
    #[cfg(test)]
    detail_load_gate: Option<DetailLoadGate>,
    #[cfg(test)]
    detail_callback_observations: Vec<(u64, String, bool, bool)>,
    #[cfg(test)]
    refresh_stage_evidence: Vec<RefreshStageEvidence>,
    record: Option<Arc<TrafficRecord>>,
    overview: Option<overview::Overview>,
    overview_raw_open: bool,
    tab: usize,
    tab_manually_selected: bool,
    mode: usize,
    path: String,
    page: usize,
    formatted: body::Page,
    navigation: body_view::Navigation,
    no_wrap: [bool; 2],
    body_modes: [usize; 2],
    history_sequence: u64,
    deferred_304_format: bool,
    history_changed: bool,
    history_report: Option<body_view::history::Report>,
    history_evidence: Option<body_view::history::Evidence>,
    history_focus: Option<FocusHandle>,
    history_retry: Option<u64>,
    #[cfg(test)]
    initial_history_gate: Option<Arc<PreviousResponseTestGate>>,
    #[cfg(test)]
    original_gate: Option<Arc<PreviousResponseTestGate>>,
    current_304: Option<HistoryRecord>,
    back_to_304: Option<HistoryRecord>,
    request: u64,
    packet_cursor_epoch: u64,
    lines: Vec<SharedString>,
    route_contexts: [Option<RouteReturn>; 2],
    route_restore_pending: Option<Route>,
    route_drafts: Option<RouteDrafts>,
    annotation_feedback: [Option<String>; 2],
    annotation_suppressed: bool,
    annotation_instance: Option<proxy::RecordInstance>,
    #[cfg(test)]
    annotation_receipt_pauses: std::collections::HashMap<
        (
            u64,
            String,
            Option<proxy::RecordInstance>,
            annotation_drafts::Field,
        ),
        annotation_drafts::ReceiptPause,
    >,
    #[cfg(test)]
    completed_annotation_receipts: std::collections::HashSet<(
        u64,
        String,
        Option<proxy::RecordInstance>,
        annotation_drafts::Field,
    )>,
    #[cfg(test)]
    fail_clear_before_command_once: bool,
}

/// One bounded route context per traffic view. It holds identity, filter state
/// and scroll handles, never a TrafficRecord or body bytes.
struct RouteReturn {
    route: Route,
    dataset: u64,
    selected: String,
    annotation_instance: Option<proxy::RecordInstance>,
    tab: usize,
    tree: bool,
    groups: tree::Tree,
    filters: Filters,
    query: String,
    scroll: UniformListScrollHandle,
    detail_scroll: UniformListScrollHandle,
    show_details: bool,
    packet_expanded: bool,
    packet_cursor_epoch: u64,
    focus: RouteFocus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RouteFocus {
    Query,
    List,
    Notes,
    Tags,
    Route,
}

struct RestoredRoute {
    selected: String,
    annotation_instance: Option<proxy::RecordInstance>,
    detail_scroll: UniformListScrollHandle,
    packet_cursor_epoch: u64,
    focus: RouteFocus,
}

struct RouteDrafts {
    dataset: u64,
    request: u64,
    selected: String,
    annotation_instance: Option<proxy::RecordInstance>,
    selection_epoch: u64,
    focus: RouteFocus,
}

#[cfg(test)]
struct DetailLoadGate {
    started: tokio::sync::oneshot::Sender<String>,
    release: tokio::sync::oneshot::Receiver<()>,
}

const TABS: [(&str, &str); 9] = [
    ("Overview", "概览"),
    ("Request", "请求"),
    ("Response", "响应"),
    ("Timing", "耗时"),
    ("GraphQL", "GraphQL"),
    ("WS", "WS"),
    ("Tags", "标签"),
    ("Notes", "备注"),
    ("SSL", "SSL"),
];
fn without_http_scheme(url: &str) -> &str {
    url.strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .unwrap_or(url)
}

fn host_from_uri(uri: &str) -> Option<&str> {
    let rest = uri.trim();
    let rest = rest.split_once("://").map_or(rest, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let authority = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    (!authority.is_empty()).then_some(authority)
}

// One-click allowlist targets come from a recorded session rather than the
// settings field. Reuse the backend normalizer so both entry points agree on
// case, ports, trailing dots and IPv6 literals.
#[derive(Clone, Debug, PartialEq, Eq)]
enum AllowlistTarget {
    Host(String),
    Ipv6Literal(String),
    Invalid,
}

impl AllowlistTarget {
    fn from_host(raw: &str) -> Self {
        let Some(host) = commands::ssl_proxying::normalize_host(raw) else {
            return Self::Invalid;
        };
        if host.parse::<std::net::Ipv6Addr>().is_ok() {
            Self::Ipv6Literal(host)
        } else {
            Self::Host(host)
        }
    }

    fn from_request(host: Option<&str>, uri: &str) -> Self {
        let host = host.map(str::trim).filter(|value| !value.is_empty());
        let target = host.map_or(Self::Invalid, Self::from_host);
        if matches!(target, Self::Invalid) {
            return host_from_uri(uri).map_or(Self::Invalid, Self::from_host);
        }
        target
    }

    fn host(&self) -> Option<&str> {
        match self {
            Self::Host(host) => Some(host),
            _ => None,
        }
    }

    fn listed(&self, settings: &DaoSettings) -> bool {
        self.host().is_some_and(|host| {
            settings
                .ssl_proxying_hosts
                .iter()
                .any(|entry| entry == host)
        })
    }

    fn reason(&self, locale: Locale) -> Option<&'static str> {
        match self {
            Self::Host(_) => None,
            Self::Ipv6Literal(_) => Some(locale.text(
                "This session action cannot add an IPv6 target. Check the saved host settings separately.",
                "此会话入口不能添加 IPv6 目标。已保存的主机设置请在设置页单独核对。",
            )),
            Self::Invalid => Some(locale.text(
                "This session has no valid host name to add to the allowlist.",
                "此会话没有可加入解密白名单的有效主机名。",
            )),
        }
    }
}

fn request_url(record: &proxy::TrafficRecord) -> String {
    let req = &record.request;
    if req.uri.starts_with('/') && req.host.is_some() {
        commands::proxy::replay_url(record)
    } else {
        req.uri.clone()
    }
}

fn pretty(value: impl serde::Serialize) -> String {
    serde_json::to_string_pretty(&value).unwrap_or_else(|e| e.to_string())
}

const DISPLAY_LIMIT: usize = 5000;
#[derive(Default)]
struct Projection {
    report: Option<network::Report>,
    groups: tree::Tree,
    rows: Vec<Row>,
    matched: usize,
    export_ids: Vec<String>,
    all_export_ids: Vec<String>,
    hidden_count: usize,
    hidden_favorites: usize,
    source_revision: u64,
    store_revision: u64,
    secure_packets: usize,
    download: u64,
    tunnel: bool,
    #[cfg(test)]
    stage_evidence: Option<RefreshStageEvidence>,
}

fn packet_number(id: &str) -> Option<&str> {
    id.strip_prefix("raw_")?.split_once('_').map(|(_, seq)| seq)
}

impl Row {
    fn is_group(&self) -> bool {
        self.group.is_some() || self.record_type == "Group"
    }
    fn is_entity(&self) -> bool {
        !self.is_group()
    }
    fn group_key(&self) -> Option<&tree::GroupKey> {
        self.group.as_ref()
    }
    fn protocol_label(&self) -> &str {
        use proxy::InspectionMode::*;
        match self.inspection {
            Some(HttpsMitm | TlsPassthrough) => "HTTPS",
            Some(RawTcp) => "TCP",
            Some(UdpUnsupported) => "UDP",
            _ => &self.protocol,
        }
    }
    fn origin(&self, locale: Locale) -> String {
        let source = if self.tunnel {
            locale.text("Tunnel", "隧道")
        } else if matches!(
            self.connection_stage,
            qianlier::model::status::ConnectionStage::ConnectClientTlsFailed
                | qianlier::model::status::ConnectionStage::ConnectDialFailed
        ) {
            locale.text("Local proxy", "本机代理")
        } else {
            locale.text("Proxy", "代理")
        };
        let mut text = match self.inspection {
            Some(proxy::InspectionMode::HttpsMitm) => format!("🔓 HTTPS · MITM · {source}"),
            Some(proxy::InspectionMode::TlsPassthrough) => format!(
                "🔒 TLS · {} · {source}",
                locale.text("Pass-through", "透传")
            ),
            _ if self.protocol_label() == "HTTPS" => format!("🔒 HTTPS · {source}"),
            _ => format!("{} · {source}", self.protocol_label()),
        };
        for label in [
            self.device_name.as_ref(),
            self.device_id
                .as_ref()
                .filter(|id| Some(*id) != self.device_name.as_ref()),
            self.app_label.as_ref().or(self.app_id.as_ref()),
        ]
        .into_iter()
        .flatten()
        {
            text.push_str(" · ");
            text.push_str(label);
        }
        text
    }
    fn matches_search(&self, query: &str, pattern: Option<&regex::Regex>) -> bool {
        let matches = |value: &str| {
            let value = value.to_lowercase();
            if self.capture.is_some() {
                return value.contains(query);
            }
            if let Some(pattern) = pattern {
                return pattern.is_match(&value);
            }
            if let Some(literal) = query.strip_prefix('^').and_then(|s| s.strip_suffix('$')) {
                return value == literal;
            }
            if let Some(rest) = query.strip_prefix('*') {
                return rest
                    .strip_suffix('*')
                    .map_or_else(|| value.ends_with(rest), |needle| value.contains(needle));
            }
            query
                .strip_suffix('*')
                .map_or_else(|| value.contains(query), |prefix| value.starts_with(prefix))
        };
        query.is_empty()
            || [
                Some(self.protocol_label()),
                self.method.as_deref(),
                Some(&self.title),
                self.url.as_deref(),
                self.path.as_deref(),
                self.app_label.as_deref(),
                self.app_id.as_deref(),
                self.device_id.as_deref(),
                self.host.as_deref(),
                self.device_name.as_deref(),
                self.capture.as_ref().map(|v| v.source.as_str()),
                self.capture.as_ref().map(|v| v.destination.as_str()),
            ]
            .into_iter()
            .flatten()
            .any(matches)
            || self.status_code.is_some_and(|n| matches(&n.to_string()))
    }
}

// Keep short IDs intact. For longer IDs prefer the last four characters,
// moving left on collisions. Only display characters from the stored ID.
fn label_devices(records: &mut [Row]) {
    let mut labels = std::collections::BTreeMap::new();
    for id in records
        .iter()
        .filter_map(|r| r.device_id.as_deref())
        .filter(|id| !id.is_empty())
    {
        if !labels.contains_key(id) {
            labels.insert(id.to_owned(), SharedString::default());
        }
    }
    let mut used = HashSet::new();
    for (id, label) in &mut labels {
        let chars: Vec<_> = id.chars().collect();
        let hint = if chars.len() > 6 {
            chars
                .windows(4)
                .rev()
                .map(|part| part.iter().collect::<String>())
                .find(|part| used.insert(part.clone()))
                .map(|part| format!("…{part}"))
        } else {
            None
        };
        *label = hint.unwrap_or_else(|| id.clone()).into();
    }
    for row in records {
        row.device_hint = row
            .device_id
            .as_ref()
            .and_then(|id| labels.get(id))
            .cloned();
    }
}

fn project(
    mut records: Vec<Row>,
    capture: bool,
    query: String,
    tree: bool,
    mut groups: tree::Tree,
    filters: &Filters,
    analysis: Option<network::Options>,
) -> Projection {
    if !capture && (tree || groups.has_state()) {
        groups.observe(&records, &filters.favorites);
    }
    let matches = filters.matcher(query, capture);
    let mut all_seen = HashSet::new();
    let all_export_ids = records
        .iter()
        .filter(|row| {
            row.is_entity() && row.record_type == "Proxy" && all_seen.insert(row.id.clone())
        })
        .map(|row| row.id.clone())
        .collect::<Vec<_>>();
    let mut secure_packets = 0;
    let mut download = 0u64;
    let mut tunnel = false;
    records.retain(|r| {
        if r.capture.is_some() != capture || !matches(r) {
            return false;
        }
        download = download.saturating_add(r.response_size.unwrap_or_default());
        tunnel |= r.tunnel;
        if capture
            && ["TLS", "TLSv13", "HTTPS", "QUIC"]
                .iter()
                .any(|protocol| r.protocol.eq_ignore_ascii_case(protocol))
        {
            secure_packets += 1;
        }
        true
    });
    let matched = records.len();
    let mut matched_seen = HashSet::new();
    let export_ids = if capture {
        Vec::new()
    } else {
        records
            .iter()
            .filter(|row| {
                row.is_entity() && row.record_type == "Proxy" && matched_seen.insert(row.id.clone())
            })
            .map(|row| row.id.clone())
            .collect::<Vec<_>>()
    };
    let matched_set = export_ids
        .iter()
        .map(String::as_str)
        .collect::<HashSet<_>>();
    let hidden_favorites = if capture {
        0
    } else {
        all_export_ids
            .iter()
            .filter(|id| filters.favorites.contains(*id) && !matched_set.contains(id.as_str()))
            .count()
    };
    let hidden_count = if capture {
        0
    } else {
        all_export_ids.len().saturating_sub(export_ids.len())
    };
    let report = analysis.map(|options| options.compute(&records));
    let pinned = !capture && !filters.favorites.is_empty();
    if !capture {
        records.sort_by_key(|r| {
            (
                pinned && !filters.favorites.contains(&r.id),
                if filters.oldest_first {
                    r.start_time
                } else {
                    u64::MAX - r.start_time
                },
            )
        });
    }
    records.truncate(DISPLAY_LIMIT);
    if records.capacity() > DISPLAY_LIMIT {
        records.shrink_to_fit();
    }
    if tunnel && !capture {
        label_devices(&mut records);
    }
    if !capture {
        list::assign_target_context(&mut records);
    }
    let reveal = groups.take_reveal();
    if tree
        && !capture
        && let Some(id) = reveal
        && let Some(row) = records.iter().find(|row| row.is_entity() && row.id == id)
    {
        let keys = if filters.favorites.is_empty() {
            groups.parents(row)
        } else {
            groups.ancestors(row, &filters.favorites)
        };
        for key in keys {
            groups.reveal(&key);
        }
    }
    if tree && !capture {
        records = groups.group(records, pinned, &filters.favorites);
    }
    Projection {
        report,
        groups,
        download,
        tunnel,
        secure_packets,
        rows: records,
        matched,
        export_ids,
        all_export_ids,
        hidden_count,
        hidden_favorites,
        source_revision: 0,
        store_revision: 0,
        #[cfg(test)]
        stage_evidence: None,
    }
}

fn pending_relay(record: &proxy::TrafficRecord) -> bool {
    !qianlier::model::traffic::is_relay_update(record)
        && (record.timing.network.as_ref().is_some_and(|n| n.streaming)
            || (record.request.method == "CONNECT"
                && record.metadata.inspection_mode.is_none()
                && record.metadata.connection_id.as_deref() == Some(record.id.as_str()))
            || (record.request.method == "GET"
                && record
                    .response
                    .as_ref()
                    .is_some_and(|v| v.status_code == 101)))
}

// Reuse the live snapshot. Only a cold selection needs a payload read.
async fn load_record(backend: &Backend, id: &str) -> Option<Arc<TrafficRecord>> {
    let store = backend.state.traffic_store.lock().await;
    store
        .hot_records()
        .iter()
        .find(|record| qianlier::model::traffic::record_id(record) == Some(id))
        .cloned()
        .or_else(|| store.get_by_id(id).map(Arc::new))
}

type LoadedRecord = (
    Option<Arc<TrafficRecord>>,
    u64,
    Option<proxy::RecordInstance>,
    Option<HistoryRecord>,
);

async fn load_record_with_instance(backend: &Backend, id: &str) -> LoadedRecord {
    let store = backend.state.traffic_store.lock().await;
    load_stored_record(&store, id)
}

fn load_stored_record(store: &qianlier::model::traffic::TrafficStore, id: &str) -> LoadedRecord {
    let record = store
        .hot_records()
        .iter()
        .find(|record| qianlier::model::traffic::record_id(record) == Some(id))
        .cloned()
        .or_else(|| store.get_by_id(id).map(Arc::new));
    let instance = record
        .as_deref()
        .and_then(TrafficRecord::as_proxy)
        .and_then(|record| store.proxy_instance(&record.id));
    let source = record
        .as_deref()
        .and_then(TrafficRecord::as_proxy)
        .filter(|r| {
            r.response
                .as_ref()
                .is_some_and(|response| response.status_code == 304)
        })
        .and_then(|r| HistoryRecord::track(store, &r.id));
    (record, store.generation(), instance, source)
}

// A field receipt and the snapshot taken after its write have different
// lifetimes. Another field can commit before this snapshot reaches the UI.
struct AnnotationSnapshot {
    record: Arc<TrafficRecord>,
    version: HistoryRecord,
}

impl AnnotationSnapshot {
    async fn read(
        backend: &Backend,
        dataset: u64,
        id: &str,
        instance: Option<proxy::RecordInstance>,
        source: Option<&HistoryRecord>,
        saved: bool,
    ) -> Option<Self> {
        // A deferred SQLite COMMIT can fail after changing and rolling back
        // the Store. Only a stale, instance-bound 304 needs a read on failure.
        if !saved && (instance.is_none() || source.is_none_or(|prior| prior.guard().is_some())) {
            return None;
        }
        let store = backend.state.traffic_store.lock().await;
        let version = HistoryRecord::track(&store, id)?;
        if version.dataset != dataset
            || version.instance != instance
            || source.is_some_and(|prior| !Arc::ptr_eq(&prior.cell, &version.cell))
        {
            return None;
        }
        let record = load_stored_record(&store, id).0?;
        let proxy = record.as_proxy()?;
        if proxy.id != id
            || (source.is_some() && proxy.response.as_ref().is_none_or(|r| r.status_code != 304))
        {
            return None;
        }
        Some(Self { record, version })
    }
}

impl Inspector {
    pub(super) fn dataset(&self) -> u64 {
        self.dataset
    }

    pub(super) fn selected_id(&self) -> &str {
        &self.selected
    }

    pub(super) fn proxy() -> Self {
        Self {
            tab: 2,
            ..Default::default()
        }
    }

    fn begin_detail(&mut self, id: String) -> u64 {
        self.route_drafts = None;
        self.annotation_feedback = [None, None];
        self.annotation_instance = None;
        self.target_expanded = false;
        self.replay_cancel = None;
        self.replay = None;
        self.replay_return = None;
        self.sending = false;
        self.replay_sequence = self.replay_sequence.wrapping_add(1);
        if id.is_empty() {
            self.packet_expanded = false;
            self.show_details = false;
        }
        self.selected_ix = self
            .rows
            .iter()
            .position(|row| row.is_entity() && row.id == id);
        self.selected_row = self.selected_ix.and_then(|ix| self.rows.get(ix).cloned());
        self.selected = id;
        self.mode = 0;
        self.body_modes = [0; 2];
        self.current_304 = None;
        self.deferred_304_format = false;
        self.history_changed = false;
        self.history_report = None;
        self.history_evidence = None;
        self.history_retry = None;
        self.history_focus = None;
        self.back_to_304 = None;
        self.headers_open = false;
        self.show_find = false;
        self.ssl_feedback = None;
        self.ssl_error_feedback = None;
        self.record = None;
        self.overview = None;
        self.overview_raw_open = false;
        self.tab_manually_selected = false;
        self.difference = None;
        self.comparing = false;
        self.show_difference = false;
        self.return_to = None;
        self.selection_epoch += 1;
        self.pending_action = None;
        self.reconcile_favorite = false;
        self.request += 1;
        self.packet_cursor_epoch = self.request;
        self.lines.clear();
        self.formatted = body::Page::default();
        self.navigation = Default::default();
        self.page = 0;
        self.path.clear();
        self.request
    }
    fn accepts_detail(&self, id: &str, request: u64) -> bool {
        ws_selection::accepts_detail_result(&self.selected, self.request, id, request)
    }
    pub(super) fn reset(&mut self) {
        self.revision += 1;
        self.route_restore_pending = None;
        self.tools.reset();
        self.rows.clear();
        self.export_ids.clear();
        self.all_export_ids.clear();
        self.hidden_count = 0;
        self.hidden_favorites = 0;
        self.scope_ready = false;

        self.scroll = Default::default();
        self.matched = 0;
        self.total = 0;
        self.secure_packets = 0;
        self.download = 0;
        self.tunnel = false;
        self.library.dismiss();
        self.filters.open = false;
        self.devices.open = false;
        self.show_details = false;
        self.threads = Default::default();
        self.groups.reset_data();
        self.reveal_selection = false;
        self.begin_detail(String::new());
    }

    fn route_context_index(route: Route) -> Option<usize> {
        match route {
            Route::Proxy => Some(0),
            Route::Capture => Some(1),
            _ => None,
        }
    }

    pub(super) fn save_route_context(&mut self, route: Route, query: String, focus: RouteFocus) {
        let Some(index) = Self::route_context_index(route) else {
            return;
        };
        let mut filters = self.filters.clone();
        filters.open = false;
        let groups = self.groups.clone();
        let scroll = self.scroll.clone();
        let detail_scroll = self.navigation.scroll.clone();
        if self.route_restore_pending == Some(route)
            && let Some(context) = self.route_contexts[index]
                .as_mut()
                .filter(|context| context.dataset == self.dataset)
        {
            // A quick switch can leave before the pending detail lookup
            // returns. Keep its saved identity while recording newer view
            // state and shared scroll handles.
            context.query = query;
            context.filters = filters;
            context.groups = groups;
            context.tree = self.tree;
            context.tab = self.tab;
            context.scroll = scroll;
            context.detail_scroll = detail_scroll;
            context.show_details = self.show_details;
            context.packet_expanded = self.packet_expanded;
            context.focus = focus;
            return;
        }
        self.route_contexts[index] = Some(RouteReturn {
            route,
            dataset: self.dataset,
            selected: self.selected.clone(),
            annotation_instance: self.annotation_instance,
            tab: self.tab,
            tree: self.tree,
            groups,
            filters,
            query,
            scroll,
            detail_scroll,
            show_details: self.show_details,
            packet_expanded: self.packet_expanded,
            packet_cursor_epoch: self.packet_cursor_epoch,
            focus,
        });
    }

    pub(super) fn activate_route_context(&mut self, route: Route, dataset: u64) -> Option<String> {
        let Some(index) = Self::route_context_index(route) else {
            return None;
        };
        let Some(context) = self.route_contexts[index]
            .as_ref()
            .filter(|context| context.route == route && context.dataset == dataset)
        else {
            self.route_contexts[index] = None;
            self.reset_route_view(route);
            return None;
        };
        self.filters = context.filters.clone();
        self.groups = context.groups.clone();
        self.tree = context.tree;
        self.tab = context.tab;
        self.scroll = context.scroll.clone();
        self.navigation.scroll = context.detail_scroll.clone();
        self.show_details = context.show_details;
        self.packet_expanded = context.packet_expanded;
        self.packet_cursor_epoch = context.packet_cursor_epoch;
        self.route_restore_pending = Some(route);
        Some(context.query.clone())
    }

    fn reset_route_view(&mut self, route: Route) {
        self.filters.reset_route();
        self.groups.reset_data();
        self.scroll = Default::default();
        self.navigation.scroll = Default::default();
        self.tab = if route == Route::Proxy { 2 } else { 0 };
        self.show_details = false;
        self.packet_expanded = false;
        self.route_restore_pending = None;
    }

    fn take_route_return(&mut self, route: Route, dataset: u64) -> Option<Option<RestoredRoute>> {
        if self.route_restore_pending != Some(route) {
            return None;
        }
        let Some(index) = Self::route_context_index(route) else {
            self.route_restore_pending = None;
            return Some(None);
        };
        let Some(context) = self.route_contexts[index].take() else {
            self.route_restore_pending = None;
            return Some(None);
        };
        self.route_restore_pending = None;
        if context.route != route || context.dataset != dataset {
            return Some(None);
        }
        self.tab = context.tab;
        self.tree = context.tree;
        self.groups = context.groups;
        self.filters = context.filters;
        self.scroll = context.scroll;
        self.navigation.scroll = context.detail_scroll.clone();
        self.packet_cursor_epoch = context.packet_cursor_epoch;
        Some(Some(RestoredRoute {
            selected: context.selected,
            annotation_instance: context.annotation_instance,
            detail_scroll: context.detail_scroll,
            packet_cursor_epoch: context.packet_cursor_epoch,
            focus: context.focus,
        }))
    }

    fn discard_route_contexts_except(&mut self, dataset: u64) {
        for context in &mut self.route_contexts {
            if context
                .as_ref()
                .is_some_and(|context| context.dataset != dataset)
            {
                *context = None;
            }
        }
        if self.route_restore_pending.is_some_and(|route| {
            Self::route_context_index(route)
                .and_then(|index| self.route_contexts[index].as_ref())
                .is_none()
        }) {
            self.route_restore_pending = None;
        }
    }

    fn cancel_route_restore(&mut self, route: Route) {
        if self.route_restore_pending == Some(route) {
            if let Some(index) = Self::route_context_index(route) {
                self.route_contexts[index] = None;
            }
            self.route_restore_pending = None;
        }
    }
    fn apply_rows(&mut self, revision: u64, projection: Projection, expired: Option<String>) {
        if revision != self.revision {
            return;
        }
        if self.tools.showing_stats() {
            self.tools.report = projection.report;
        }
        self.groups = projection.groups;
        self.rows = projection.rows;
        self.export_ids = projection.export_ids;
        self.all_export_ids = projection.all_export_ids;
        self.hidden_count = projection.hidden_count;
        self.hidden_favorites = projection.hidden_favorites;
        self.source_revision = projection.source_revision;
        self.scope_ready = true;
        self.selected_ix = self
            .rows
            .iter()
            .position(|row| row.is_entity() && row.id == self.selected);
        if let Some(ix) = self.selected_ix {
            self.selected_row = self.rows.get(ix).cloned();
        } else if self
            .selected_row
            .as_ref()
            .is_some_and(|row| row.id != self.selected)
        {
            self.selected_row = None;
        }
        if std::mem::take(&mut self.reveal_selection)
            && let Some(ix) = self.selected_ix
        {
            self.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
        }
        self.matched = projection.matched;
        self.secure_packets = projection.secure_packets;
        self.download = projection.download;
        self.tunnel = projection.tunnel;

        if expired.as_ref() == Some(&self.selected) {
            self.begin_detail(String::new());
        }
    }
}

impl Workspace {
    pub(super) fn track_notes_change(&mut self, cx: &Cx) {
        self.track_annotation_edit(annotation_drafts::Field::Notes, cx);
    }

    pub(super) fn track_tags_change(&mut self, cx: &Cx) {
        self.track_annotation_edit(annotation_drafts::Field::Tags, cx);
    }

    fn track_annotation_edit(&mut self, field: annotation_drafts::Field, cx: &Cx) {
        if self.ins.annotation_suppressed
            || self.route != Route::Proxy
            || self.ins.selected.is_empty()
        {
            return;
        }
        let Some(record) = self.ins.record.as_deref().and_then(TrafficRecord::as_proxy) else {
            return;
        };
        let (text, saved) = match field {
            annotation_drafts::Field::Tags => (
                self.tags.read(cx).value().to_string(),
                record.metadata.tags.join(", "),
            ),
            annotation_drafts::Field::Notes => (
                self.notes.read(cx).value().to_string(),
                record.metadata.notes.clone().unwrap_or_default(),
            ),
        };
        let index = annotation_drafts::AnnotationDrafts::field_index(field);
        if self
            .ins
            .annotation_drafts
            .sync_editor_value(
                self.ins.dataset,
                &self.ins.selected,
                self.ins.annotation_instance,
                field,
                text,
                saved,
            )
            .is_err()
        {
            self.ins.annotation_feedback[index] = Some(
                self.t(
                    "Draft limit reached; current editor value is retained.",
                    "草稿空间已满，编辑器中的内容仍保留。",
                )
                .into(),
            );
        } else if !self.ins.annotation_drafts.is_in_flight(
            self.ins.dataset,
            &self.ins.selected,
            self.ins.annotation_instance,
            field,
        ) {
            self.ins.annotation_feedback[index] = None;
        }
    }

    fn adopt_annotation_snapshot(
        &mut self,
        snapshot: AnnotationSnapshot,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        let AnnotationSnapshot { record, version } = snapshot;
        let Some(live) = self.ins.record.as_deref().and_then(TrafficRecord::as_proxy) else {
            return;
        };
        let Some(incoming) = record.as_proxy() else {
            return;
        };
        if live.id != version.id
            || self
                .ins
                .current_304
                .as_ref()
                .is_some_and(|source| source.same_version(&version))
            || (pending_relay(incoming) && qianlier::model::traffic::is_relay_update(live))
        {
            return;
        }
        // Apply a complete stored snapshot only while its revision is current.
        // Never assign the editor contents, which may already be newer drafts.
        let Some(guard) = version.guard() else { return };
        self.ins.current_304 = incoming
            .response
            .as_ref()
            .is_some_and(|response| response.status_code == 304)
            .then(|| version.clone());
        self.ins.record = Some(record);
        drop(guard);
        self.format(w, cx);
    }

    pub(super) fn stash_annotation_drafts(&mut self, cx: &Cx) -> bool {
        let Some(record) = self.ins.record.as_deref().and_then(TrafficRecord::as_proxy) else {
            return true;
        };
        let id = self.ins.selected.clone();
        let dataset = self.ins.dataset;
        let instance = self.ins.annotation_instance;
        let note = self.notes.read(cx).value().to_string();
        let saved_note = record.metadata.notes.clone().unwrap_or_default();
        let tags = self.tags.read(cx).value().to_string();
        let saved_tags = record.metadata.tags.join(", ");
        for (field, value, saved) in [
            (annotation_drafts::Field::Notes, note, saved_note),
            (annotation_drafts::Field::Tags, tags, saved_tags),
        ] {
            let index = annotation_drafts::AnnotationDrafts::field_index(field);
            if self
                .ins
                .annotation_drafts
                .sync_editor_value(dataset, &id, instance, field, value, saved)
                .is_err()
            {
                self.ins.annotation_feedback[index] = Some(
                    self.t(
                        "Draft limit reached; current editor value is retained.",
                        "草稿空间已满，编辑器中的内容仍保留。",
                    )
                    .into(),
                );
                return false;
            }
        }
        true
    }

    fn restore_annotation_drafts(
        &mut self,
        id: &str,
        instance: Option<proxy::RecordInstance>,
        record: &proxy::TrafficRecord,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        let dataset = self.ins.dataset;
        let note = self
            .ins
            .annotation_drafts
            .get(dataset, id, instance, annotation_drafts::Field::Notes)
            .map(|draft| draft.text.clone())
            .unwrap_or_else(|| record.metadata.notes.clone().unwrap_or_default());
        let tags = self
            .ins
            .annotation_drafts
            .get(dataset, id, instance, annotation_drafts::Field::Tags)
            .map(|draft| draft.text.clone())
            .unwrap_or_else(|| record.metadata.tags.join(", "));
        self.ins.annotation_suppressed = true;
        self.notes
            .update(cx, |state, cx| state.set_value(note, w, cx));
        self.tags
            .update(cx, |state, cx| state.set_value(tags, w, cx));
        self.ins.annotation_suppressed = false;
    }

    pub(super) fn restore_favorites(&mut self, ids: HashSet<String>, w: &Window, cx: &Cx) {
        if !ids.is_empty() {
            self.ins.filters.favorites = Arc::new(ids);
            self.refresh(w, cx);
        }
    }

    fn toggle_favorite(&mut self, id: &str, w: &mut Window, cx: &mut Cx) {
        let ids = Arc::make_mut(&mut self.ins.filters.favorites);
        if !ids.remove(id) {
            ids.insert(id.to_owned());
        }

        self.ins.reconcile_favorite = self.ins.filters.favorites_only && id == self.ins.selected;
        self.save_favorites(self.ins.filters.favorites.clone(), w, cx);
        self.refresh(w, cx);
        cx.notify();
    }

    fn favorite_button(&self, id: impl Into<ElementId>, key: String, cx: &Cx) -> Button {
        let marked = self.ins.filters.favorites.contains(&key);
        ui::icon_button(
            id,
            ui::Glyph::Star,
            if marked {
                self.t("Unfavorite", "取消收藏")
            } else {
                self.t("Favorite", "收藏")
            },
        )
        .toggled(marked)
        .when(marked, |b| {
            b.text_color(cx.theme().warning)
                .bg(ui::palette(cx).warning_surface)
        })
        .on_click(cx.listener(move |s, _, w, cx| {
            cx.stop_propagation();
            s.toggle_favorite(&key, w, cx);
        }))
    }

    pub(super) fn proxy_totals(&self) -> (usize, u64, bool) {
        (self.ins.matched, self.ins.download, self.ins.tunnel)
    }
    pub(super) fn selected_packet_number(&self, w: &Window) -> Option<&str> {
        if self.route != Route::Capture || !Self::single_packet_pane(w) || self.ins.show_details {
            return None;
        }
        packet_number(&self.ins.selected)
    }

    /// TCP/UDP alone says nothing about encryption. We have positive labels
    /// only, so any unclassified packet makes the overall share unknown.
    pub(crate) fn capture_counts(&self) -> (usize, Option<usize>) {
        if self.route != Route::Capture {
            return (0, None);
        }
        let total = self.ins.matched;
        let secure = self.ins.secure_packets;
        (total, (total > 0 && total == secure).then_some(secure))
    }

    fn clear_unavailable(&self) -> bool {
        // Never infer shared storage emptiness from this route's filtered projection.
        self.ins.clearing
            || self
                .backend
                .state
                .traffic_store
                .try_lock()
                .is_ok_and(|store| store.is_empty())
    }
    pub(super) fn clear_sessions(&mut self, w: &mut Window, cx: &mut Cx) {
        self.begin_clear(None, w, cx);
    }

    pub(crate) fn can_retry_clear(&self, scope: qianlier::model::traffic::ClearScope) -> bool {
        !self.ins.clearing
            && !self.inspector_modal()
            && !self.system_confirming()
            && !scope.recovery_pending()
            && self
                .backend
                .state
                .traffic_store
                .try_lock()
                .is_ok_and(|store| store.clear_scope() == scope)
    }

    pub(crate) fn begin_clear(
        &mut self,
        expected: Option<qianlier::model::traffic::ClearScope>,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        if self.ins.clearing
            || self.inspector_modal()
            || self.system_confirming()
            || w.has_active_dialog(cx)
        {
            return;
        }
        let scope = self
            .backend
            .state
            .traffic_store
            .try_lock()
            .map(|store| store.clear_scope());
        let Ok(scope) = scope else {
            self.alert(
                self.t(
                    "Sessions are busy. Reopen Clear to review them.",
                    "会话库正忙，请稍后重新打开清空确认。",
                ),
                w,
                cx,
            );
            return;
        };
        if expected.is_some_and(|old| old != scope || scope.recovery_pending()) {
            self.alert(
                self.t(
                    "Clear request expired. Review sessions first.",
                    "原清空请求已失效，请重新核对会话。",
                ),
                w,
                cx,
            );
            return;
        }
        if scope.record_count() == 0 {
            return;
        }
        self.dismiss_pickers();
        self.ins.confirm_clear = Some(ClearConfirmation {
            focus: w
                .focused(cx)
                .unwrap_or_else(|| self.menu_focus.clear.clone()),
            scope,
        });
        w.focus(&self.menu_focus.cancel, cx);
        cx.notify();
    }
    fn finish_clear(&mut self, accepted: bool, w: &mut Window, cx: &mut Cx) {
        let Some(ClearConfirmation { focus, scope }) = self.ins.confirm_clear.take() else {
            return;
        };
        w.focus(&focus, cx);
        cx.notify();
        if !accepted || self.ins.clearing {
            return;
        }
        #[cfg(test)]
        if std::mem::take(&mut self.ins.fail_clear_before_command_once) {
            self.failure(
                self.t("Couldn’t clear sessions", "无法清空会话"),
                "injected clear failure before command".into(),
                w,
                cx,
            );
            return;
        }
        self.ins.clearing = true;
        let b = self.backend.clone();
        self.run(
            w,
            cx,
            async move { Ok(b.clear_traffic_if_unchanged(scope).await) },
            move |s, result, w, cx| {
                s.ins.clearing = false;
                cx.emit(WorkspaceEvent::ClearFinished(result.clone()));
                s.record_clear_result(scope, &result, w, cx);
                match result {
                    Err(error) => {
                        if error.kind() == qianlier::model::traffic::ClearFailureKind::ScopeChanged
                        {
                            s.refresh(w, cx);
                        }
                        cx.emit(WorkspaceEvent::Notice(error.summary().into()));
                    }
                    Ok(commit) => {
                        s.ins.dataset = commit.generation();
                        s.ins.annotation_drafts.retain_dataset(commit.generation());
                        s.ins.discard_route_contexts_except(commit.generation());
                        s.pages.capture.clear_packet_cursor();
                        s.ins.drafts.clear();
                        s.ins.reset();
                        s.ins.reset_route_view(s.route);
                        s.ins.library.clear_selection();
                        s.query.update(cx, |q, cx| q.set_value("", w, cx));
                        s.notes.update(cx, |n, cx| n.set_value("", w, cx));
                        s.tags.update(cx, |n, cx| n.set_value("", w, cx));
                        s.refresh(w, cx);
                        cx.emit(WorkspaceEvent::Cleared);
                    }
                }
            },
        );
    }

    fn restore_route_focus(
        &mut self,
        focus: RouteFocus,
        detail_ready: bool,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        if self.menu_focus.active_route.is_focused(w) {
            return;
        }
        match focus {
            RouteFocus::Query => w.focus(&self.query.focus_handle(cx), cx),
            RouteFocus::List => w.focus(&self.list_focus, cx),
            RouteFocus::Notes if detail_ready => w.focus(&self.notes.focus_handle(cx), cx),
            RouteFocus::Tags if detail_ready => w.focus(&self.tags.focus_handle(cx), cx),
            RouteFocus::Notes | RouteFocus::Tags | RouteFocus::Route => {
                w.focus(&self.menu_focus.active_route, cx)
            }
        }
    }

    pub(super) fn refresh(&mut self, w: &Window, cx: &Cx) {
        if self.ins.clearing || !matches!(self.route, Route::Proxy | Route::Capture) {
            return;
        }
        let query = self.query.read(cx).value().to_lowercase();
        #[cfg(test)]
        let query_snapshot = query.clone();
        self.ins.scope_ready = false;
        let b = self.backend.clone();
        let route = self.route;
        let capture = self.route == Route::Capture;
        let tree = self.ins.tree;
        let mut groups = self.ins.groups.clone();
        let filters = self.ins.filters.clone();
        #[cfg(test)]
        let filter_snapshot = (
            filters.active(),
            filters.favorites_only,
            filters.oldest_first,
            filters.favorites.iter().cloned().collect::<Vec<_>>(),
        );
        let preview = self.preview_request(cx);
        let analysis = self.ins.tools.analysis(capture);
        self.ins.revision += 1;
        let revision = self.ins.revision;
        let selected = self.ins.selected.clone();
        let epoch = self.ins.selection_epoch;
        let drafts = self.ins.drafts.keys().cloned().collect::<HashSet<_>>();
        let pending = self
            .ins
            .record
            .as_deref()
            .and_then(TrafficRecord::as_proxy)
            .is_some_and(pending_relay);
        self.run(
            w,
            cx,
            async move {
                #[cfg(test)]
                let hot_evidence;
                let (hot, mut records, latest, dataset, source_revision, store_revision) = {
                    let store = b.state.traffic_store.lock().await;
                    let hot = store.hot_records().to_vec();
                    #[cfg(test)]
                    {
                        hot_evidence = hot
                            .iter()
                            .filter_map(|record| {
                                let id = qianlier::model::traffic::record_id(record)?.to_owned();
                                Some((
                                    id.clone(),
                                    Arc::as_ptr(record) as usize,
                                    store
                                        .proxy_instance(&id)
                                        .map(|instance| format!("{instance:?}")),
                                ))
                            })
                            .collect();
                    }
                    let cold: Vec<Row> = store.cold_summaries().iter().map(cold_summary).collect();
                    let latest = if !capture && pending {
                        hot.iter()
                            .find(|item| {
                                item.as_proxy().is_some_and(|p| {
                                    p.id == selected && qianlier::model::traffic::is_relay_update(p)
                                })
                            })
                            .cloned()
                            .or_else(|| {
                                if store
                                    .cold_summaries()
                                    .iter()
                                    .any(|row| row.id == selected && row.relay_finished)
                                {
                                    store.get_by_id(&selected).map(Arc::new)
                                } else {
                                    None
                                }
                            })
                    } else {
                        None
                    };
                    let source_revision = *b.revision.borrow();
                    (
                        hot,
                        cold,
                        latest,
                        store.generation(),
                        source_revision,
                        store.change_revision(),
                    )
                };
                let mut rows = Vec::with_capacity(hot.len() * 2 + records.len());
                if capture {
                    rows.extend(hot.iter().filter_map(|record| hot_summary(record, true)));
                }
                rows.extend(hot.iter().filter_map(|record| hot_summary(record, false)));
                // Keep at most the selected connection. Release other Arcs
                // before filtering and sorting, even if a clear raced this job.
                drop(hot);
                rows.append(&mut records);
                let records = rows;
                #[cfg(test)]
                let raw_rows = records
                    .iter()
                    .map(|row| (row.id.clone(), row.record_type.clone()))
                    .collect::<Vec<_>>();
                // Check membership before search, grouping or the 5,000-row cap.
                let expired = (!selected.is_empty() && !records.iter().any(|r| r.id == selected))
                    .then_some(selected);
                let mut removed = drafts;
                if !capture && !removed.is_empty() {
                    for record in &records {
                        removed.remove(&record.id);
                    }
                } else {
                    removed.clear();
                }
                let threads = if capture {
                    replay::Threads::default()
                } else {
                    replay::Threads::from_rows(&records)
                };
                if !capture {
                    groups.set_dataset(dataset);
                }
                let total = records
                    .iter()
                    .filter(|row| row.capture.is_some() == capture)
                    .count();
                let preview_rows = records
                    .iter()
                    .filter(|row| row.capture.is_some() == capture)
                    .cloned()
                    .collect::<Vec<_>>();
                let preview = preview.map(|request| request.evaluate(&preview_rows, &filters));
                let mut projection =
                    project(records, capture, query, tree, groups, &filters, analysis);
                projection.source_revision = source_revision;
                projection.store_revision = store_revision;
                #[cfg(test)]
                {
                    projection.stage_evidence = Some(RefreshStageEvidence {
                        request_revision: revision,
                        callback_order: 0,
                        callback_accepted: false,
                        dataset_generation: dataset,
                        source_revision,
                        store_revision,
                        capture,
                        query: query_snapshot,
                        tree,
                        filters_active: filter_snapshot.0,
                        favorites_only: filter_snapshot.1,
                        oldest_first: filter_snapshot.2,
                        favorites: filter_snapshot.3,
                        hot_records: hot_evidence,
                        raw_rows,
                        matched: projection.matched,
                        projected_rows: projection
                            .rows
                            .iter()
                            .map(|row| (row.id.clone(), row.record_type.clone()))
                            .collect(),
                    });
                }
                Ok((
                    dataset,
                    source_revision,
                    store_revision,
                    removed,
                    total,
                    preview,
                    projection,
                    expired,
                    threads,
                    latest,
                ))
            },
            move |s,
                  (
                dataset,
                source_revision,
                store_revision,
                removed,
                total,
                preview,
                rows,
                expired,
                threads,
                latest,
            ),
                  w,
                  cx| {
                #[cfg(test)]
                let mut rows = rows;
                #[cfg(test)]
                if let Some(mut evidence) = rows.stage_evidence.take() {
                    evidence.callback_order = s.ins.refresh_stage_evidence.len() + 1;
                    evidence.callback_accepted = revision == s.ins.revision;
                    s.ins.refresh_stage_evidence.push(evidence);
                }
                if revision != s.ins.revision || s.route != route {
                    return;
                }
                let restore_was_pending = s.ins.route_restore_pending == Some(route);
                let restore_context_matches = restore_was_pending
                    && Inspector::route_context_index(route)
                        .and_then(|index| s.ins.route_contexts[index].as_ref())
                        .is_some_and(|context| context.dataset == dataset);
                if s.ins.dataset != dataset {
                    s.ins.dataset = dataset;
                    s.ins.annotation_drafts.retain_dataset(dataset);
                    s.ins.tools.reset();
                    s.ins.drafts.clear();
                    s.pages.capture.clear_packet_cursor();
                    s.ins.begin_detail(String::new());
                    s.ins.discard_route_contexts_except(dataset);
                    if !restore_context_matches {
                        s.ins.reset_route_view(route);
                        s.query.update(cx, |input, cx| input.set_value("", w, cx));
                        s.refresh(w, cx);
                        return;
                    }
                }
                s.ins.source_revision = source_revision;
                s.ins.store_revision = store_revision;
                s.ins.drafts.retain(|id, _| !removed.contains(id));
                s.ins.total = total;
                s.receive_preview(preview);
                s.ins.threads = threads;
                let expired = expired.filter(|_| s.ins.selection_epoch == epoch);
                s.ins.apply_rows(revision, rows, expired);
                if let Some(target) = s.ins.take_route_return(route, dataset) {
                    if let Some(target) = target {
                        if !target.selected.is_empty() {
                            let selected = target.selected;
                            let packet_cursor_epoch = target.packet_cursor_epoch;
                            s.open_detail(selected.clone(), false, w, cx);
                            s.ins.packet_cursor_epoch = packet_cursor_epoch;
                            s.ins.navigation.scroll = target.detail_scroll;
                            if route == Route::Proxy {
                                s.ins.route_drafts = Some(RouteDrafts {
                                    dataset,
                                    request: s.ins.request,
                                    selected,
                                    annotation_instance: target.annotation_instance,
                                    selection_epoch: s.ins.selection_epoch,
                                    focus: target.focus,
                                });
                                if !matches!(target.focus, RouteFocus::Notes | RouteFocus::Tags) {
                                    s.restore_route_focus(target.focus, false, w, cx);
                                }
                            } else {
                                s.restore_route_focus(target.focus, false, w, cx);
                            }
                        } else {
                            s.restore_route_focus(target.focus, false, w, cx);
                        }
                    } else {
                        s.alert(
                            s.t(
                                "Traffic changed; session wasn’t restored",
                                "流量已变化，未恢复原记录",
                            ),
                            w,
                            cx,
                        );
                    }
                }
                if let Some(editor) = &s.ins.replay {
                    editor.update(cx, |e, cx| e.sync_history(&s.ins.threads, cx));
                }
                // Terminal CONNECT/WS updates share a row ID. Preserve the
                // current tab, edits and selection across the replacement.
                if epoch == s.ins.selection_epoch
                    && let Some(record) = latest
                    && let Some(now) = record.as_proxy()
                    && let Some(old) = s.ins.record.as_deref().and_then(TrafficRecord::as_proxy)
                    && now.id == s.ins.selected
                    && old.id == now.id
                    && pending_relay(old)
                {
                    let kind = ws_selection::kind_for_record(now);
                    let next_tab = ws_selection::refresh_tab_after_record(
                        s.ins.tab,
                        s.ins.tab_manually_selected,
                        &s.ins.selected,
                        s.ins.selection_epoch,
                        &now.id,
                        epoch,
                        kind,
                    );
                    s.ins.record = Some(record);
                    if next_tab != s.ins.tab {
                        s.set_detail_tab(next_tab, false, w, cx);
                    } else {
                        s.format_at(w, cx, s.ins.navigation.current);
                    }
                }
                // Advance after explicitly unstarring a result. Filtering alone
                // must not replace a selected request or discard its drafts.
                if !capture
                    && std::mem::take(&mut s.ins.reconcile_favorite)
                    && s.ins.filters.favorites_only
                    && s.ins.selected_ix.is_none()
                    && let Some(first) = s.ins.rows.iter().find(|row| row.is_entity())
                {
                    s.select_detail(first.id.clone(), w, cx);
                }
            },
        );
    }
    fn select(&mut self, id: &str, w: &mut Window, cx: &mut Cx) {
        let Some(row) = self
            .ins
            .rows
            .iter()
            .find(|row| row.is_entity() && row.id == id)
        else {
            return;
        };
        self.select_detail(row.id.clone(), w, cx);
    }
    fn toggle_group(&mut self, key: tree::GroupKey, w: &mut Window, cx: &mut Cx) {
        self.ins.groups.toggle(key);
        self.refresh(w, cx);
        cx.notify();
    }
    fn select_detail(&mut self, id: String, w: &mut Window, cx: &mut Cx) {
        self.open_detail(id, false, w, cx);
    }

    fn open_detail(&mut self, id: String, compare_live: bool, w: &mut Window, cx: &mut Cx) {
        self.open_checked_detail(id, compare_live, None, w, cx)
    }

    fn open_replay_original(&mut self, id: String, w: &mut Window, cx: &mut Cx) {
        let Some(child) = self.ins.record.as_deref().and_then(TrafficRecord::as_proxy) else {
            return;
        };
        let Some(original) = child.metadata.replay_of.as_deref() else {
            return;
        };
        if original != id || child.id == id || self.ins.tab != 0 {
            return;
        }
        self.ins.history_sequence = self.ins.history_sequence.wrapping_add(1);
        let Some(operation) = self.detail_operation(0) else {
            return;
        };
        let child_id = self.ins.selected.clone();
        let backend = self.backend.clone();
        #[cfg(test)]
        let completion = self.ins.original_gate.take();
        #[cfg(test)]
        let gate = completion.clone();
        self.run(
            w,
            cx,
            async move {
                #[cfg(test)]
                if let Some(gate) = &gate {
                    gate.started
                        .store(true, std::sync::atomic::Ordering::SeqCst);
                    gate.release.notified().await;
                }
                let (child, target, loaded) = {
                    let store = backend.state.traffic_store.lock().await;
                    (
                        HistoryRecord::track(&store, &child_id),
                        HistoryRecord::track(&store, &id),
                        load_stored_record(&store, &id),
                    )
                };
                #[cfg(test)]
                if let Some(gate) = gate {
                    gate.completion_read_started
                        .store(true, std::sync::atomic::Ordering::SeqCst);
                    gate.completion_read_release.notified().await;
                }
                Ok((id, child, target, loaded))
            },
            move |s, (id, child, target, (record, generation, instance, source)), w, cx| {
                #[cfg(test)]
                let _completion = completion.map(PreviousResponseCompletion);
                if !s.accepts_history(&operation) || generation != operation.dataset {
                    return;
                }
                let Some(child) = child.filter(|child| child.instance == operation.instance) else {
                    return;
                };
                let Some(child_guard) = child.guard() else {
                    return;
                };
                let Some(_target_guard) = target.as_ref().and_then(HistoryRecord::guard) else {
                    // A missing read can be followed by reinsertion, and a
                    // successful read by eviction. Recheck membership once,
                    // never re-read the payload or adopt the stale snapshot.
                    drop(child_guard);
                    let store = s.backend.state.traffic_store.clone();
                    cx.spawn_in(w, async move |this, cx| {
                        #[cfg(test)]
                        let _expiry_completion = _completion;
                        let store = store.lock().await;
                        if store.generation() != operation.dataset
                            || !child.current_in(&store)
                            || store.contains_proxy(&id)
                        {
                            return;
                        }
                        if let Err(error) = this.update_in(cx, |s, w, cx| {
                            if s.accepts_history(&operation) {
                                s.alert(s.t("Couldn’t load original", "无法加载原请求"), w, cx);
                                cx.notify();
                            }
                        }) {
                            eprintln!("Window closed while checking original session: {error}");
                        }
                    })
                    .detach();
                    return;
                };
                let Some(record) = record.filter(|r| r.as_proxy().is_some_and(|r| r.id == id))
                else {
                    s.alert(
                        s.t("Couldn’t read original detail", "无法读取原请求详情"),
                        w,
                        cx,
                    );
                    return;
                };
                s.open_loaded_detail(id, record, instance, source, w, cx);
            },
        );
    }

    fn open_loaded_detail(
        &mut self,
        id: String,
        record: Arc<TrafficRecord>,
        instance: Option<proxy::RecordInstance>,
        source: Option<HistoryRecord>,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        if self.route != Route::Proxy
            || self.ins.selected == id
            || !self.stash_annotation_drafts(cx)
        {
            return;
        }
        if let Some(ix) = self
            .ins
            .rows
            .iter()
            .position(|row| row.is_entity() && row.id == id)
        {
            self.ins.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
        } else if self.ins.tree && source.is_some() {
            self.ins.reveal_selection = true;
            self.ins.groups.request_reveal(id.clone());
            self.refresh(w, cx);
        }
        self.ins.begin_detail(id);
        self.ins.annotation_instance = instance;
        self.ins.current_304 = source;
        if let Some(proxy) = record.as_proxy() {
            self.find.update(cx, |q, cx| q.set_value("", w, cx));
            self.restore_annotation_drafts(&proxy.id, instance, proxy, w, cx);
        }
        let pending = record.as_proxy().is_some_and(pending_relay);
        self.ins.record = Some(record);
        self.ins.difference = None;
        self.ins.show_difference = false;
        self.format(w, cx);
        if pending {
            self.refresh(w, cx);
        }
        cx.notify();
    }

    fn history_operation(&self, status: u16) -> Option<HistoryOperation> {
        let operation = self.detail_operation(2)?;
        (operation.record.as_proxy()?.response.as_ref()?.status_code == status).then_some(operation)
    }

    fn detail_operation(&self, tab: usize) -> Option<HistoryOperation> {
        let record = self.ins.record.clone()?;
        let proxy = record.as_proxy()?;
        if self.route != Route::Proxy
            || self.ins.tab != tab
            || self.in_network_tool()
            || self.replaying()
            || proxy.id != self.ins.selected
        {
            return None;
        }
        Some(HistoryOperation {
            tab,
            sequence: self.ins.history_sequence,
            request: self.ins.request,
            selection: self.ins.selection_epoch,
            dataset: self.ins.dataset,
            instance: self.ins.annotation_instance,
            record,
        })
    }

    fn accepts_history(&self, operation: &HistoryOperation) -> bool {
        self.route == Route::Proxy
            && self.ins.tab == operation.tab
            && !self.in_network_tool()
            && !self.replaying()
            && self.ins.history_sequence == operation.sequence
            && self.ins.selection_epoch == operation.selection
            && self.ins.dataset == operation.dataset
            && self.ins.annotation_instance == operation.instance
            && self
                .ins
                .record
                .as_ref()
                .is_some_and(|r| Arc::ptr_eq(r, &operation.record))
            && operation
                .record
                .as_proxy()
                .is_some_and(|r| self.ins.accepts_detail(&r.id, operation.request))
    }

    fn install_history_lookup(
        &mut self,
        source: Option<&HistoryRecord>,
        result: Option<body_view::history::Lookup>,
    ) {
        let Some(mut result) = result else {
            self.ins.history_report = Some(body_view::history::Report {
                inapplicable: true,
                ..Default::default()
            });
            return;
        };
        // A miss cannot be made conclusive if membership changed while searching.
        // Never take the store lock while holding per-record revision guards.
        if result.hit.is_none()
            && let Some(revision) = result.revision
            && !self
                .backend
                .state
                .traffic_store
                .try_lock()
                .is_ok_and(|store| store.change_revision() == revision)
        {
            result.report.changed = true;
        }
        let origin_guard = source.and_then(HistoryRecord::guard);
        let candidate_guard = result.hit.as_ref().and_then(HistoryRecord::guard);
        if origin_guard.is_none() {
            result.report.origin_expired = true;
        } else if result.hit.is_some() && candidate_guard.is_none() {
            result.report.changed = true;
        } else if let Some(hit) = &result.hit {
            self.ins.formatted.previous = Some(hit.id.clone());
            self.ins.history_evidence = self
                .ins
                .record
                .as_deref()
                .and_then(TrafficRecord::as_proxy)
                .map(body_view::history::Evidence::verified);
        }
        self.ins.history_report = Some(result.report);
    }

    fn retry_history(&mut self, request: u64, sequence: u64, w: &Window, cx: &mut Cx) {
        if self.ins.request != request
            || self.ins.history_sequence != sequence
            || self.ins.history_retry == Some(sequence)
            || self.ins.formatted.previous.is_some()
            || !self
                .ins
                .history_report
                .is_some_and(|report| report.retryable())
        {
            return;
        }
        let Some(source) = self.ins.current_304.clone() else {
            return;
        };
        self.ins.history_sequence = sequence.wrapping_add(1);
        let Some(operation) = self.history_operation(304) else {
            return;
        };
        self.ins.history_retry = Some(operation.sequence);
        cx.notify();
        let record = operation.record.clone();
        let backend = self.backend.clone();
        let origin = source.clone();
        #[cfg(test)]
        let completion = self.ins.initial_history_gate.take();
        #[cfg(test)]
        let gate = completion.clone();
        self.run(
            w,
            cx,
            async move {
                let lookup = if let Some(current) = record.as_proxy() {
                    Some(body_view::history::previous(&backend, current, &origin).await)
                } else {
                    None
                };
                #[cfg(test)]
                if let Some(gate) = gate {
                    gate.completion_read_started
                        .store(true, std::sync::atomic::Ordering::SeqCst);
                    gate.completion_read_release.notified().await;
                }
                Ok(lookup)
            },
            move |s, lookup, _, _| {
                #[cfg(test)]
                let _completion = completion.map(PreviousResponseCompletion);
                if !s.accepts_history(&operation) {
                    return;
                }
                s.ins.history_retry = None;
                s.install_history_lookup(Some(&source), lookup);
            },
        );
    }

    fn open_previous_response(
        &mut self,
        id: String,
        expected_request: u64,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        if self.ins.request != expected_request || self.ins.formatted.previous.as_ref() != Some(&id)
        {
            return;
        }
        let Some(source) = self.ins.current_304.clone() else {
            return;
        };
        if source.id != self.ins.selected
            || source.dataset != self.ins.dataset
            || source.instance != self.ins.annotation_instance
            || source.id == id
        {
            return;
        }
        self.ins.history_sequence = self.ins.history_sequence.wrapping_add(1);
        let Some(operation) = self.history_operation(304) else {
            return;
        };
        if !self.stash_annotation_drafts(cx) {
            return;
        }
        self.ins.history_changed = false;
        if let Some(report) = &mut self.ins.history_report {
            report.recheck = Default::default();
        }
        self.read_previous_response(id, source, operation, false, w, cx);
    }

    fn read_previous_response(
        &mut self,
        id: String,
        source: HistoryRecord,
        operation: HistoryOperation,
        reread: bool,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        let load_id = id.clone();
        let current = operation.record.clone();
        let origin = source.clone();
        let backend = self.backend.clone();
        #[cfg(test)]
        let completion_gate = self.previous_response_test_gate.take();
        #[cfg(test)]
        let test_gate = completion_gate.clone();
        self.run(
            w,
            cx,
            async move {
                #[cfg(test)]
                if let Some(gate) = &test_gate {
                    gate.started
                        .store(true, std::sync::atomic::Ordering::SeqCst);
                    gate.release.notified().await;
                }
                let mut counts = body_view::history::Counts::default();
                let (actual_dataset, valid_source, record, candidate) = {
                    let store = backend.state.traffic_store.lock().await;
                    let valid_source = origin.current_in(&store);
                    let candidate = HistoryRecord::track(&store, &load_id);
                    let record = if !valid_source {
                        None
                    } else if candidate.is_none() {
                        counts.missing += 1;
                        None
                    } else if let Some(hot) = store
                        .hot_records()
                        .iter()
                        .find(|record| record.as_proxy().is_some_and(|r| r.id == load_id))
                    {
                        counts.hot += 1;
                        Some(hot.clone())
                    } else {
                        counts.cold += 1;
                        match store.try_get_by_id(&load_id) {
                            Ok(Some(record)) => Some(Arc::new(record)),
                            Ok(None) => {
                                counts.missing += 1;
                                None
                            }
                            Err(_) => {
                                counts.failed += 1;
                                None
                            }
                        }
                    };
                    (store.generation(), valid_source, record, candidate)
                };
                #[cfg(test)]
                if let Some(gate) = &test_gate {
                    gate.completion_read_generation
                        .store(actual_dataset, std::sync::atomic::Ordering::SeqCst);
                    gate.completion_read_started
                        .store(true, std::sync::atomic::Ordering::SeqCst);
                    gate.completion_read_release.notified().await;
                }
                let record = record.filter(|candidate| {
                    if let Some((now, previous)) = current.as_proxy().zip(candidate.as_proxy())
                        && previous.id == load_id
                    {
                        counts.checked += 1;
                        body_view::history::matches(now, previous)
                    } else {
                        counts.failed += 1;
                        false
                    }
                });
                Ok((actual_dataset, valid_source, record, candidate, counts))
            },
            move |s, (actual_dataset, valid_source, record, candidate, counts), w, cx| {
                #[cfg(test)]
                let _completion = completion_gate.map(|gate| {
                    gate.callback_ran
                        .store(true, std::sync::atomic::Ordering::SeqCst);
                    PreviousResponseCompletion(gate)
                });
                if !s.accepts_history(&operation)
                    || actual_dataset != operation.dataset
                    || !valid_source
                {
                    return;
                }
                if let Some(report) = &mut s.ins.history_report {
                    report.recheck.add(counts);
                }
                // Missing IDs have no revision cell. Recheck membership before
                // removing an action, without waiting on storage on the UI thread.
                let Some(candidate) = candidate else {
                    let Ok(store) = s.backend.state.traffic_store.try_lock() else {
                        s.ins.history_changed = true;
                        return;
                    };
                    if source.current_in(&store) && !store.contains_proxy(&id) {
                        s.ins.formatted.previous = None;
                    } else {
                        s.ins.history_changed = true;
                    }
                    return;
                };
                let Some(source_guard) = source.guard() else {
                    return;
                };
                // Check revisions before applying a miss, too. A re-read belongs
                // to this click and cannot supersede a later one.
                let Some(candidate_guard) = candidate.guard() else {
                    drop(source_guard);
                    // One re-read for this click. A moving target requires a new user action.
                    if reread {
                        s.ins.history_changed = true;
                    } else {
                        s.read_previous_response(id, source, operation, true, w, cx);
                    }
                    return;
                };
                let Some(record) = record else {
                    s.ins.formatted.previous = None;
                    return;
                };
                let report = s.ins.history_report.take();
                let evidence = operation
                    .record
                    .as_proxy()
                    .map(body_view::history::Evidence::verified);
                let request = s.ins.begin_detail(id.clone());
                s.ins.history_report = report;
                s.ins.history_evidence = evidence;
                s.ins.annotation_instance = candidate.instance;
                s.ins.back_to_304 = Some(source.clone());
                s.ins.record = Some(record.clone());
                drop(candidate_guard);
                drop(source_guard);
                s.find.update(cx, |query, cx| query.set_value("", w, cx));
                if let Some(previous) = record.as_proxy() {
                    s.restore_annotation_drafts(&id, candidate.instance, previous, w, cx);
                }
                if s.ins.accepts_detail(&id, request) {
                    s.format(w, cx);
                }
            },
        );
    }

    fn return_to_304(&mut self, w: &mut Window, cx: &mut Cx) {
        let Some(origin) = self.ins.back_to_304.clone() else {
            return;
        };
        self.ins.history_sequence = self.ins.history_sequence.wrapping_add(1);
        let Some(operation) = self.history_operation(200) else {
            return;
        };
        if origin.dataset != operation.dataset {
            return;
        }
        let backend = self.backend.clone();
        let id = origin.id.clone();
        #[cfg(test)]
        let detail_gate = self.ins.detail_load_gate.take();
        #[cfg(test)]
        let completion_gate = self.previous_response_test_gate.take();
        #[cfg(test)]
        let test_gate = completion_gate.clone();
        self.run(
            w,
            cx,
            async move {
                #[cfg(test)]
                if let Some(gate) = detail_gate {
                    let _ = gate.started.send(id.clone());
                    gate.release
                        .await
                        .map_err(|_| "test detail load gate was dropped".to_owned())?;
                }
                let loaded = load_record_with_instance(&backend, &id).await;
                #[cfg(test)]
                if let Some(gate) = test_gate {
                    gate.completion_read_started
                        .store(true, std::sync::atomic::Ordering::SeqCst);
                    gate.completion_read_release.notified().await;
                }
                Ok(loaded)
            },
            move |s, (record, generation, instance, source), w, cx| {
                #[cfg(test)]
                let _completion = completion_gate.map(PreviousResponseCompletion);
                if !s.accepts_history(&operation) || generation != operation.dataset {
                    return;
                }
                // The single detail read issues a token only for a retained 304.
                // Preserve the displayed 200 and its editors until we can adopt it.
                let Some((record, source)) = record
                    .zip(source)
                    .filter(|(_, current)| origin.same_version(current))
                else {
                    s.alert(
                        s.t("Couldn’t verify the original 304", "无法核实原 304 会话"),
                        w,
                        cx,
                    );
                    return;
                };
                let Some(_guard) = origin.guard() else {
                    return;
                };
                s.open_loaded_detail(source.id.clone(), record, instance, Some(source), w, cx);
            },
        );
    }

    fn open_checked_detail(
        &mut self,
        id: String,
        compare_live: bool,
        history: Option<Arc<TrafficRecord>>,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        self.ins.cancel_route_restore(self.route);
        if self.route == Route::Proxy {
            if let Some(ix) = self
                .ins
                .rows
                .iter()
                .position(|row| row.is_entity() && row.id == id)
            {
                self.ins.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
            } else if self.ins.tree && !id.is_empty() {
                self.ins.reveal_selection = true;
                self.ins.groups.request_reveal(id.clone());
                self.refresh(w, cx);
            }
            // A repeated click must not discard drafts, search state or a pending read.
            if !id.is_empty() && self.ins.selected == id {
                cx.notify();
                return;
            }
        }
        // The original may still be selected after sending, even if it has
        // left the hot window. Share it only for this comparison.
        if !self.stash_annotation_drafts(cx) {
            return;
        }
        let source = self.ins.record.as_ref().filter(|_| compare_live).cloned();
        let request = self.ins.begin_detail(id.clone());
        cx.notify();
        let b = self.backend.clone();
        #[cfg(test)]
        let detail_load_gate = self.ins.detail_load_gate.take();
        self.run(
            w,
            cx,
            async move {
                #[cfg(test)]
                if let Some(gate) = detail_load_gate {
                    let _ = gate.started.send(id.clone());
                    gate.release
                        .await
                        .map_err(|_| "test detail load gate was dropped".to_owned())?;
                }
                let (record, generation, instance, current_304) =
                    load_record_with_instance(&b, &id).await;
                let record = record.filter(|candidate| {
                    history.as_ref().is_none_or(|record| {
                        record
                            .as_proxy()
                            .zip(candidate.as_proxy())
                            .is_some_and(|(a, b)| body_view::history::matches(a, b))
                    })
                });
                let difference = if compare_live
                    && let Some(child) = record.as_deref().and_then(TrafficRecord::as_proxy)
                {
                    replay::Difference::from_live_original(&b, source, child).await
                } else {
                    None
                };
                Ok((id, generation, record, instance, current_304, difference))
            },
            move |s, (id, generation, r, instance, current_304, difference), w, cx| {
                let accepted = s.ins.accepts_detail(&id, request);
                #[cfg(test)]
                s.ins.detail_callback_observations.push((
                    request,
                    id.clone(),
                    r.is_some(),
                    accepted,
                ));
                if !accepted {
                    return;
                }
                if generation != s.ins.dataset {
                    return;
                }
                let Some(r) = r else {
                    s.ins.begin_detail(String::new());
                    if s.route == Route::Capture {
                        s.pages.capture.clear_packet_cursor();
                    }
                    s.notes.update(cx, |n, cx| n.set_value("", w, cx));
                    s.tags.update(cx, |n, cx| n.set_value("", w, cx));
                    s.alert(s.t("Session expired", "记录已过期"), w, cx);
                    return;
                };
                s.ins.annotation_instance = instance;
                s.ins.current_304 = current_304;
                let route_focus = if let Some(r) = r.as_proxy() {
                    s.find.update(cx, |q, cx| q.set_value("", w, cx));
                    let route_focus = s.ins.route_drafts.take().and_then(|draft| {
                        (draft.dataset == s.ins.dataset
                            && draft.request == request
                            && draft.selected == id
                            && draft.annotation_instance == instance
                            && draft.selection_epoch == s.ins.selection_epoch)
                            .then_some(draft.focus)
                    });
                    if route_focus.is_none() {
                        s.restore_annotation_drafts(&id, instance, r, w, cx);
                    }
                    route_focus
                } else {
                    None
                };
                s.ins.show_difference = difference.is_some();
                s.ins.difference = difference;
                let pending = r.as_proxy().is_some_and(pending_relay);
                let kind = r
                    .as_proxy()
                    .map(ws_selection::kind_for_record)
                    .unwrap_or(ws_selection::WsRecordKind::Unknown);
                s.ins.record = Some(r);
                if s.route == Route::Proxy {
                    let tab = ws_selection::selected_tab_after_detail(s.ins.tab, kind);
                    if tab != s.ins.tab {
                        s.set_detail_tab(tab, false, w, cx);
                    } else {
                        s.format(w, cx);
                    }
                    // Close the race with a terminal event during detail load.
                    if pending {
                        s.refresh(w, cx);
                    }
                    if let Some(action) = s.ins.pending_action.take() {
                        s.run_row_action(action, w, cx);
                    }
                }
                if let Some(focus) = route_focus {
                    s.restore_route_focus(focus, true, w, cx);
                }
            },
        );
    }
    pub(super) fn refresh_detail_locale(&mut self, w: &Window, cx: &Cx) {
        if self.ins.tab == 0 {
            let locale = self.locale();
            self.ins.overview = self
                .ins
                .record
                .as_deref()
                .and_then(TrafficRecord::as_proxy)
                .map(|record| overview::build_overview(record, locale));
            return;
        }
        if matches!(self.ins.tab, 1..=4) {
            self.format_at(w, cx, self.ins.navigation.current);
        }
    }

    fn format(&mut self, w: &Window, cx: &Cx) {
        self.format_at(w, cx, self.ins.page.saturating_mul(body::PAGE));
    }

    fn format_at(&mut self, w: &Window, cx: &Cx, target: usize) {
        // A pending selection or language change may finish while a tool is
        // visible. Returning to Sessions formats the current record once.
        if self.in_network_tool() {
            return;
        }
        let locale = self.locale();
        let Some(record) = self.ins.record.clone() else {
            return;
        };
        if self.replaying()
            && self.ins.tab == 2
            && record
                .as_proxy()
                .and_then(|r| r.response.as_ref())
                .is_some_and(|r| r.status_code == 304)
        {
            // Locale changes and save receipts can arrive behind the editor.
            // Keep the last verified action until the response is visible again.
            self.ins.deferred_304_format = true;
            return;
        }
        self.ins.deferred_304_format = false;
        self.ins.history_changed = false;
        self.ins.history_retry = None;
        if self.ins.back_to_304.is_none() {
            self.ins.history_report = None;
            self.ins.history_evidence = None;
        }
        let (tab, mode, path, page) = (
            self.ins.tab,
            self.ins.mode,
            self.ins.path.clone(),
            self.ins.page,
        );
        let query = self.find.read(cx).value().to_string();
        self.ins.request += 1;
        let request = self.ins.request;
        self.ins.lines.clear();
        self.ins.formatted = body::Page::default();
        self.ins.navigation.loading = matches!(tab, 1 | 2);
        if matches!(tab, 1 | 2) {
            self.ins
                .navigation
                .focus
                .get_or_insert_with(|| cx.focus_handle().tab_stop(true));
        }
        self.ins.navigation.source = None;
        self.ins.navigation.reflowing = false;
        if tab == 3 {
            self.ins.tools.decoded = None;
            self.run(
                w,
                cx,
                async move {
                    tokio::task::spawn_blocking(move || {
                        record
                            .as_proxy()
                            .and_then(qianlier::model::measurement::decoded_size)
                    })
                    .await
                    .map_err(|e| e.to_string())
                },
                move |s, size, _, _| {
                    if request == s.ins.request && s.ins.tab == 3 {
                        s.ins.tools.decoded = size;
                    }
                },
            );
            return;
        }
        if tab == 0 {
            self.ins.overview = record
                .as_proxy()
                .map(|record| overview::build_overview(record, locale));
            return;
        }
        self.ins.overview = None;
        if tab == 8 {
            return;
        }
        let metrics = body_view::source::Metrics::new(self.detail_width(w), w, cx);
        let system = cx.text_system().clone();
        let backend = self.backend.clone();
        let history = self.history_operation(304);
        if history.is_some() {
            self.ins
                .history_focus
                .get_or_insert_with(|| cx.focus_handle().tab_stop(true));
        }
        let source_304 = self.ins.current_304.clone().filter(|source| {
            history.is_some()
                && source.dataset == self.ins.dataset
                && source.id == self.ins.selected
                && source.instance == self.ins.annotation_instance
        });
        let lookup = source_304.clone();
        #[cfg(test)]
        let initial_gate = lookup
            .as_ref()
            .and_then(|_| self.ins.initial_history_gate.take());
        #[cfg(test)]
        let lookup_gate = initial_gate.clone();
        self.run(
            w,
            cx,
            async move {
                let mut view = body::Page::default();
                let mut previous = None;
                if let Some(r) = record.as_proxy() {
                    let req = &r.request;
                    match tab {
                        1 | 2 => {
                            view =
                                body_view::preview(r, tab == 1, mode, &path, &query, page, locale);
                            if let Some(origin) = &lookup {
                                previous =
                                    Some(body_view::history::previous(&backend, r, origin).await);
                                #[cfg(test)]
                                if let Some(gate) = lookup_gate {
                                    gate.completion_read_started
                                        .store(true, std::sync::atomic::Ordering::SeqCst);
                                    gate.completion_read_release.notified().await;
                                }
                            }
                            let headers = if tab == 1 {
                                Some(&req.headers)
                            } else {
                                r.response.as_ref().map(|v| &v.headers)
                            };
                            if let Some(headers) = headers {
                                view.headers = headers
                                    .iter()
                                    .flat_map(|(key, values)| {
                                        values.iter().map(move |value| {
                                            (
                                                SharedString::from(key.clone()),
                                                SharedString::from(value.clone()),
                                            )
                                        })
                                    })
                                    .collect();
                                view.headers.sort_by(|a, b| a.0.cmp(&b.0));
                            }
                        }
                        4 => view.text = body_view::graphql::render(r, locale),
                        5 => view = body::ws_page(r, page, locale),
                        _ => {}
                    }
                }
                let source = matches!(tab, 1 | 2) && mode < 2 && view.caption.is_some();
                let mut lines = vec![];
                for line in view.text.lines() {
                    if lines.len() >= 150_000 {
                        view.error = Some(
                            locale
                                .text(
                                    "Display limited to 150,000 rows. Refine the search.",
                                    "仅显示前 150,000 行，请使用搜索缩小范围。",
                                )
                                .into(),
                        );
                        break;
                    }
                    let mut part = line;
                    while !source && part.len() > 2048 {
                        let cut = part.floor_char_boundary(2048);
                        lines.push(SharedString::from(part[..cut].to_string()));
                        part = &part[cut..];
                    }
                    lines.push(SharedString::from(part.to_string()));
                }
                view.text.clear();
                view.text.shrink_to_fit();
                let layout = (source && !lines.is_empty()).then(|| {
                    body_view::source::Layout::build(
                        metrics,
                        Arc::from(lines.as_slice()),
                        system,
                        view.match_lines.last().map(|v| v.0).unwrap_or(lines.len()),
                    )
                });
                Ok((view, lines, layout, previous))
            },
            move |s, (view, lines, layout, previous), _, _| {
                #[cfg(test)]
                let _completion = initial_gate.map(PreviousResponseCompletion);
                if s.ins.request != request
                    || history.as_ref().is_some_and(|op| !s.accepts_history(op))
                {
                    return;
                }
                s.ins.navigation.loading = false;
                s.ins.navigation.source = layout;
                s.ins.install_body(request, view, lines, target);
                if history.is_some() {
                    s.install_history_lookup(source_304.as_ref(), previous);
                }
            },
        );
    }
    pub(super) fn har(&mut self, import: bool, w: &mut Window, cx: &mut Cx) {
        self.har_selection(import, None, w, cx)
    }
    fn har_selection(
        &mut self,
        import: bool,
        ids: Option<Vec<String>>,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        self.har_selection_with_restore(import, ids, None, w, cx)
    }
    fn har_selection_with_restore(
        &mut self,
        import: bool,
        ids: Option<Vec<String>>,
        restore_focus: Option<FocusHandle>,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        let b = self.backend.clone();
        let quiet = self.route == Route::Proxy;
        if import {
            let reply = cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: None,
            });
            self.run_named(
                self.t("HAR import failed", "导入 HAR 失败"),
                w,
                cx,
                async move {
                    let Some(file) = reply
                        .await
                        .map_err(|e| e.to_string())?
                        .map_err(|e| e.to_string())?
                        .and_then(|mut v| v.pop())
                    else {
                        return Ok(None);
                    };
                    let count = commands::traffic::import_traffic_har_file(&b.state, file).await?;
                    b.notify_traffic_changed();
                    Ok(Some(count))
                },
                move |s, n, w, cx| {
                    if let Some(n) = n {
                        s.refresh(w, cx);
                        if quiet {
                            s.proxy_feedback(format!("HAR · {n}"), w, cx)
                        } else {
                            w.push_notification(format!("HAR · {n}"), cx)
                        }
                    }
                },
            );
        } else {
            let locale = self.locale();
            let is_single = ids.is_some();
            let current_ids = ids.unwrap_or_else(|| self.ins.export_ids.clone());
            let all_ids = self.ins.all_export_ids.clone();
            let hidden_count = self.ins.hidden_count;
            let hidden_favorites = self.ins.hidden_favorites;
            let source_revision = self.ins.source_revision;
            let store_revision = self.ins.store_revision;
            let scope_ready =
                self.ins.scope_ready && *self.backend.revision.borrow() == source_revision;
            let capture_route = self.route == Route::Capture;
            let dataset = self.ins.dataset;
            let owner = cx.weak_entity();
            let original_focus = restore_focus
                .or_else(|| w.focused(cx))
                .unwrap_or_else(|| cx.focus_handle().tab_stop(true));
            let fallback_focus = self.menu_focus.sessions.clone();
            let cancel_focus = cx.focus_handle().tab_stop(true);
            let initial_focus = std::cell::Cell::new(true);
            let target_is_live = scope_ready && current_ids.iter().all(|id| all_ids.contains(id));
            w.open_dialog(cx, move |dialog, w, cx| {
                if initial_focus.replace(false) {
                    w.focus(&cancel_focus, cx);
                }
                let title = locale.text("Export HAR", "导出 HAR");
                let warning = locale.text(
                    "URLs, queries and request or response bodies may contain sensitive information. Review the file before sharing.",
                    "URL、查询参数以及请求或响应正文可能包含敏感信息。分享前请检查文件。",
                );
                let mut choices = v_flex().gap_2();
                if is_single {
                    if current_ids.len() == 1 && target_is_live {
                        let target = current_ids.clone();
                        let owner = owner.clone();
                        choices = choices.child(
                            Button::new("har-export-target")
                                .primary()
                                .label(locale.text("Export this session · 1", "导出此会话 · 1"))
                                .on_click(move |_, w, cx| {
                                    w.close_dialog(cx);
                                    if let Some(owner) = owner.upgrade() {
                                        owner.update(cx, |s, cx| {
                                            s.write_har_snapshot(target.clone(), dataset, source_revision, store_revision, w, cx)
                                        });
                                    }
                                }),
                        );
                    } else {
                        choices = choices.child(
                            div().text_color(cx.theme().danger)
                                .child(locale.text("This session is no longer available.", "此会话已不可用。")),
                        );
                    }
                } else {
                    let matching_label = if capture_route {
                        locale.text("Current matches unavailable on Capture", "抓包页无当前代理筛选结果").to_owned()
                    } else if scope_ready {
                        format!(
                            "{} · {}",
                            locale.text("Current matching sessions", "当前筛选结果"),
                            current_ids.len()
                        )
                    } else {
                        locale.text("Updating matches…", "正在更新筛选结果…").to_owned()
                    };
                    let matching_over_limit = current_ids.len() > proxy::har::MAX_HAR_ENTRIES;
                    let matching_label = if matching_over_limit {
                        format!("{matching_label} · {}", locale.text("over 5,000; narrow filters", "超过 5,000 条，请收窄筛选"))
                    } else if !capture_route && current_ids.is_empty() {
                        format!("{matching_label} · {}", locale.text("no sessions", "无会话"))
                    } else {
                        matching_label
                    };
                    let target = current_ids.clone();
                    let matching_owner = owner.clone();
                    let matching_button = Button::new("har-export-matching")
                        .primary()
                        .label(matching_label)
                        .disabled(capture_route || !scope_ready || current_ids.is_empty() || matching_over_limit)
                        .on_click(move |_, w, cx| {
                            w.close_dialog(cx);
                            if let Some(owner) = matching_owner.upgrade() {
                                owner.update(cx, |s, cx| {
                                    s.write_har_snapshot(target.clone(), dataset, source_revision, store_revision, w, cx)
                                });
                            }
                        });
                    choices = choices.child(matching_button);
                    if !all_ids.is_empty() {
                        let target = all_ids.clone();
                        let all_owner = owner.clone();
                        let over_limit = target.len() > proxy::har::MAX_HAR_ENTRIES;
                        let detail = if hidden_count > 0 {
                            format!(
                                "{} · {}  ({})",
                                locale.text("All proxy sessions", "全部代理会话"),
                                target.len(),
                                locale.text(
                                    &format!("{hidden_count} hidden · {hidden_favorites} favorites"),
                                    &format!("隐藏 {hidden_count} · 收藏 {hidden_favorites}"),
                                )
                            )
                        } else {
                            format!("{} · {}", locale.text("All proxy sessions", "全部代理会话"), target.len())
                        };
                        let detail = if over_limit {
                            format!("{detail} · {}", locale.text("over 5,000; narrow filters", "超过 5,000 条，请收窄筛选"))
                        } else {
                            detail
                        };
                        let detail = if !scope_ready {
                            locale.text("Updating snapshot…", "正在更新快照…").to_owned()
                        } else {
                            detail
                        };
                        let all_button = Button::new("har-export-all")
                                .label(detail)
                                .disabled(!scope_ready || over_limit)
                                .on_click(move |_, w, cx| {
                                    w.close_dialog(cx);
                                    if let Some(owner) = all_owner.upgrade() {
                                        owner.update(cx, |s, cx| {
                                            s.write_har_snapshot(target.clone(), dataset, source_revision, store_revision, w, cx)
                                        });
                                    }
                                });
                        choices = choices.child(all_button);
                    }
                    if current_ids.is_empty() && all_ids.is_empty() {
                        choices = choices.child(
                            div().child(locale.text("No proxy sessions can be exported.", "没有可导出的代理会话。")),
                        );
                    }
                }
                dialog
                    .title(title)
                    .close_button(false)
                    .centered()
                    .w((w.viewport_size().width - w.rem_size() * 2.).min(w.rem_size() * 32.))
                    .child(
                        v_flex()
                            .gap_3()
                            .child(choices)
                            .child(div().text_color(cx.theme().danger).child(warning))
                            .child(
                                Button::new("har-export-cancel")
                                    .ghost()
                                    .track_focus(&cancel_focus)
                                    .label(locale.text("Cancel", "取消"))
                                    .on_click(|_, w, cx| w.close_dialog(cx)),
                            ),
                    )
                    .on_close({
                        let original_focus = original_focus.clone();
                        let fallback_focus = fallback_focus.clone();
                        move |_, w, cx| {
                        w.focus(&original_focus, cx);
                        if w.focused(cx).is_none() {
                            w.focus(&fallback_focus, cx);
                        }
                    }})
            });
        }
    }
    fn write_har_snapshot(
        &mut self,
        ids: Vec<String>,
        dataset: u64,
        source_revision: u64,
        store_revision: u64,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        if ids.is_empty()
            || ids.len() > proxy::har::MAX_HAR_ENTRIES
            || self.ins.dataset != dataset
            || !self.ins.scope_ready
            || *self.backend.revision.borrow() != source_revision
        {
            self.failure(
                self.t("HAR export failed", "导出 HAR 失败"),
                "The selected sessions are no longer available.".into(),
                w,
                cx,
            );
            return;
        }
        let reply = cx.prompt_for_new_path(
            &dirs::download_dir().unwrap_or_default(),
            Some("Qianlier.har"),
        );
        let b = self.backend.clone();
        let quiet = self.route == Route::Proxy;
        let locale = self.locale();
        let return_focus = w
            .focused(cx)
            .unwrap_or_else(|| self.menu_focus.sessions.clone());
        self.run_named(
            self.t("HAR export failed", "导出 HAR 失败"),
            w,
            cx,
            async move {
                let Some(file) = reply
                    .await
                    .map_err(|e| e.to_string())?
                    .map_err(|e| e.to_string())?
                else {
                    return Ok(None);
                };
                let (before, before_change) = {
                    let store = b.state.traffic_store.lock().await;
                    (store.generation(), store.change_revision())
                };
                if before != dataset
                    || before_change != store_revision
                    || *b.revision.borrow() != source_revision
                {
                    return Err("Traffic changed while the export range was open".into());
                }
                let text =
                    commands::traffic::export_traffic_har_at_revision(
                        &b.state,
                        ids,
                        dataset,
                        store_revision,
                    )
                    .await
                    .map_err(|error| {
                        match error.as_str() {
                        "HAR exceeds 64 MiB" => locale.text(
                            "HAR exceeds 64 MiB; narrow the matching range and try again.",
                            "HAR 超过 64 MiB；请收窄筛选范围后重试。",
                        ).to_owned(),
                        "HAR selection exceeds 5000 IDs" => locale.text(
                            "HAR exceeds 5,000 sessions; narrow the matching range and try again.",
                            "HAR 超过 5,000 条会话；请收窄筛选范围后重试。",
                        ).to_owned(),
                        _ => error,
                    }
                    })?;
                let (current_generation, current_change) = {
                    let store = b.state.traffic_store.lock().await;
                    (store.generation(), store.change_revision())
                };
                if current_generation != dataset
                    || current_change != store_revision
                    || *b.revision.borrow() != source_revision
                {
                    return Err("Traffic changed during HAR export".into());
                }
                // This validation is the export's linearization point. Later
                // clears do not alter the already serialized immutable text.
                #[cfg(test)]
                let before_write_gate = HAR_BEFORE_FILE_WRITE_GATE.lock().unwrap().take();
                #[cfg(test)]
                if let Some(gate) = before_write_gate {
                    gate.await
                        .map_err(|_| "HAR test write barrier was dropped".to_owned())?;
                }
                let write_file = file.clone();
                tokio::task::spawn_blocking(move || {
                    Self::write_har_atomically(&write_file, text.as_bytes())
                })
                .await
                .map_err(|error| error.to_string())?
                .map_err(|error| error.to_string())?;
                Ok(Some(file))
            },
            move |s, saved, w, cx| {
                if let Some(file) = saved {
                    cx.emit(WorkspaceEvent::HarExported(file));
                    if quiet {
                        s.proxy_feedback(s.t("HAR saved", "已导出 HAR"), w, cx)
                    } else {
                        w.push_notification(s.t("HAR saved", "已导出 HAR"), cx)
                    }
                } else {
                    w.focus(&return_focus, cx);
                }
            },
        );
    }
    fn write_har_atomically(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
        Self::write_har_atomically_with_ops(
            path,
            bytes,
            |file, bytes| {
                #[cfg(test)]
                if HAR_FAIL_AFTER_PREFIX.swap(false, std::sync::atomic::Ordering::AcqRel) {
                    let split = bytes.len().min(8);
                    std::io::Write::write_all(file, &bytes[..split])?;
                    return Err(std::io::Error::other(
                        "injected post-prefix HAR write failure",
                    ));
                }
                std::io::Write::write_all(file, bytes)
            },
            |file| file.sync_all(),
            || Ok(()),
            |temporary, target| std::fs::rename(temporary, target),
        )
    }

    fn write_har_atomically_with_ops(
        path: &std::path::Path,
        bytes: &[u8],
        write: impl FnOnce(&mut std::fs::File, &[u8]) -> std::io::Result<()>,
        sync: impl FnOnce(&std::fs::File) -> std::io::Result<()>,
        before_target_recheck: impl FnOnce() -> std::io::Result<()>,
        replace: impl FnOnce(&std::path::Path, &std::path::Path) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        use std::sync::atomic::{AtomicU64, Ordering};

        static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| std::path::Path::new("."));
        let existing = match std::fs::symlink_metadata(path) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "refusing a symbolic-link HAR target",
                ));
            }
            Ok(metadata) if !metadata.file_type().is_file() => {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "HAR target must be a regular file",
                ));
            }
            Ok(metadata) => Some(metadata),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        if existing.is_some() {
            let mut options = std::fs::OpenOptions::new();
            options.write(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.custom_flags(libc::O_NOFOLLOW);
            }
            // Opening without truncation verifies the caller can replace a
            // writable file under its mode and ACL. O_NOFOLLOW prevents an
            // intervening path swap from opening a symlink referent.
            drop(options.open(path)?);
        }
        #[cfg(unix)]
        let existing_identity = existing.as_ref().map(|metadata| {
            use std::os::unix::fs::MetadataExt;
            (metadata.dev(), metadata.ino())
        });

        let (temporary_path, mut temporary) = (0..64)
            .find_map(|_| {
                let sequence = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
                let candidate = parent.join(format!(
                    ".qianlier-har-{}-{sequence}.tmp",
                    std::process::id()
                ));
                let mut options = std::fs::OpenOptions::new();
                options.write(true).create_new(true);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::OpenOptionsExt;
                    options.mode(0o600);
                }
                match options.open(&candidate) {
                    Ok(file) => Some(Ok((candidate, file))),
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => None,
                    Err(error) => Some(Err(error)),
                }
            })
            .transpose()?
            .ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::AlreadyExists,
                    "could not reserve a temporary HAR file name",
                )
            })?;

        let cleanup_error = |error: std::io::Error| match std::fs::remove_file(&temporary_path) {
            Ok(()) => error,
            Err(cleanup) => {
                std::io::Error::other(format!("{error}; temporary-file cleanup failed: {cleanup}"))
            }
        };
        if let Err(error) = write(&mut temporary, bytes) {
            return Err(cleanup_error(error));
        }
        if let Err(error) = sync(&temporary) {
            return Err(cleanup_error(error));
        }
        drop(temporary);
        if let Err(error) = before_target_recheck() {
            return Err(cleanup_error(error));
        }
        let current = match std::fs::symlink_metadata(path) {
            Ok(metadata) if metadata.file_type().is_file() => Some(metadata),
            Ok(_) => {
                return Err(cleanup_error(std::io::Error::new(
                    std::io::ErrorKind::PermissionDenied,
                    "HAR target changed to a non-regular file",
                )));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => return Err(cleanup_error(error)),
        };
        #[cfg(unix)]
        let same_entry = {
            use std::os::unix::fs::MetadataExt;
            match (&existing_identity, &current) {
                (Some((expected_dev, expected_ino)), Some(metadata)) => {
                    metadata.dev() == *expected_dev && metadata.ino() == *expected_ino
                }
                (None, None) => true,
                _ => false,
            }
        };
        #[cfg(not(unix))]
        let same_entry = existing.is_none() == current.is_none();
        if !same_entry {
            return Err(cleanup_error(std::io::Error::new(
                std::io::ErrorKind::AlreadyExists,
                "HAR target changed during export",
            )));
        }
        replace(&temporary_path, path).map_err(cleanup_error)?;
        Ok(())
    }

    fn reveal_after_switch(&mut self) {
        self.ins.reveal_selection = true;
        if self.ins.tree && !self.ins.selected.is_empty() {
            self.ins.groups.request_reveal(self.ins.selected.clone());
        }
    }

    pub(super) fn toggle_tree(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.can_toggle_tree() {
            self.ins.tree = !self.ins.tree;
            self.reveal_after_switch();
            self.refresh(w, cx);
            cx.notify();
        }
    }
    pub(super) fn toggle_packet_detail(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.route == Route::Capture && !self.ins.selected.is_empty() {
            if Self::single_packet_pane(w) {
                self.ins.show_details = false;
                w.focus(&self.list_focus, cx);
            } else {
                self.ins.packet_expanded = !self.ins.packet_expanded;
            }
            cx.notify();
        }
    }

    pub(super) fn reveal_search(&mut self, cx: &mut Cx) {
        self.ins.packet_expanded = false;
        self.ins.show_details = false;
        self.dismiss_pickers();
        cx.notify();
    }

    fn ssl_message(
        &self,
        removed: bool,
        result: &commands::ssl_proxying::HostUpdate,
    ) -> &'static str {
        if !result.running {
            self.t(
                "Saved for the next proxy start.",
                "已保存，下次启动代理时应用。",
            )
        } else if removed {
            self.t(
                "Host removed. New connections will pass through.",
                "已移除主机，新连接将直接转发。",
            )
        } else if !result.decrypting {
            self.t(
                "Saved. Restart the proxy to inspect this host.",
                "已保存，重启代理后才能解密此主机。",
            )
        } else {
            self.t(
                "New connections with matching SNI can be inspected.",
                "已保存，仅尝试解密 SNI 匹配的新连接。",
            )
        }
    }

    pub(super) fn change_ssl_host(&mut self, host: String, enabled: bool, w: &Window, cx: &mut Cx) {
        if self.ssl_busy || self.settings.ssl_proxying_hosts.contains(&host) != enabled {
            return;
        }
        self.ssl_busy = true;
        self.ins.ssl_feedback = None;
        self.ins.ssl_error_feedback = None;
        cx.notify();
        let target = host.clone();
        let b = self.backend.clone();
        let epoch = self.ins.selection_epoch;
        #[cfg(test)]
        let injected = self.ins.ssl_result.take();
        #[cfg(test)]
        let injected_error = self.ins.ssl_error.take();
        #[cfg(test)]
        let delayed_result = self.ins.ssl_delayed_result.take();
        self.run(
            w,
            cx,
            async move {
                #[cfg(test)]
                if let Some(receiver) = delayed_result {
                    let result = receiver.await.unwrap_or_else(|_| {
                        Err("Synthetic HTTPS host update was cancelled".into())
                    });
                    let settings = b.state.settings.lock().await.clone();
                    return Ok((result, settings));
                }
                #[cfg(test)]
                if let Some(result) = injected {
                    let mut settings = b.state.settings.lock().await;
                    settings.ssl_proxying_hosts.retain(|h| h != &host);
                    if !enabled {
                        settings.ssl_proxying_hosts.push(host);
                    }
                    return Ok((Ok(result), settings.clone()));
                }
                #[cfg(test)]
                if let Some((error, saved)) = injected_error {
                    let mut settings = b.state.settings.lock().await;
                    if saved {
                        settings.ssl_proxying_hosts.retain(|h| h != &host);
                        if !enabled {
                            settings.ssl_proxying_hosts.push(host);
                        }
                    }
                    let error = if saved {
                        format!("SSL host saved, but live update failed: {error}")
                    } else {
                        error
                    };
                    return Ok((Err(error), settings.clone()));
                }
                let result = commands::ssl_proxying::update_host(host, !enabled, &b.state).await;
                let settings = b.state.settings.lock().await.clone();
                Ok((result, settings))
            },
            move |s, (result, settings), w, cx| {
                s.ssl_busy = false;
                s.settings.ssl_proxying_hosts = settings.ssl_proxying_hosts;
                let result = match result {
                    Ok(result) => result,
                    Err(error) => {
                        let saved = error.starts_with("SSL host saved, but live update failed:");
                        if saved {
                            s.restart_required = true;
                            cx.emit(WorkspaceEvent::SettingsSaved {
                                restart_required: true,
                            });
                        }
                        let message = if saved {
                            s.t(
                                "Saved, but live update failed. Restart the proxy before reconnecting.",
                                "已保存，但运行中更新失败。重启代理后再重新连接。",
                            )
                        } else {
                            s.t(
                                "Could not change HTTPS inspection. Try again.",
                                "更改 HTTPS 监听失败，请重试。",
                            )
                        };
                        let inline = s.route == Route::Proxy
                            && s.ins.selection_epoch == epoch
                            && s.ins
                                .record
                                .as_deref()
                                .and_then(|r| r.as_proxy())
                                .is_some_and(|r| {
                                    AllowlistTarget::from_request(
                                        r.request.host.as_deref(),
                                        &r.request.uri,
                                    )
                                    .host()
                                        == Some(target.as_str())
                                });
                        if inline {
                            s.ins.ssl_error_feedback = Some(message.into());
                            cx.notify();
                        } else {
                            #[cfg(test)]
                            w.push_notification(
                                ObservedSslNotification {
                                    message,
                                    sent_payloads: &mut s.ins.ssl_notification_payloads,
                                },
                                cx,
                            );
                            #[cfg(not(test))]
                            w.push_notification(message, cx);
                        }
                        return;
                    }
                };
                s.update_runtime_ssl_host(&target, result.running, result.decrypting);
                cx.emit(WorkspaceEvent::SettingsSaved {
                    restart_required: result.restart_required,
                });
                let message = s.ssl_message(enabled, &result);
                if s.route == Route::Settings {
                    #[cfg(test)]
                    w.push_notification(
                        ObservedSslNotification {
                            message,
                            sent_payloads: &mut s.ins.ssl_notification_payloads,
                        },
                        cx,
                    );
                    #[cfg(not(test))]
                    w.push_notification(message, cx);
                } else if s.route == Route::Proxy {
                    let inline = s.ins.selection_epoch == epoch
                        && s.ins
                            .record
                            .as_deref()
                            .and_then(|r| r.as_proxy())
                            .is_some_and(|r| {
                                AllowlistTarget::from_request(
                                    r.request.host.as_deref(),
                                    &r.request.uri,
                                )
                                .host()
                                    == Some(target.as_str())
                            });
                    if inline {
                        s.ins.ssl_feedback = Some((enabled, result));
                    } else {
                        #[cfg(test)]
                        w.push_notification(
                            ObservedSslNotification {
                                message,
                                sent_payloads: &mut s.ins.ssl_notification_payloads,
                            },
                            cx,
                        );
                        #[cfg(not(test))]
                        w.push_notification(message, cx);
                    }
                }
            },
        );
    }

    /// Keep the live allow-list in step with the running proxy policy. The
    /// listener switch reads this together with saved settings; historical
    /// rows never feed back into it.
    fn update_runtime_ssl_host(&mut self, host: &str, running: bool, decrypting: bool) {
        if !running {
            self.runtime_ssl_hosts = None;
            return;
        }
        if self.runtime_ssl_hosts.is_none() {
            self.runtime_ssl_hosts =
                Some(self.settings.ssl_proxying_hosts.iter().cloned().collect());
        }
        if let Some(hosts) = self.runtime_ssl_hosts.as_mut() {
            if decrypting {
                hosts.insert(host.to_owned());
            } else {
                hosts.remove(host);
            }
        }
    }

    fn passthrough_allowlist_notice(
        &self,
        target: &AllowlistTarget,
        cx: &Cx,
    ) -> impl IntoElement + use<> {
        let locale = self.locale();
        let muted = cx.theme().muted_foreground;
        let mut header = h_flex()
            .id("passthrough-notice-header")
            .flex_1()
            .min_w_0()
            .gap_1()
            .flex_wrap()
            .items_center()
            .child(
                ui::icon(ui::Glyph::ShieldOff)
                    .size_3()
                    .flex_shrink_0()
                    .text_color(muted),
            )
            .child(div().min_w_0().child(locale.text(
                "This recorded session stays unchanged.",
                "已记录会话保持不变。",
            )));
        let action: AnyElement = match target {
            AllowlistTarget::Host(host) => {
                let saved = self
                    .settings
                    .ssl_proxying_hosts
                    .iter()
                    .any(|entry| entry == host);
                let runtime = self
                    .runtime_ssl_hosts
                    .as_ref()
                    .map(|hosts| hosts.contains(host));
                let state = status::listener_state(saved, runtime);
                let pressed = status::listener_pressed(state);
                let note = match state {
                    ListenerState::NotListed => locale.text(
                        "Not listed; new connections pass through.",
                        "未列入名单；新连接直通。",
                    ),
                    ListenerState::Listed => locale.text(
                        "Applies to new matching connections.",
                        "仅对后续匹配的新连接生效。",
                    ),
                    ListenerState::RestartRequired => locale.text(
                        "Saved; restart proxy before reconnecting.",
                        "已保存；重启代理后再重新连接。",
                    ),
                    ListenerState::RemovedPendingRestart => locale.text(
                        "Removed; restart proxy to apply.",
                        "已移除；重启代理后生效。",
                    ),
                };
                let history_note =
                    locale.text("The recorded session is unchanged.", "已记录会话保持不变。");
                header = header
                    .aria_label(format!(
                        "{} · {note}",
                        locale.text("The recorded session is unchanged", "已记录会话保持不变")
                    ))
                    .child(div().min_w_0().text_color(muted).child(note));
                let label = format!(
                    "{} · {history_note} · {note}",
                    status::listener_a11y(state, host, locale)
                );
                let tip = format!(
                    "{} · {host}\n{history_note}\n{note}",
                    status::listener_label(state, locale),
                );
                let click_host = host.clone();
                gpui_kit::component::switch::Switch::new("passthrough-allowlist")
                    .small()
                    .checked(pressed)
                    .accessibility_label(label)
                    .tooltip(tip)
                    .disabled(self.ssl_busy)
                    .on_change(cx.listener(move |s, _, w, cx| {
                        let saved = s
                            .settings
                            .ssl_proxying_hosts
                            .iter()
                            .any(|entry| entry == &click_host);
                        let runtime = s
                            .runtime_ssl_hosts
                            .as_ref()
                            .map(|hosts| hosts.contains(&click_host));
                        let state = status::listener_state(saved, runtime);
                        let pressed = status::listener_pressed(state);
                        s.change_ssl_host(click_host.clone(), pressed, w, cx);
                    }))
                    .into_any_element()
            }
            AllowlistTarget::Ipv6Literal(_) | AllowlistTarget::Invalid => {
                let reason = target.reason(locale).unwrap_or_default();
                let hint = h_flex()
                    .id("passthrough-allowlist-hint")
                    .aria_label(reason)
                    .min_w_0()
                    .gap_1()
                    .text_xs()
                    .text_color(muted)
                    .child(ui::icon(ui::Glyph::CircleAlert).size_3().flex_shrink_0())
                    .child(div().min_w_0().child(reason));
                #[cfg(test)]
                let hint = hint.test_support();
                hint.into_any_element()
            }
        };
        #[cfg(test)]
        let header = header.test_support();
        let notice = h_flex()
            .id("passthrough-notice")
            .flex_shrink_0()
            .mx_3()
            .my_1()
            .px_2()
            .py_1()
            .gap_2()
            .items_center()
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().sidebar)
            .text_xs()
            .child(header)
            .child(action);
        #[cfg(test)]
        let notice = notice.test_support();
        notice
    }

    fn inspect_text(&mut self, title: &'static str, text: String, w: &mut Window, cx: &mut Cx) {
        #[cfg(test)]
        {
            // Capture the exact values passed to the real dialog bindings. This
            // is binding evidence only; TestPlatform does not expose painted glyphs.
            self.last_inspected_text = Some((title.to_owned(), text.clone()));
        }
        let field = cx.new(|cx| TextareaState::new(w, cx).default_value(text));
        let focus = field.clone();
        w.open_dialog(cx, move |dialog, w, _| {
            dialog
                .title(title)
                .centered()
                .w((w.viewport_size().width - w.rem_size() * 3.).min(w.rem_size() * 42.))
                .child(
                    Textarea::new(&field)
                        .aria_label(title)
                        .readonly(true)
                        .h(w.viewport_size().height * 0.45),
                )
        });
        focus.update(cx, |field, cx| field.focus(w, cx));
    }

    fn select_detail_tab(&mut self, ix: usize, w: &mut Window, cx: &mut Cx) {
        self.set_detail_tab(ix, true, w, cx);
    }

    fn set_detail_tab(&mut self, ix: usize, manually_selected: bool, w: &mut Window, cx: &mut Cx) {
        self.ins.tab_manually_selected = manually_selected;
        if self.ins.tab == ix {
            return;
        }
        if matches!(self.ins.tab, 1 | 2) {
            self.ins.body_modes[self.ins.tab - 1] = self.ins.mode;
        }
        self.ins.tab = ix;
        self.ins.mode = match ix {
            1 | 2 => self.ins.body_modes[ix - 1],
            _ => 0,
        };
        self.ins.show_find = false;
        self.find.update(cx, |q, cx| q.set_value("", w, cx));
        self.ins.headers_open = false;
        self.ins.page = 0;
        self.ins.path.clear();
        self.format(w, cx);
        cx.notify();
    }

    fn detail_width(&self, w: &Window) -> Pixels {
        let rem = w.rem_size();
        let compact = w.viewport_size().width < rem * 45.;
        w.viewport_size().width
            - rem * if compact { 2.75 } else { 3.375 }
            - if compact {
                Pixels::ZERO
            } else {
                self.session_preference(w)
            }
    }

    fn details(&self, w: &Window, cx: &mut Cx, details_focus: Option<&FocusHandle>) -> AnyElement {
        use gpui_kit::component::{
            empty::Empty,
            tab::{Tab, TabBar},
        };
        use ui::{Glyph, icon, icon_button, unit};
        let rem = w.rem_size();
        let compact = w.viewport_size().width < rem * 45.;
        let short = w.viewport_size().height < rem * 30.;
        let width = self.detail_width(w);
        let wide = width >= rem * 43.;

        let Some(record) = &self.ins.record else {
            let loading = !self.ins.selected.is_empty();
            let message = if loading {
                self.t("Loading…", "正在加载…")
            } else if self.route == Route::Capture {
                self.t(
                    "Select a packet to inspect its bytes",
                    "选择数据包查看协议和字节",
                )
            } else {
                self.t(
                    "Select a session to inspect the request and response",
                    "选择会话查看请求和响应",
                )
            };
            return Empty::new()
                .size_full()
                .p_3()
                .gap_2()
                .text_size(unit(13.))
                .text_color(cx.theme().muted_foreground)
                .when(!loading, |d| d.child(icon(Glyph::ScanSearch).size_6()))
                .child(message)
                .into_any_element();
        };
        if self.route == Route::Capture
            && !self.ins.selected.is_empty()
            && matches!(record.as_ref(), TrafficRecord::Capture(_))
        {
            let cursor = self.pages.capture.packet_cursor(
                self.ins.dataset,
                &self.ins.selected,
                self.ins.packet_cursor_epoch,
                cx,
            );
            return routes::capture::details_with_cursor(Arc::clone(record), cursor, self.locale());
        }
        let mut pane = v_flex().size_full().min_w_0().overflow_hidden();
        if let Some(r) = record.as_proxy() {
            let active = self.ins.tab;
            let extra = if active >= 4 {
                Some(active)
            } else if r.request.path.contains("graphql")
                || r.request
                    .content_type
                    .as_deref()
                    .is_some_and(|t| t.contains("graphql"))
            {
                Some(4)
            } else if !r.ws_frames.is_empty() || r.ws_frame.is_some() {
                Some(5)
            } else {
                None
            };
            let condensed = width
                < rem
                    * (if self.chinese { 23. } else { 26. }
                        + if extra.is_some() { 5. } else { 0. });
            // The fifth slot represents a different domain tab for each request.
            // Kit keys its tabs by position, so keep the stable IDs on their labels.
            let tabs = TabBar::new("detail-tabs")
                .when(short || condensed, |tabs| tabs.small())
                .w_full()
                .px_3()
                .flex_shrink_0()
                .selected_index(active.min(4))
                .children((0..4).chain(extra).map(|ix| {
                    let (id, zh) = TABS[ix];
                    let title = self.t(id, zh);
                    let label = div()
                        .id(id)
                        .text_size(unit(if wide { 13. } else { 12. }))
                        .when(active == ix, |v| v.font_weight(FontWeight::SEMIBOLD))
                        .child(title);
                    #[cfg(test)]
                    let label = label.test_support();
                    Tab::new()
                        .aria_label(title)
                        .mr(unit(4.))
                        .rounded(cx.theme().radius)
                        .child(label)
                        .on_click(cx.listener(move |s, _, w, cx| s.select_detail_tab(ix, w, cx)))
                }));
            if self.ins.selected_ix.is_none() {
                pane = pane.child(
                    div()
                        .px_2()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child(self.t("Outside current list", "所选请求不在列表中")),
                );
            }
            pane = pane.children(self.replay_thread(r, cx));

            let owner = cx.weak_entity();
            let locale = self.locale();
            let selected = self.ins.selected.clone();
            let ssl_host = r
                .request
                .host
                .as_deref()
                .and_then(commands::ssl_proxying::normalize_host)
                .map(|host| {
                    let enabled = self.settings.ssl_proxying_hosts.contains(&host);
                    (host, enabled)
                });
            let starred = self.ins.filters.favorites.contains(&selected);
            let sending = self.ins.sending;
            let more = icon_button(
                "request-more",
                Glyph::Ellipsis,
                self.t("More request actions", "更多请求操作"),
            );
            let more = ui::dropdown(more, &self.menu_focus.request, move |menu, window, _| {
                let item = |label: &'static str, action: list::RowAction| {
                    let owner = owner.clone();
                    let selected = selected.clone();
                    PopupMenuItem::new(label).on_click(move |_, w, cx| {
                        if let Some(owner) = owner.upgrade() {
                            owner.update(cx, |s, cx| {
                                if s.ins.selected == selected {
                                    if matches!(action, list::RowAction::Export) {
                                        let selected = s.ins.selected.clone();
                                        let restore_focus = s.menu_focus.request.clone();
                                        s.har_selection_with_restore(
                                            false,
                                            Some(vec![selected]),
                                            Some(restore_focus),
                                            w,
                                            cx,
                                        );
                                    } else {
                                        s.run_row_action(action, w, cx);
                                    }
                                }
                            });
                        }
                    })
                };
                let menu = if condensed {
                    let star = if starred {
                        locale.text("Unfavorite", "取消收藏")
                    } else {
                        locale.text("Favorite", "收藏")
                    };
                    menu.item(
                        item(locale.text("Replay…", "重放…"), list::RowAction::Replay)
                            .disabled(sending),
                    )
                    .item(item(star, list::RowAction::Favorite))
                } else {
                    menu
                };
                let mut menu = menu
                    .item(item(
                        locale.text("View full URL…", "查看完整网址…"),
                        list::RowAction::InspectUrl,
                    ))
                    .item(item(
                        locale.text("Copy cURL…", "复制 cURL…"),
                        list::RowAction::Curl,
                    ))
                    .item(item(
                        locale.text("Export selected HAR…", "导出所选 HAR…"),
                        list::RowAction::Export,
                    ));
                if let Some((host, enabled)) = ssl_host.clone() {
                    let owner = owner.clone();
                    let selected = selected.clone();
                    let label = if enabled {
                        locale.text("Remove SSL host", "移除 SSL 主机")
                    } else {
                        locale.text("Add SSL host", "添加 SSL 主机")
                    };
                    menu = menu.separator().item(PopupMenuItem::new(label).on_click(
                        move |_, w, cx| {
                            if let Some(owner) = owner.upgrade() {
                                owner.update(cx, |s, cx| {
                                    if s.ins.selected == selected {
                                        s.change_ssl_host(host.clone(), enabled, w, cx);
                                    }
                                });
                            }
                        },
                    ));
                }
                menu = menu.separator();
                for (ix, &(en, zh)) in TABS.iter().enumerate().skip(4) {
                    if extra == Some(ix) {
                        continue;
                    }
                    let owner = owner.clone();
                    let selected = selected.clone();
                    menu = menu.item(PopupMenuItem::new(locale.text(en, zh)).on_click(
                        move |_, w, cx| {
                            if let Some(owner) = owner.upgrade() {
                                owner.update(cx, |s, cx| {
                                    if s.ins.selected == selected {
                                        s.select_detail_tab(ix, w, cx)
                                    }
                                });
                            }
                        },
                    ));
                }
                menu.scrollable(true)
                    .max_h(window.viewport_size().height - window.rem_size() * 2.)
            });
            use gpui_kit::base::ElementExt as _;
            let tools = h_flex()
                .on_prepaint(Self::protect_toolbar)
                .gap_1()
                .flex_shrink_0()
                .child(
                    icon_button("copy-url", Glyph::Copy, self.t("Copy URL", "复制 URL"))
                        .tooltip(format!(
                            "{}\n{}\n{} · {}",
                            self.t("Copy URL", "复制 URL"),
                            request_url(r),
                            r.metadata.http_version,
                            if r.metadata.source == proxy::TrafficSource::Tunnel
                                || r.metadata.device_id.is_some()
                            {
                                self.t("Device tunnel", "设备隧道")
                            } else {
                                self.t("Proxy", "代理")
                            }
                        ))
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.run_row_action(list::RowAction::CopyUrl, w, cx)
                        })),
                )
                .when(!condensed && !sending, |tools| {
                    tools.child(
                        icon_button("replay", Glyph::RotateCw, self.t("Replay…", "重放…"))
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.dispatch(DesktopCommand::ReplaySelected, w, cx)
                            })),
                    )
                })
                .when(!condensed, |tools| {
                    tools.child(self.favorite_button("favorite", self.ins.selected.clone(), cx))
                })
                .child(more);
            let tabs = tabs.when(!short, |t| t.h_11()).suffix(tools);
            if compact || self.ins.selected_ix.is_none() {
                let status = r.response.as_ref().map(|v| v.status_code);
                let method = list::method_color(&r.request.method, cx);
                let host = r.request.host.as_deref().unwrap_or_default();
                let url = request_url(r);
                let path = without_http_scheme(&url);
                let (host, path) = path
                    .strip_prefix(host)
                    .map_or(("", path), |path| (host, path));
                let origin = if r.metadata.source == proxy::TrafficSource::Tunnel
                    || r.metadata.device_id.is_some()
                {
                    self.t("Device tunnel", "设备隧道")
                } else {
                    self.t("Proxy", "代理")
                };
                let mut metadata = vec![r.metadata.http_version.clone()];
                if r.metadata.tls_enabled {
                    metadata.push(
                        r.metadata
                            .tls_version
                            .clone()
                            .unwrap_or_else(|| "TLS".into()),
                    );
                }
                metadata.push(origin.into());
                let address = format!("{}\n{}", url, metadata.join(" · "));
                let heading = h_flex()
                    .gap(if wide { unit(8.) } else { unit(4.) })
                    .when(compact, |v| {
                        v.child(
                            icon_button(
                                "toggle-details",
                                Glyph::ArrowLeft,
                                self.t("Back to sessions", "返回会话列表"),
                            )
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.ins.replay_cancel = None;
                                if !s.ins.navigation.loading {
                                    s.ins.history_sequence = s.ins.history_sequence.wrapping_add(1);
                                }
                                s.ins.show_details = false;
                                cx.notify();
                            })),
                        )
                    })
                    .child(
                        div()
                            .flex_shrink_0()
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(method)
                            .child(r.request.method.clone()),
                    )
                    .child(
                        h_flex()
                            .id("request-url")
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .child(
                                div()
                                    .flex_shrink_0()
                                    .max_w_full()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(host.to_owned()),
                            )
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(path.to_owned()),
                            )
                            .tooltip(move |w, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(address.clone())
                                    .build(w, cx)
                            }),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(list::status_color(status, cx))
                            .child(status.map_or_else(|| "—".into(), |n| n.to_string())),
                    )
                    .when_some(r.timing.total_duration_ms, |h, ms| {
                        h.child(
                            div()
                                .flex_shrink_0()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(format!("{ms} ms")),
                        )
                    });
                pane = pane.child(heading.h(unit(36.)).px_2().flex_shrink_0());
            }
            if !compact && self.ins.selected_ix.is_some() {
                let url = request_url(r);
                let authority = without_http_scheme(&url)
                    .split(['/', '?', '#'])
                    .next()
                    .unwrap_or_default();
                let origin = self
                    .ins
                    .selected_ix
                    .and_then(|ix| self.ins.rows.get(ix))
                    .map(|row| row.origin(self.locale()))
                    .unwrap_or_default();
                let full = format!("{} {}\n{}", r.request.method, url, origin);
                let expanded = self.ins.target_expanded;
                let label = if expanded {
                    self.t("Collapse target", "收起目标")
                } else {
                    self.t("Show full target", "展开完整目标")
                };
                pane = pane.child(
                    h_flex()
                        .h_7()
                        .flex_shrink_0()
                        .px_3()
                        .gap_2()
                        .text_xs()
                        .child(
                            Button::new("session-target")
                                .ghost()
                                .xsmall()
                                .accessibility_label(format!("{label} · {full}"))
                                .tooltip(full.clone())
                                .toggled(expanded)
                                .icon(ui::icon(if expanded {
                                    Glyph::ChevronDown
                                } else {
                                    Glyph::ChevronRight
                                }))
                                .on_click(cx.listener(|s, _, _, cx| {
                                    s.ins.target_expanded = !s.ins.target_expanded;
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(authority.to_owned()),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .truncate()
                                .text_color(cx.theme().muted_foreground)
                                .child(origin),
                        ),
                );
                if expanded {
                    pane = pane.child(
                        div()
                            .id("session-target-value")
                            .max_h(unit(78.))
                            .overflow_y_scroll()
                            .flex_shrink_0()
                            .px_3()
                            .pb_1()
                            .text_xs()
                            .font_family(cx.theme().mono_font_family.clone())
                            .child(full),
                    );
                }
            }
            pane = pane.child(tabs);
            if r.request.method == "CONNECT"
                && r.metadata.inspection_mode == Some(proxy::InspectionMode::TlsPassthrough)
            {
                let target =
                    AllowlistTarget::from_request(r.request.host.as_deref(), &r.request.uri);
                pane = pane.child(self.passthrough_allowlist_notice(&target, cx));
            }
            if let Some((enabled, result)) = &self.ins.ssl_feedback {
                let message = self.ssl_message(*enabled, result);
                let status = div()
                    .id("ssl-feedback")
                    .role(Role::Status)
                    .aria_label(message)
                    .text_xs()
                    .child(message);
                #[cfg(test)]
                let status = status.test_support();
                pane = pane.child(status);
            }
            if let Some(message) = &self.ins.ssl_error_feedback {
                let status = div()
                    .id("ssl-error-feedback")
                    .role(Role::Status)
                    .aria_label(message.clone())
                    .text_xs()
                    .text_color(cx.theme().warning)
                    .child(message.clone());
                #[cfg(test)]
                let status = status.test_support();
                pane = pane.child(status);
            }
            if self.ins.tab == 3 {
                return pane.child(self.waterfall(r, cx)).into_any_element();
            }
            if self.ins.tab == 6 || self.ins.tab == 7 {
                let tags = self.ins.tab == 6;
                let annotation_field = if tags {
                    annotation_drafts::Field::Tags
                } else {
                    annotation_drafts::Field::Notes
                };
                let draft_status = self.ins.annotation_drafts.status(
                    self.ins.dataset,
                    &self.ins.selected,
                    self.ins.annotation_instance,
                    annotation_field,
                );
                let editor = if tags {
                    Input::new(&self.tags).id("edit-tags").into_any_element()
                } else {
                    Textarea::new(&self.notes)
                        .h(rems(if short { 4. } else { 9. }))
                        .into_any_element()
                };
                return pane
                    .child(editor)
                    .when_some(self.ins.annotation_feedback[annotation_drafts::AnnotationDrafts::field_index(annotation_field)].clone(), |pane, message| {
                        let feedback = div()
                            .id("annotation-feedback")
                            .role(Role::Status)
                            .aria_label(message.clone())
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(message);
                        #[cfg(test)]
                        let feedback = feedback.test_support();
                        pane.child(feedback)
                    })
                    .when_some(draft_status, |pane, (en, zh)| {
                        let message = self.t(en, zh);
                        pane.child(div().id("annotation-save-state").role(Role::Status).text_xs().child(message))
                    })
                    .child(
                        h_flex()
                            .gap_2()
                            .child(button("save", self.t("Save", "保存")).on_click(cx.listener(
                                move |s, _, w, cx| {
                            let b = s.backend.clone();
                            let id = s.ins.selected.clone();
                            let epoch = s.ins.selection_epoch;
                            let dataset = s.ins.dataset;
                            let instance = s.ins.annotation_instance;
                            let field = if tags {
                                annotation_drafts::Field::Tags
                            } else {
                                annotation_drafts::Field::Notes
                            };
                            let text = if tags {
                                s.tags.read(cx).value().to_string()
                            } else {
                                s.notes.read(cx).value().to_string()
                            };
                            if s.ins.annotation_drafts.edit(
                                dataset,
                                &id,
                                instance,
                                field,
                                text.clone(),
                            ).is_err() {
                                s.ins.annotation_feedback[annotation_drafts::AnnotationDrafts::field_index(field)] = Some(s.t(
                                        "Draft limit reached; save or cancel this edit first.",
                                        "草稿空间已满，请先保存或取消当前编辑。",
                                    ).into());
                                cx.notify();
                                return;
                            }
                            let Some(revision) = s.ins.annotation_drafts.begin_save(dataset, &id, instance, field) else {
                                s.ins.annotation_feedback[annotation_drafts::AnnotationDrafts::field_index(field)] = Some(s.t("This field is already saving.", "此字段正在保存。").into());
                                cx.notify();
                                return;
                            };
                            #[cfg(test)]
                            let receipt_pause = s.ins.annotation_receipt_pauses.remove(&(dataset, id.clone(), instance, field));
                            s.ins.annotation_feedback[annotation_drafts::AnnotationDrafts::field_index(field)] = None;
                            let source = s.ins.current_304.clone();
                            let save_id = id.clone();
                            let handle = s.runtime.spawn(async move {
                                let result = if tags {
                                    let values = text
                                        .split(',')
                                        .map(str::trim)
                                        .filter(|value| !value.is_empty())
                                        .map(str::to_owned)
                                        .collect();
                                    commands::traffic::update_traffic_tags_for_generation(
                                        &b.state,
                                        dataset,
                                        save_id.clone(),
                                        values,
                                        instance,
                                    )
                                    .await
                                } else {
                                    commands::traffic::update_traffic_notes_for_generation(
                                        &b.state,
                                        dataset,
                                        save_id.clone(),
                                        text,
                                        instance,
                                    )
                                    .await
                                };
                                let saved = result.is_ok();
                                if saved {
                                    b.notify_traffic_changed();
                                }
                                let snapshot = AnnotationSnapshot::read(&b, dataset, &save_id, instance, source.as_ref(), saved).await;
                                (saved, snapshot)
                            });
                            cx.spawn_in(w, async move |this, cx| {
                                let (saved, snapshot) = match handle.await {
                                    Ok(receipt) => receipt,
                                    Err(_) => {
                                        eprintln!("Annotation save task did not complete");
                                        (false, None)
                                    }
                                };
                                #[cfg(test)]
                                if let Some(pause) = receipt_pause { pause.wait().await; }
                                if let Err(error) = this.update_in(cx, |s, w, cx| {
                                    use annotation_drafts::Finish;
                                    let still_current = s.ins.dataset == dataset && s.ins.selected == id && s.ins.selection_epoch == epoch && s.ins.annotation_instance == instance;
                                    if still_current { s.track_annotation_edit(field, cx); }
                                    // Finish the individual field even when a later write
                                    // has superseded the full record carried by this receipt.
                                    let finish = if saved {
                                        s.ins.annotation_drafts.saved(dataset, &id, instance, field, revision)
                                    } else {
                                        s.ins.annotation_drafts.failed(dataset, &id, instance, field, revision)
                                    };
                                    if still_current && finish != Finish::Stale {
                                        let index = annotation_drafts::AnnotationDrafts::field_index(field);
                                        match finish {
                                            Finish::Clean => s.ins.annotation_feedback[index] = Some(s.t("Saved", "已保存").into()),
                                            Finish::NewerDraft => s.ins.annotation_feedback[index] = None,
                                            Finish::FailedCurrent | Finish::FailedOlder => s.ins.annotation_feedback[index] = Some(s.t(
                                                "Couldn’t save this field. Your draft is still here; retry Save.",
                                                "保存失败，草稿仍保留；可再次点击保存。",
                                            ).into()),
                                            Finish::Stale => {}
                                        }
                                        if let Some(snapshot) = snapshot {
                                            s.adopt_annotation_snapshot(snapshot, w, cx);
                                        }
                                    }
                                    cx.notify();
                                }) {
                                    eprintln!("Window closed while saving session annotation: {error}");
                                }
                                #[cfg(test)]
                                if let Err(error) = this.update_in(cx, |s, _, _| {
                                    s.ins.completed_annotation_receipts.insert((dataset, id.clone(), instance, field));
                                }) {
                                    eprintln!("Window closed while recording test receipt completion: {error}");
                                }
                            }).detach();
                                },
                            )))
                            .child(button("cancel", self.t("Cancel", "取消")).on_click(cx.listener(
                                move |s, _, w, cx| {
                                    let field = if tags {
                                        annotation_drafts::Field::Tags
                                    } else {
                                        annotation_drafts::Field::Notes
                                    };
                                    let id = s.ins.selected.clone();
                                    let dataset = s.ins.dataset;
                                    if !s.ins.annotation_drafts.cancel(dataset, &id, s.ins.annotation_instance, field) {
                                        s.ins.annotation_feedback[annotation_drafts::AnnotationDrafts::field_index(field)] = Some(s.t("Save is already in progress; Cancel cannot undo it.", "保存已提交，取消无法撤回。").into());
                                        cx.notify();
                                        return;
                                    }
                                    let current = s.ins.record.clone();
                                    if let Some(proxy) = current
                                        .as_deref()
                                        .and_then(TrafficRecord::as_proxy)
                                        .filter(|proxy| proxy.id == id)
                                    {
                                        s.restore_annotation_drafts(&id, s.ins.annotation_instance, proxy, w, cx);
                                    }
                                    s.ins.annotation_feedback[annotation_drafts::AnnotationDrafts::field_index(field)] = None;
                                    cx.notify();
                                },
                            )))
                            .child(button(if tags { "annotation-tags-undo" } else { "annotation-notes-undo" }, self.t("Undo", "撤销")).on_click(cx.listener(
                                move |s, _, w, cx| {
                                    let id = s.ins.selected.clone();
                                    let dataset = s.ins.dataset;
                                    let instance = s.ins.annotation_instance;
                                    let field = if tags { annotation_drafts::Field::Tags } else { annotation_drafts::Field::Notes };
                                    if s.ins.annotation_drafts.undo(dataset, &id, instance, field) {
                                        if let Some(text) = s.ins.annotation_drafts.get(dataset, &id, instance, field).map(|draft| draft.text.clone()) {
                                            s.ins.annotation_suppressed = true;
                                            if tags { s.tags.update(cx, |state, cx| state.set_value(text, w, cx)); }
                                            else { s.notes.update(cx, |state, cx| state.set_value(text, w, cx)); }
                                            s.ins.annotation_suppressed = false;
                                        }
                                        s.ins.annotation_feedback[annotation_drafts::AnnotationDrafts::field_index(field)] = None;
                                    }
                                    cx.notify();
                                },
                            ))),
                    )
                    .into_any_element();
            }
            if self.ins.tab == 0 {
                return pane
                    .child(self.overview_view(width, w, cx))
                    .into_any_element();
            }
            if self.ins.tab == 8 {
                return pane
                    .child(self.ssl_view(width, w, details_focus, cx))
                    .into_any_element();
            }
        }
        self.body_view(pane, short, width, w, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::filters::Filters;
    use super::{
        Inspector, Projection, Route, RouteFocus, Row, TrafficRecord, hot_summary, project,
    };

    #[test]
    fn detail_header_uses_neutral_proxy_origin_without_native_failure_evidence() {
        let row = Row {
            protocol: "HTTPS".into(),
            ..Default::default()
        };
        assert_eq!(row.origin(super::Locale::En), "🔒 HTTPS · Proxy");

        let native_failure = Row {
            connection_stage: qianlier::model::status::ConnectionStage::ConnectClientTlsFailed,
            protocol: "HTTPS".into(),
            ..Default::default()
        };
        assert_eq!(
            native_failure.origin(super::Locale::En),
            "🔒 HTTPS · Local proxy"
        );
    }

    fn records() -> Vec<Row> {
        proxy::mock::create_mock_traffic_records()
            .into_iter()
            .map(|r| hot_summary(&TrafficRecord::Proxy(Box::new(r)), false).unwrap())
            .collect()
    }
    #[test]
    fn har_scope_snapshot_includes_hidden_proxy_rows_once_before_tree_and_cap() {
        use std::{collections::HashSet, sync::Arc};

        let sample = records().remove(0);
        let make = |id: &str, title: &str| Row {
            id: id.into(),
            title: title.into(),
            ..sample.clone()
        };
        let rows = vec![
            make("A", "hidden favorite"),
            make("B", "matches"),
            make("C", "matches"),
            Row {
                id: "capture-only".into(),
                record_type: "Capture".into(),
                title: "matches".into(),
                ..sample.clone()
            },
        ];
        let mut filters = Filters::default();
        filters.favorites = Arc::new(HashSet::from(["A".to_owned()]));
        let projected = project(
            rows,
            false,
            "matches".into(),
            true,
            Default::default(),
            &filters,
            None,
        );

        assert_eq!(projected.export_ids, ["B", "C"]);
        assert_eq!(projected.all_export_ids, ["A", "B", "C"]);
        assert_eq!(projected.hidden_count, 1);
        assert_eq!(projected.hidden_favorites, 1);
    }
    #[test]
    fn capture_projection_keeps_proxy_export_snapshot_separate_from_capture_matches() {
        let sample = records().remove(0);
        let projected = project(
            vec![
                Row {
                    id: "proxy-session".into(),
                    ..sample
                },
                Row {
                    id: "packet".into(),
                    record_type: "Capture".into(),
                    capture: Some(super::Endpoints {
                        timestamp: 0,
                        source: String::new(),
                        destination: String::new(),
                    }),
                    ..Default::default()
                },
            ],
            true,
            String::new(),
            false,
            Default::default(),
            &Filters::default(),
            None,
        );
        assert!(projected.export_ids.is_empty());
        assert_eq!(projected.all_export_ids, ["proxy-session"]);
        assert_eq!(projected.rows.len(), 1);
        assert_eq!(projected.rows[0].id, "packet");
    }
    #[test]
    fn packet_counts_ignore_proxy_and_apply_query_before_display_limit() {
        let mut rows = records();
        rows.extend((0..5006).map(|ix| {
            Row {
                title: if ix == 0 { "hidden" } else { "visible" }.into(),
                protocol: match ix {
                    0 | 1 => "TLS",
                    2 => "TLSv13",
                    3 => "HTTPS",
                    5005 => "QUIC",
                    _ => "UDP",
                }
                .into(),
                capture: Some(super::Endpoints {
                    timestamp: 0,
                    source: String::new(),
                    destination: String::new(),
                }),
                ..Default::default()
            }
        }));
        let result = project(
            rows,
            true,
            "visible".into(),
            false,
            Default::default(),
            &Default::default(),
            None,
        );
        assert_eq!(
            (result.matched, result.secure_packets, result.rows.len()),
            (5005, 4, 5000)
        );
        let mut state = Inspector::default();
        state.apply_rows(0, result, None);
        state.reset();
        assert_eq!((state.matched, state.secure_packets), (0, 0));
    }
    #[test]
    fn protocol_is_searchable_independently_of_method_and_url() {
        let mut row = records().remove(0);
        row.method = Some("GET".into());
        row.url = Some("/relative".into());
        row.protocol = "HTTPS".into();
        row.host = Some("example.test".into());
        row.title = "example.test".into();
        assert_eq!(
            project(
                vec![row],
                false,
                "https".into(),
                false,
                Default::default(),
                &Default::default(),
                None,
            )
            .matched,
            1
        );
    }
    #[test]
    fn counts_before_cap_and_cold_origin_matches_hot() {
        let samples = proxy::mock::create_mock_traffic_records();
        for mut sample in samples {
            sample.metadata.replay_of = Some("thread-root".into());
            let record = TrafficRecord::Proxy(Box::new(sample));
            let hot = hot_summary(&record, false).unwrap();
            let cold = super::cold_summary(&super::TrafficListRecord::from_record(&record));
            assert_eq!(
                hot.origin(crate::Locale::En),
                cold.origin(crate::Locale::En)
            );
            assert_eq!(hot.protocol_label(), cold.protocol_label());
            assert_eq!(hot.replay_of.as_deref(), Some("thread-root"));
            assert_eq!(cold.replay_of, hot.replay_of);
        }
        let mut row = records().remove(0);
        row.host = Some("many.test".into());
        let rows = (0..5001)
            .map(|i| Row {
                id: i.to_string(),
                ..row.clone()
            })
            .collect();
        let projected = project(
            rows,
            false,
            String::new(),
            true,
            super::tree::Tree {
                folded: [(super::tree::GroupKey::Host("many.test".into()), 0)].into(),
                ..Default::default()
            },
            &Default::default(),
            None,
        );
        assert_eq!(projected.matched, 5001);
        assert_eq!(projected.rows.len(), 1);
    }
    #[test]
    fn a_b_a_uses_generation_even_when_id_matches() {
        let mut state = Inspector::default();
        let first = state.begin_detail("a".into());
        let middle = state.begin_detail("b".into());
        let last = state.begin_detail("a".into());
        assert!(!state.accepts_detail("a", first));
        assert!(!state.accepts_detail("b", middle));
        assert!(state.accepts_detail("a", last));
    }
    #[test]
    fn route_context_is_discarded_when_dataset_generation_changes() {
        let mut state = Inspector::proxy();
        state.dataset = 7;
        state.selected = "route-return-source".into();
        state.save_route_context(Route::Proxy, "route query".into(), RouteFocus::Route);

        assert!(state.activate_route_context(Route::Proxy, 8).is_none());
        assert!(state.route_contexts[0].is_none());
    }

    #[test]
    fn pending_route_context_keeps_identity_across_a_fast_switch() {
        let mut state = Inspector::proxy();
        state.dataset = 7;
        state.selected = "route-return-source".into();
        state.save_route_context(Route::Proxy, "before".into(), RouteFocus::Route);
        assert_eq!(
            state.activate_route_context(Route::Proxy, 7).as_deref(),
            Some("before")
        );

        state.selected.clear();
        state.save_route_context(Route::Proxy, "after".into(), RouteFocus::Query);

        let context = state.route_contexts[0].as_ref().expect("saved context");
        assert_eq!(context.selected, "route-return-source");
        assert_eq!(context.query, "after");
        assert_eq!(context.focus, RouteFocus::Query);
    }
    #[test]
    fn clear_rejects_pending_rows_detail_and_body() {
        let mut state = Inspector::default();
        let before = state.revision;
        let request = state.begin_detail("a".into());
        state.lines.push("sensitive".into());
        state.reset();
        state.apply_rows(
            before,
            Projection {
                rows: records(),
                ..Default::default()
            },
            None,
        );
        assert!(state.rows.is_empty() && state.selected.is_empty() && state.lines.is_empty());
        assert!(!state.accepts_detail("a", request));
        assert_ne!(state.request, request);
    }
    #[test]
    fn search_hides_but_eviction_invalidates() {
        let rows = records();
        let id = rows[0].id.clone();
        let mut state = Inspector::default();
        let pending = state.begin_detail(id.clone());
        let hidden = project(
            rows,
            false,
            "nonexistent-query-123456789".into(),
            false,
            Default::default(),
            &Default::default(),
            None,
        );
        assert!(hidden.rows.is_empty());
        state.apply_rows(state.revision, hidden, None);
        assert!(state.accepts_detail(&id, pending));
        state.apply_rows(state.revision, Projection::default(), Some(id.clone()));
        assert!(!state.accepts_detail(&id, pending));
        assert!(state.selected.is_empty());
    }

    #[test]
    fn allowlist_targets_normalize_and_classify_session_hosts() {
        use super::{AllowlistTarget, host_from_uri};
        use qianlier::settings::DaoSettings;
        assert_eq!(
            AllowlistTarget::from_request(Some("Example.COM.:443"), "https://Example.COM.:443/"),
            AllowlistTarget::Host("example.com".into())
        );
        assert_eq!(
            AllowlistTarget::from_request(Some("[2001:DB8::1]:443"), "https://[2001:DB8::1]:443/"),
            AllowlistTarget::Ipv6Literal("2001:db8::1".into())
        );
        assert_eq!(
            AllowlistTarget::from_request(Some("::1"), "https://[::1]:443/"),
            AllowlistTarget::Ipv6Literal("::1".into())
        );
        assert_eq!(
            AllowlistTarget::from_request(Some("127.0.0.1:8443"), "https://127.0.0.1:8443/"),
            AllowlistTarget::Host("127.0.0.1".into())
        );
        assert_eq!(
            AllowlistTarget::from_request(None, "https://Example.COM.:443/path?q=1"),
            AllowlistTarget::Host("example.com".into())
        );
        assert_eq!(
            AllowlistTarget::from_request(Some("bad host"), "https://Fallback.Example:443/"),
            AllowlistTarget::Host("fallback.example".into())
        );
        assert_eq!(
            AllowlistTarget::from_request(Some("bad host"), "not a url"),
            AllowlistTarget::Invalid
        );
        assert_eq!(
            AllowlistTarget::from_request(None, ""),
            AllowlistTarget::Invalid
        );
        assert_eq!(
            AllowlistTarget::from_host("*.example.com"),
            AllowlistTarget::Invalid
        );
        assert_eq!(
            host_from_uri("https://user@example.com:443/x"),
            Some("example.com:443")
        );
        assert_eq!(
            AllowlistTarget::from_request(None, "https://user@Example.COM.:443/x"),
            AllowlistTarget::Host("example.com".into())
        );
        let mut settings = DaoSettings::default();
        let listed = AllowlistTarget::Host("example.com".into());
        assert!(!listed.listed(&settings));
        settings.ssl_proxying_hosts = vec!["example.com".into()];
        assert!(listed.listed(&settings));
        assert!(!AllowlistTarget::Ipv6Literal("2001:db8::1".into()).listed(&settings));
        assert!(
            AllowlistTarget::Ipv6Literal("2001:db8::1".into())
                .reason(super::Locale::ZhCn)
                .is_some()
        );
        assert!(AllowlistTarget::Invalid.reason(super::Locale::En).is_some());
        assert!(listed.reason(super::Locale::ZhCn).is_none());
    }
}
#[cfg(test)]
mod interactions {
    use super::{DetailLoadGate, Inspector, RouteDrafts, RouteFocus, TrafficRecord, Workspace};
    use crate::{DesktopCommand, Route, WorkspaceEvent, mount};
    use gpui_kit::{
        AnyWindowHandle, AppContext, Bounds, ElementId, Entity, Focusable, SharedString,
        TestAppContext, Window,
        component::{Root, WindowExt},
        point, px, size,
        test::TestWindowExt,
    };
    use qianlier::{
        Backend,
        model::traffic::RawTraffic,
        settings::{DaoSettings, NetworkMode},
    };
    use std::{
        cell::RefCell,
        rc::Rc,
        sync::Arc,
        time::{Duration, Instant},
    };

    mod body_ui;
    mod network_ui;
    mod overview_ui;
    mod replay_ui;
    mod tree_ui;

    struct Harness {
        owner: Arc<Backend>,
        window: AnyWindowHandle,
        view: Entity<Workspace>,
        events: Rc<RefCell<Vec<WorkspaceEvent>>>,
        runtime: tokio::runtime::Runtime,
    }
    impl Harness {
        fn new(cx: &mut TestAppContext) -> Self {
            Self::sized(cx, 1220., 790.)
        }
        fn sized(cx: &mut TestAppContext, width: f32, height: f32) -> Self {
            Self::sized_with_memory_gateway(cx, width, height, false)
        }
        fn sized_with_memory_gateway(
            cx: &mut TestAppContext,
            width: f32,
            height: f32,
            memory_gateway: bool,
        ) -> Self {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let owner = runtime.block_on(async {
                Arc::new(if memory_gateway {
                    Backend::for_ui_tests_with_loopback_proxy_and_memory_gateway(
                        qianlier::TestDeviceDataDir::create().unwrap(),
                        qianlier::TestGatewayIo::default(),
                    )
                } else {
                    Backend::for_ui_tests()
                })
            });
            cx.update(gpui_kit::init);
            let mut view = None;
            let events = Rc::new(RefCell::new(vec![]));
            let received = events.clone();
            let window = cx
                .open_window(size(px(width), px(height)), |w, cx| {
                    let workspace = mount(
                        owner.clone(),
                        runtime.handle().clone(),
                        DaoSettings::default(),
                        w,
                        cx,
                    );
                    cx.subscribe(&workspace, move |_, _, e: &WorkspaceEvent, _| {
                        received.borrow_mut().push(e.clone())
                    })
                    .detach();
                    view = Some(workspace.clone());
                    Root::new(workspace, w, cx)
                })
                .into();
            let harness = Self {
                owner,
                window,
                view: view.unwrap(),
                events,
                runtime,
            };
            harness.wait(cx, |s| s.subscriptions.len() == 2);
            harness
        }
        fn second_window(cx: &mut TestAppContext, first: &Self) -> Self {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let owner = first.owner.clone();
            let events = Rc::new(RefCell::new(vec![]));
            let received = events.clone();
            let mut view = None;
            let window = cx
                .open_window(size(px(1220.), px(790.)), |w, cx| {
                    let workspace = mount(
                        owner.clone(),
                        runtime.handle().clone(),
                        DaoSettings::default(),
                        w,
                        cx,
                    );
                    cx.subscribe(&workspace, move |_, _, e: &WorkspaceEvent, _| {
                        received.borrow_mut().push(e.clone())
                    })
                    .detach();
                    view = Some(workspace.clone());
                    Root::new(workspace, w, cx)
                })
                .into();
            let harness = Self {
                owner,
                window,
                view: view.unwrap(),
                events,
                runtime,
            };
            harness.wait(cx, |s| s.subscriptions.len() == 2);
            harness
        }

        fn click(&self, cx: &mut TestAppContext, id: impl Into<SharedString>) {
            cx.update_window(self.window, |_, w, cx| {
                w.render_frame(cx);
                w.click(id.into(), cx);
            })
            .unwrap();
            cx.run_until_parked();
        }
        fn choose(&self, cx: &mut TestAppContext, trigger: &'static str, label: &str) {
            cx.update_window(self.window, |_, w, cx| {
                w.render_frame(cx);
                crate::ui_tests::choose_menu_item(w, cx, trigger, label);
            })
            .unwrap();
            cx.run_until_parked();
        }
        fn dispatch(&self, cx: &mut TestAppContext, cmd: DesktopCommand) {
            cx.update_window(self.window, |_, w, cx| {
                self.view.update(cx, |s, cx| s.dispatch(cmd, w, cx));
            })
            .unwrap();
        }
        fn defer_next_detail(
            &self,
            cx: &mut TestAppContext,
        ) -> (
            tokio::sync::oneshot::Receiver<String>,
            tokio::sync::oneshot::Sender<()>,
        ) {
            let (started, started_rx) = tokio::sync::oneshot::channel();
            let (release, release_rx) = tokio::sync::oneshot::channel();
            cx.update(|cx| {
                self.view.update(cx, |s, _| {
                    s.ins.detail_load_gate = Some(DetailLoadGate {
                        started,
                        release: release_rx,
                    });
                });
            });
            (started_rx, release)
        }
        fn wait_for_detail_gate(
            &self,
            cx: &mut TestAppContext,
            mut started: tokio::sync::oneshot::Receiver<String>,
        ) -> String {
            let deadline = Instant::now() + Duration::from_secs(8);
            loop {
                self.runtime.block_on(tokio::task::yield_now());
                cx.run_until_parked();
                match started.try_recv() {
                    Ok(id) => return id,
                    Err(tokio::sync::oneshot::error::TryRecvError::Closed) => {
                        panic!("detail load gate closed before the request started")
                    }
                    Err(tokio::sync::oneshot::error::TryRecvError::Empty) => {}
                }
                assert!(
                    Instant::now() <= deadline,
                    "timed out waiting for the detail load gate"
                );
            }
        }
        fn wait(&self, cx: &mut TestAppContext, ready: impl Fn(&Workspace) -> bool) {
            // Drive both runtimes on GPUI’s deterministic test thread.
            let deadline = Instant::now() + Duration::from_secs(8);
            loop {
                self.runtime.block_on(tokio::task::yield_now());
                cx.run_until_parked();
                if cx.update(|cx| ready(self.view.read(cx))) {
                    return;
                }
                if Instant::now() > deadline {
                    cx.update(|cx| {
                        let s = self.view.read(cx);
                        panic!(
                            "timed out: route={:?}, rows={}, selection={}, tab={}, lines={}, request={}, dataset={}, detail={:?}, callbacks={:?}, events={:?}",
                            s.route,
                            s.ins.rows.len(),
                            s.ins.selected,
                            s.ins.tab,
                            s.ins.lines.len(),
                            s.ins.request,
                            s.ins.dataset,
                            s.ins.record.as_deref().and_then(qianlier::model::traffic::record_id),
                            s.ins.detail_callback_observations,
                            self.events.borrow()
                        );
                    });
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }
    fn packet(value: u8) -> TrafficRecord {
        TrafficRecord::Capture(RawTraffic {
            timestamp: 42,
            source: "local".into(),
            destination: "example.test".into(),
            protocol: "UDP".into(),
            raw_bytes: vec![value],
            size: 1,
            captured_length: 1,
            metadata: Default::default(),
            truncated: false,
            layers: vec![],
        })
    }
    #[gpui_kit::test]
    fn failed_clear_before_command_preserves_dirty_notes_and_tags(cx: &mut TestAppContext) {
        let app = Harness::new(cx);
        let id = "clear-dirty-annotations".to_owned();
        let mut record = proxy::mock::create_mock_traffic_records().remove(0);
        record.id = id.clone();
        record.metadata.notes = Some("stored note".into());
        record.metadata.tags = vec!["stored tag".into()];
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(record)));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.iter().any(|row| row.id == id));
        app.click(cx, id.clone());
        app.wait(cx, |s| s.ins.selected == id && s.ins.record.is_some());
        app.choose(cx, "request-more", "备注");
        app.wait(cx, |s| s.ins.tab == 7);
        cx.update_window(app.window, |_, w, cx| {
            let focus = app.view.read(cx).notes.focus_handle(cx);
            w.focus(&focus, cx);
            w.press("secondary-a", cx);
            w.input("dirty note", cx);
        })
        .unwrap();
        app.choose(cx, "request-more", "标签");
        app.wait(cx, |s| s.ins.tab == 6);
        cx.update_window(app.window, |_, w, cx| {
            let focus = app.view.read(cx).tags.focus_handle(cx);
            w.focus(&focus, cx);
            w.press("secondary-a", cx);
            w.input("dirty tag", cx);
        })
        .unwrap();
        let dataset = cx.update(|cx| app.view.read(cx).ins.dataset);
        app.view
            .update(cx, |s, _| s.ins.fail_clear_before_command_once = true);
        app.click(cx, "clear");
        app.click(cx, "confirm-clear");
        app.wait(cx, |s| !s.ins.clearing);
        assert!(!app.events.borrow().contains(&WorkspaceEvent::Cleared));
        let stored = app
            .owner
            .state
            .traffic_store
            .blocking_lock()
            .get_by_id(&id)
            .and_then(|r| {
                r.as_proxy()
                    .map(|p| (p.metadata.notes.clone(), p.metadata.tags.clone()))
            });
        assert_eq!(
            stored,
            Some((Some("stored note".into()), vec!["stored tag".into()]))
        );
        cx.update(|cx| {
            let view = app.view.read(cx);
            assert_eq!(view.ins.selected, id);
            assert_eq!(view.ins.dataset, dataset);
            assert_eq!(view.notes.read(cx).value(), "dirty note");
            assert_eq!(view.tags.read(cx).value(), "dirty tag");
        });
    }

    #[cfg(unix)]
    #[gpui_kit::test]
    fn failed_snapshot_clear_through_ui_preserves_drafts_then_retries(cx: &mut TestAppContext) {
        let app = Harness::new(cx);
        let fixture_root =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/clear-restart");
        std::fs::create_dir_all(&fixture_root).expect("create owned UI test fixture root");
        let fixture = tempfile::tempdir_in(&fixture_root).expect("create isolated UI storage");
        let id = "clear-disk-failure-dirty-annotations".to_owned();
        let mut record = proxy::mock::create_mock_traffic_records().remove(0);
        record.id = id.clone();
        record.metadata.notes = Some("stored note".into());
        record.metadata.tags = vec!["stored tag".into()];
        let instance = proxy::TrafficStorage::new_record_instance().expect("record identity");
        {
            let mut store = app.owner.state.traffic_store.blocking_lock();
            *store = qianlier::model::traffic::TrafficStore::new_in(fixture.path(), true, false);
            let epoch = store.publication_epoch();
            store.add_publication(qianlier::model::traffic::TrafficPublication::tracked(
                TrafficRecord::Proxy(Box::new(record)),
                Some(instance),
                &epoch,
            ));
        }
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.iter().any(|row| row.id == id));
        app.click(cx, id.clone());
        app.wait(cx, |s| s.ins.selected == id && s.ins.record.is_some());
        app.choose(cx, "request-more", "备注");
        cx.update_window(app.window, |_, w, cx| {
            let focus = app.view.read(cx).notes.focus_handle(cx);
            w.focus(&focus, cx);
            w.press("secondary-a", cx);
            w.input("dirty note", cx);
        })
        .unwrap();
        app.choose(cx, "request-more", "标签");
        cx.update_window(app.window, |_, w, cx| {
            let focus = app.view.read(cx).tags.focus_handle(cx);
            w.focus(&focus, cx);
            w.press("secondary-a", cx);
            w.input("dirty tag", cx);
        })
        .unwrap();
        let dataset = cx.update(|cx| app.view.read(cx).ins.dataset);

        let snapshot = fixture.path().join("session_store.json");
        let saved_snapshot = fixture.path().join("preserved_session_store.json");
        assert!(snapshot.is_file(), "seed publication writes real snapshot");
        std::fs::rename(&snapshot, &saved_snapshot).expect("save isolated snapshot");
        std::fs::create_dir(&snapshot).expect("make snapshot replacement fail by path type");
        app.click(cx, "clear");
        app.click(cx, "confirm-clear");
        app.wait(cx, |s| !s.ins.clearing);
        assert!(!app.events.borrow().contains(&WorkspaceEvent::Cleared));
        assert!(app.events.borrow().iter().any(|event| {
            matches!(event, WorkspaceEvent::Notice(message) if message.contains("clear session snapshot"))
        }));
        cx.update_window(app.window, |_, w, cx| {
            assert!(!w.notifications(cx).is_empty());
        })
        .unwrap();
        {
            let store = app.owner.state.traffic_store.blocking_lock();
            assert_eq!(store.proxy_instance(&id), Some(instance));
            assert!(store.contains_proxy(&id));
            assert_eq!(store.generation(), 0);
        }
        cx.update(|cx| {
            let view = app.view.read(cx);
            assert_eq!(view.ins.selected, id);
            assert_eq!(view.ins.dataset, dataset);
            assert_eq!(view.notes.read(cx).value(), "dirty note");
            assert_eq!(view.tags.read(cx).value(), "dirty tag");
        });

        std::fs::remove_dir(&snapshot).expect("remove synthetic replacement directory");
        std::fs::rename(&saved_snapshot, &snapshot).expect("restore owned snapshot for retry");
        app.click(cx, "clear");
        app.click(cx, "confirm-clear");
        app.wait(cx, |s| !s.ins.clearing && s.ins.selected.is_empty());
        assert_eq!(
            app.events
                .borrow()
                .iter()
                .filter(|event| matches!(event, WorkspaceEvent::Cleared))
                .count(),
            1
        );
        cx.update(|cx| {
            let view = app.view.read(cx);
            assert!(view.ins.selected.is_empty());
            assert!(view.notes.read(cx).value().is_empty());
            assert!(view.tags.read(cx).value().is_empty());
        });
        {
            let store = app.owner.state.traffic_store.blocking_lock();
            assert_eq!(store.proxy_instance(&id), None);
            assert!(store.generation() > 0);
        }
        assert!(
            qianlier::model::traffic::TrafficStore::new_in(fixture.path(), true, false)
                .list_records()
                .is_empty()
        );
    }

    #[gpui_kit::test]
    fn clear_requires_new_confirmation_for_hidden_packets_even_after_acceptance(
        cx: &mut TestAppContext,
    ) {
        use qianlier::model::traffic::ClearFailureKind;
        let app = Harness::new(cx);
        let storage = Arc::new(
            app.runtime
                .block_on(proxy::TrafficStorage::memory_for_tests(8)),
        );
        app.owner
            .state
            .service
            .blocking_lock()
            .set_proxy_storage_for_tests(Some(storage.clone()));
        let mut record = proxy::mock::create_mock_traffic_records().remove(0);
        record.id = "clear-scope".into();
        let id = record.id.clone();
        let store = &app.owner.state.traffic_store;
        store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(record)));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.iter().any(|row| row.id == id));
        app.click(cx, id.clone());
        app.wait(cx, |s| s.ins.record.is_some());
        app.choose(cx, "request-more", "备注");
        cx.update_window(app.window, |_, w, cx| {
            let focus = app.view.read(cx).notes.focus_handle(cx);
            w.focus(&focus, cx);
            w.press("secondary-a", cx);
            w.input("scope draft", cx);
        })
        .unwrap();
        let revision = *app.owner.revision.borrow();
        let epoch = store.blocking_lock().publication_epoch().capture();
        for after_accept in [false, true] {
            app.click(cx, "clear");
            let gate = app.runtime.block_on(storage.lock_dataset());
            if after_accept {
                app.click(cx, "confirm-clear");
                app.runtime.block_on(tokio::task::yield_now());
                cx.update(|cx| assert!(app.view.read(cx).ins.clearing));
            }
            // A hidden Capture packet is part of the shared operation on Proxy.
            store
                .blocking_lock()
                .add_traffic_record(packet(u8::from(after_accept)));
            let changed = store.blocking_lock().clear_scope();
            if !after_accept {
                app.click(cx, "confirm-clear");
            }
            drop(gate);
            app.wait(cx, |s| {
                !s.ins.clearing && s.ins.store_revision == changed.change_revision()
            });
            assert_eq!(store.blocking_lock().clear_scope(), changed);
            assert_eq!(store.blocking_lock().publication_epoch().capture(), epoch);
            assert_eq!(*app.owner.revision.borrow(), revision);
            assert!(!app.events.borrow().contains(&WorkspaceEvent::Cleared));
            cx.update(|cx| {
                let view = app.view.read(cx);
                assert!(view.ins.confirm_clear.is_none());
                assert_eq!(view.ins.selected, id);
                assert_eq!(view.notes.read(cx).value(), "scope draft");
            });
        }
        assert_eq!(
            app.events
                .borrow()
                .iter()
                .filter(|e| matches!(e,
            WorkspaceEvent::ClearFinished(Err(f)) if f.kind() == ClearFailureKind::ScopeChanged))
                .count(),
            2
        );
        assert_eq!(store.blocking_lock().len(), 3);
        app.click(cx, "clear");
        app.click(cx, "confirm-clear");
        app.wait(cx, |s| !s.ins.clearing && s.ins.selected.is_empty());
        assert!(store.blocking_lock().is_empty());
        assert_eq!(*app.owner.revision.borrow(), revision + 1);
    }

    #[gpui_kit::test]
    fn clear_notice_retry_requires_same_scope_then_fresh_confirmation(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let app = Harness::new(cx);
        let store = &app.owner.state.traffic_store;
        let mut seed = proxy::mock::create_mock_traffic_records().remove(0);
        seed.id = "private-traffic-marker".into();
        {
            let mut store = store.blocking_lock();
            *store = qianlier::model::traffic::TrafficStore::new_in(dir.path(), true, false);
            store.add_traffic_record(TrafficRecord::Proxy(Box::new(seed.clone())));
        }
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.len() == 1);
        let snapshot = dir.path().join("session_store.json");
        std::fs::remove_file(&snapshot).unwrap();
        std::fs::create_dir(&snapshot).unwrap();
        app.click(cx, "clear");
        app.click(cx, "confirm-clear");
        app.wait(cx, |s| {
            !s.ins.clearing && s.notifications.clear_entry_for_test().is_some()
        });
        let (id, resolved) = cx.update(|cx| {
            app.view
                .read(cx)
                .notifications
                .clear_entry_for_test()
                .unwrap()
        });
        assert!(!resolved);
        std::fs::remove_dir(snapshot).unwrap();
        app.click(cx, "notifications");
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            w.click(("clear-copy-diagnostic", id), cx);
            w.render_frame(cx);
            w.click(("clear-retry", id), cx);
        })
        .unwrap();
        cx.run_until_parked();
        let diagnostic = cx.read_from_clipboard().unwrap().text().unwrap();
        assert!(diagnostic.contains("code=CL04"));
        for forbidden in [
            "private-traffic-marker",
            "session_store",
            "/",
            "http",
            "password",
        ] {
            assert!(!diagnostic.contains(forbidden));
        }
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert!(app.view.read(cx).menu_focus.cancel.is_focused(w));
        })
        .unwrap();
        assert_eq!(store.blocking_lock().len(), 1);
        app.click(cx, "cancel-clear");
        assert_eq!(store.blocking_lock().len(), 1);
        seed.id = "new-arrival".into();
        store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(seed)));
        app.click(cx, "notifications");
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.try_find(("clear-retry", id)).is_none());
        })
        .unwrap();
        app.click(cx, "notifications-close");
        assert_eq!(store.blocking_lock().len(), 2);
        app.click(cx, "clear");
        app.click(cx, "confirm-clear");
        app.wait(cx, |s| {
            !s.ins.clearing && s.notifications.clear_entry_for_test() == Some((id, true))
        });
        assert!(store.blocking_lock().is_empty());
    }

    #[cfg(unix)]
    #[gpui_kit::test]
    fn muted_manual_copy_can_be_located_after_fresh_clear_without_leaking_diagnostics(
        cx: &mut TestAppContext,
    ) {
        use qianlier::model::traffic::{ClearFailureKind, TrafficStore};
        let directory = tempfile::tempdir().unwrap();
        let app = Harness::new(cx);
        let mut active = proxy::mock::create_mock_traffic_records().remove(0);
        active.id = "sensitive-original".into();
        let mut cold = active.clone();
        cold.id = "spilled-before-clear".into();
        let store = &app.owner.state.traffic_store;
        {
            let mut store = store.blocking_lock();
            *store = TrafficStore::new_in(directory.path(), true, true);
            store.ui_test_seed_cold(&cold).unwrap();
            store.add_traffic_record(TrafficRecord::Proxy(Box::new(active.clone())));
            store.ui_test_double_failure(true).unwrap();
        }
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.len() == 2);
        app.click(cx, "clear");
        app.click(cx, "confirm-clear");
        app.wait(cx, |s| {
            !s.ins.clearing && s.notifications.clear_entry_for_test().is_some()
        });
        let ticket = app
            .events
            .borrow()
            .iter()
            .find_map(|event| match event {
                WorkspaceEvent::ClearFinished(Err(failure))
                    if failure.kind() == ClearFailureKind::SpillRestoreFailed =>
                {
                    failure.recovery_ticket()
                }
                _ => None,
            })
            .unwrap();
        let path = store
            .blocking_lock()
            .recovery_location(ticket)
            .unwrap()
            .to_owned();
        let data = std::fs::read(&path).unwrap();
        assert!(String::from_utf8_lossy(&data).contains(&active.id));
        let id = cx.update(|cx| {
            app.view
                .read(cx)
                .notifications
                .clear_entry_for_test()
                .unwrap()
                .0
        });
        app.click(cx, "notifications");
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.try_find(("clear-retry", id)).is_none());
            w.click(("clear-copy-diagnostic", id), cx);
            w.render_frame(cx);
            w.click(("clear-dismiss", id), cx);
        })
        .unwrap();
        cx.run_until_parked();
        let diagnostic = cx.read_from_clipboard().unwrap().text().unwrap();
        assert!(diagnostic.contains("code=CL07"));
        for forbidden in [
            "sensitive-original",
            "spilled-before-clear",
            "/",
            "http",
            "injected",
            "session_store",
        ] {
            assert!(!diagnostic.contains(forbidden));
        }
        app.click(cx, "notifications-close");
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.try_find("clear-notice-details").is_none());
            assert_eq!(
                app.view.read(cx).notifications.clear_entry_for_test(),
                Some((id, false))
            );
        })
        .unwrap();
        {
            let mut store = store.blocking_lock();
            store.ui_test_double_failure(false).unwrap();
            active.id = "new-activity".into();
            store.add_traffic_record(TrafficRecord::Proxy(Box::new(active)));
        }
        app.click(cx, "clear");
        cx.update(|cx| {
            let scope = app.view.read(cx).ins.confirm_clear.as_ref().unwrap().scope;
            assert!(scope.recovery_pending());
            assert_eq!(scope.record_count(), 3);
        });
        app.click(cx, "confirm-clear");
        app.wait(cx, |s| !s.ins.clearing && s.ins.dataset == 1);
        assert_eq!(std::fs::read(&path).unwrap(), data);
        assert_eq!(
            store.blocking_lock().recovery_location(ticket),
            Some(path.as_path())
        );
        assert!(!cx.has_pending_prompt());
        app.click(cx, "notifications");
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(
                app.view.read(cx).notifications.clear_entry_for_test(),
                Some((id, false))
            );
            assert!(w.try_find(("clear-retry", id)).is_none());
            w.click(("clear-locate", id), cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert!(cx.has_pending_prompt());
        let (_, detail) = cx.pending_prompt().unwrap();
        assert_eq!(detail.lines().last(), path.to_str());
        assert!(detail.contains("另行安全保全"));
        cx.simulate_prompt_answer("关闭");
        cx.run_until_parked();
        assert_eq!(
            cx.read_from_clipboard().unwrap().text().unwrap(),
            diagnostic
        );
        assert_eq!(std::fs::read(path).unwrap(), data);
        body_ui::assert_ui_isolated(&app.owner);
    }

    #[cfg(unix)]
    #[gpui_kit::test]
    fn clear_history_bounds_repeated_copies_and_locates_each_original_after_mute(
        cx: &mut TestAppContext,
    ) {
        use qianlier::model::traffic::{ClearFailureKind, TrafficStore};
        let dir = tempfile::tempdir().unwrap();
        let app = Harness::new(cx);
        let mut store = TrafficStore::new_in(dir.path(), true, true);
        let mut hot = proxy::mock::create_mock_traffic_records().remove(0);
        let mut cold = hot.clone();
        let mut copies = Vec::new();
        let mut stages = None;
        app.click(cx, "notifications");
        cx.update_window(app.window, |_, w, cx| {
            app.view.update(cx, |s, cx| {
                for index in 0..33 {
                    hot.id = format!("private-{index}");
                    cold.id = format!("cold-{index}");
                    store.add_traffic_record(TrafficRecord::Proxy(Box::new(hot.clone())));
                    store.ui_test_seed_cold(&cold).unwrap();
                    store.ui_test_double_failure(true).unwrap();
                    let scope = store.clear_scope();
                    let failed = store.clear();
                    store.ui_test_double_failure(false).unwrap();
                    let error = failed.as_ref().unwrap_err();
                    assert_eq!(error.kind(), ClearFailureKind::SpillRestoreFailed);
                    let original = error.recovery_ticket().unwrap();
                    s.record_clear_result(scope, &failed, w, cx);
                    let manual = s.notifications.clear_entry_for_test().unwrap().0;
                    assert!(s.notifications.entry_len() <= 32);

                    if index == 32 {
                        for n in 0..40 {
                            let issue =
                                crate::Issue::new(crate::Fault::Event, format!("event {n}"));
                            if n % 2 == 0 {
                                s.record_issue(issue, true, w, cx);
                            } else {
                                assert!(s.record_proxy_notice(
                                    issue.proxy_notice(crate::ProxyNoticeKey::new(
                                        &format!("host{n}.test"),
                                        "127.0.0.1",
                                        "UnknownCA"
                                    )),
                                    w,
                                    cx
                                ));
                            }
                            assert!(s.notifications.entry_len() <= 32);
                        }
                    }
                    let scope = store.clear_scope();
                    store.fail_clear_recovery_cleanup_once();
                    let committed = store.clear();
                    let ticket = committed.as_ref().unwrap().recovery_ticket().unwrap();
                    let path = store.recovery_location(ticket).unwrap().to_owned();
                    assert_ne!(ticket, original);
                    assert!(copies.iter().all(|(old, _)| *old != ticket));
                    copies.push((ticket, path));
                    s.record_clear_result(scope, &committed, w, cx);
                    let residual = s.notifications.clear_entry_for_test().unwrap().0;
                    assert_ne!(manual, residual);
                    assert_eq!(
                        *stages.get_or_insert((manual, residual)),
                        (manual, residual)
                    );
                    assert_eq!(
                        s.notifications.entry_len(),
                        if index == 32 { 32 } else { 2 }
                    );
                    for (id, key) in [(manual, original), (residual, ticket)] {
                        assert_eq!(
                            s.notifications.clear_copy_for_test(id),
                            (index, index + 1, scope.generation(), key)
                        );
                    }
                }
            });
        })
        .unwrap();
        *app.owner.state.traffic_store.blocking_lock() = store;
        let (_, id) = stages.unwrap();
        let check_bounds =
            |w: &Window, cx: &gpui_kit::App, part: &str, bounds: Bounds<gpui_kit::Pixels>| {
                let history = &app.view.read(cx).notifications;
                let (index, _, _, _) = history.clear_copy_for_test(id);
                let viewport = Bounds::new(point(px(0.), px(0.)), w.viewport_size());
                let clip = history.history_scroll.bounds().intersect(&viewport);
                println!("clear-copy index={index} part={part} bounds={bounds:?} clip={clip:?}");
                assert!(
                    bounds.size.width > px(0.)
                        && bounds.size.height > px(0.)
                        && bounds.left() >= clip.left()
                        && bounds.right() <= clip.right()
                        && bounds.top() >= clip.top()
                        && bounds.bottom() <= clip.bottom(),
                    "copy {index} {part} clipped: {bounds:?} within {clip:?}"
                );
            };
        let click = |cx: &mut TestAppContext, action: &'static str| {
            cx.update_window(app.window, |_, w, cx| {
                w.render_frame(cx);
                assert!(w.try_find(("clear-retry", id)).is_none());
                let target = w.find((action, id));
                check_bounds(w, cx, action, target.bounds());
                assert!(target.visible() && target.disabled() != Some(true));
                w.click((action, id), cx);
            })
            .unwrap();
            cx.run_until_parked();
        };
        click(cx, "clear-dismiss");
        app.click(cx, "notifications-close");
        for (action, index) in [("clear-newer", 0), ("clear-older", 32)] {
            app.click(cx, "notifications");
            click(cx, action);
            cx.update_window(app.window, |_, w, cx| {
                w.render_frame(cx);
                assert_eq!(
                    app.view.read(cx).notifications.clear_copy_for_test(id),
                    (index, 33, index as u64, copies[index].0)
                );
                let label = format!("副本 {}/33 · 原数据代次 {index}", index + 1);
                let position = ElementId::from(("clear-copy-position", id));
                let painted: Vec<_> = gpui_kit::base::test_support::texts(w)
                    .into_iter()
                    .filter(|text| text.path().contains(&position))
                    .collect();
                assert_eq!(painted.len(), 1, "copy {index} position paint count");
                let text = &painted[0];
                check_bounds(w, cx, "position", text.bounds());
                assert!(text.visible() && !text.is_alternative());
                assert!(text.text() == label.as_str(), "wrong copy {index} position");
            })
            .unwrap();
            click(cx, "clear-locate");
            let (_, detail) = cx.pending_prompt().unwrap();
            assert!(detail.contains("仅为残余副本"));
            assert_eq!(detail.lines().last(), copies[index].1.to_str());
            cx.simulate_prompt_answer("关闭");
            cx.run_until_parked();
        }
        std::fs::remove_file(&copies[0].1).unwrap();
        app.click(cx, "notifications");
        click(cx, "clear-newer");
        click(cx, "clear-copy-diagnostic");
        let diagnostic = cx.read_from_clipboard().unwrap().text().unwrap();
        assert!(diagnostic.contains("generation=33 code=CL08"));
        assert!(!diagnostic.contains('/') && !diagnostic.contains("private-"));
        click(cx, "clear-locate");
        let (_, detail) = cx.pending_prompt().unwrap();
        assert!(detail.contains("已失效") && !detail.contains('/'));
        cx.simulate_prompt_answer("关闭");
        cx.run_until_parked();
        body_ui::assert_ui_isolated(&app.owner);
    }

    #[gpui_kit::test]
    fn residual_notice_survives_other_events_and_commits_without_retry(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let app = Harness::new(cx);
        let mut store = qianlier::model::traffic::TrafficStore::new_in(dir.path(), true, false);
        let seed = proxy::mock::create_mock_traffic_records().remove(0);
        store.add_traffic_record(TrafficRecord::Proxy(Box::new(seed.clone())));
        store.fail_clear_recovery_cleanup_once();
        let first_scope = store.clear_scope();
        let residual = store.clear();
        assert!(residual.as_ref().unwrap().recovery_ticket().is_some());
        store.add_traffic_record(TrafficRecord::Proxy(Box::new(seed)));
        let new_scope = store.clear_scope();
        let later = store.clear();
        assert!(later.is_ok());
        cx.update_window(app.window, |_, w, cx| {
            let focus = w.focused(cx);
            app.view.update(cx, |s, cx| {
                s.record_clear_result(first_scope, &residual, w, cx);
                let active = s.notifications.clear_entry_for_test().unwrap();
                for index in 0..40 {
                    s.record_issue(
                        crate::Issue::new(crate::Fault::Event, format!("event {index}")),
                        true,
                        w,
                        cx,
                    );
                }
                s.record_clear_result(new_scope, &later, w, cx);
                assert_eq!(s.notifications.entry_len(), 32);
                assert_eq!(s.notifications.clear_entry_for_test(), Some(active));
                assert!(!active.1);
                s.fold_notifications(w, cx);
            });
            w.render_frame(cx);
            assert!(w.focused(cx) == focus);
            assert!(w.find("clear-notice-details").visible());
        })
        .unwrap();
        app.click(cx, "clear-notice-details");
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let (id, _) = app
                .view
                .read(cx)
                .notifications
                .clear_entry_for_test()
                .unwrap();
            assert!(w.try_find(("clear-retry", id)).is_none());
            assert!(w.try_find(("clear-locate", id)).is_some());
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn committed_clear_warning_invalidates_owner_and_notifies_once(cx: &mut TestAppContext) {
        use qianlier::model::traffic::{RecoveryCopy, TrafficPublication, TrafficStore};
        let app = Harness::new(cx);
        let dir = tempfile::tempdir().expect("isolated snapshot");
        let storage = Arc::new(
            app.runtime
                .block_on(proxy::TrafficStorage::memory_for_tests(8)),
        );
        let instance = proxy::TrafficStorage::new_record_instance().expect("identity");
        let mut record = proxy::mock::create_mock_traffic_records().remove(0);
        record.id = "clear-warning".into();
        let id = record.id.clone();
        app.runtime.block_on(async {
            assert!(
                storage
                    .reserve_record_instance(&id, instance)
                    .await
                    .unwrap()
            );
            storage.save_with_instance(&record, instance).await.unwrap();
        });
        app.owner
            .state
            .service
            .blocking_lock()
            .set_proxy_storage_for_tests(Some(storage.clone()));
        {
            let mut store = app.owner.state.traffic_store.blocking_lock();
            *store = TrafficStore::new_in(dir.path(), true, true);
            let epoch = store.publication_epoch();
            store.add_publication(TrafficPublication::tracked(
                TrafficRecord::Proxy(Box::new(record)),
                Some(instance),
                &epoch,
            ));
            store.fail_clear_recovery_cleanup_once();
        }
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.iter().any(|row| row.id == id));
        app.click(cx, id.clone());
        app.wait(cx, |s| s.ins.record.is_some());
        let revision = *app.owner.revision.borrow();
        app.click(cx, "clear");
        app.click(cx, "confirm-clear");
        app.wait(cx, |s| {
            !s.ins.clearing && s.ins.dataset == 1 && s.ins.selected.is_empty()
        });
        assert_eq!(*app.owner.revision.borrow(), revision + 1);
        assert_eq!(
            app.events
                .borrow()
                .iter()
                .filter(|e| matches!(e, WorkspaceEvent::Cleared))
                .count(),
            1
        );
        assert!(app.events.borrow().iter().any(|e| matches!(e,
            WorkspaceEvent::ClearFinished(Ok(commit)) if matches!(commit.recovery_copy(), RecoveryCopy::CleanupFailed(_)))));
        assert!(app.owner.state.traffic_store.blocking_lock().is_empty());
        app.runtime.block_on(async {
            assert!(storage.get(&id).await.unwrap().is_some());
            assert!(
                storage
                    .update_notes_for_instance(&id, instance, Some("stale"))
                    .await
                    .is_err()
            );
        });
        cx.update_window(app.window, |_, w, cx| {
            assert!(!w.notifications(cx).is_empty())
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn successful_clear_invalidates_dirty_note_and_tag_drafts(cx: &mut TestAppContext) {
        let app = Harness::new(cx);
        let id = "clear-success-drafts".to_owned();
        let mut record = proxy::mock::create_mock_traffic_records().remove(0);
        record.id = id.clone();
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(record)));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.iter().any(|row| row.id == id));
        app.click(cx, id.clone());
        app.wait(cx, |s| s.ins.selected == id && s.ins.record.is_some());
        app.choose(cx, "request-more", "备注");
        cx.update_window(app.window, |_, w, cx| {
            app.view
                .read(cx)
                .notes
                .clone()
                .update(cx, |n, cx| n.set_value("dirty note", w, cx));
        })
        .unwrap();
        app.choose(cx, "request-more", "标签");
        cx.update_window(app.window, |_, w, cx| {
            app.view
                .read(cx)
                .tags
                .clone()
                .update(cx, |n, cx| n.set_value("dirty tag", w, cx));
        })
        .unwrap();
        let (dataset, instance) = cx.update(|cx| {
            let view = app.view.read(cx);
            (view.ins.dataset, view.ins.annotation_instance)
        });
        app.click(cx, "clear");
        app.click(cx, "confirm-clear");
        app.wait(cx, |s| !s.ins.clearing && s.ins.selected.is_empty());
        assert!(
            app.owner
                .state
                .traffic_store
                .blocking_lock()
                .get_by_id(&id)
                .is_none()
        );
        cx.update(|cx| {
            let view = app.view.read(cx);
            assert!(
                view.ins
                    .annotation_drafts
                    .get(
                        dataset,
                        &id,
                        instance,
                        super::annotation_drafts::Field::Notes
                    )
                    .is_none()
            );
            assert!(
                view.ins
                    .annotation_drafts
                    .get(
                        dataset,
                        &id,
                        instance,
                        super::annotation_drafts::Field::Tags
                    )
                    .is_none()
            );
        });
    }

    #[gpui_kit::test]
    fn same_timestamp_clicks_filter_eviction_and_clear(cx: &mut TestAppContext) {
        let app = Harness::new(cx);
        let store = &app.owner.state.traffic_store;
        let rows = {
            let mut store = store.blocking_lock();
            store.add_traffic_record(packet(11));
            store.add_traffic_record(packet(22));
            store.list_records()
        };
        let (a, b) = (rows[1].id.clone(), rows[0].id.clone());
        assert_ne!(a, b);
        cx.update(|cx| {
            app.view
                .update(cx, |s, _| s.pages.capture.hold_enumeration())
        });
        app.click(cx, "Capture");
        app.wait(cx, |s| s.route == Route::Capture && s.ins.rows.len() == 2);
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            for ix in 0..7usize {
                let heading = w.find(("packet-heading", ix)).bounds();
                let cell = w
                    .within(SharedString::from(b.clone()))
                    .find(("packet-cell", ix))
                    .bounds();
                assert_eq!(heading.left(), cell.left());
                assert_eq!(heading.size.width, cell.size.width);
            }
            assert_eq!(w.find_all("run").len(), 1);
        })
        .unwrap();
        app.click(cx, b.clone());
        cx.update_window(app.window, |_, w, cx| w.press("down", cx))
            .unwrap();
        app.wait(cx, |s| s.ins.selected == a);
        cx.update_window(app.window, |_, w, cx| w.press("home", cx))
            .unwrap();
        app.wait(cx, |s| s.ins.selected == b);
        for (id, byte) in [(&a, 11), (&b, 22), (&a, 11)] {
            app.click(cx, id.clone());
            app.wait(cx,|s|s.ins.selected==*id && matches!(s.ins.record.as_deref(),Some(TrafficRecord::Capture(raw)) if raw.raw_bytes==[byte]));
            cx.update(|cx| {
                let state = &app.view.read(cx).ins;
                assert!(state.lines.is_empty() && state.formatted.text.is_empty());
            });
            println!("capture {id} → {byte}");
        }
        store.blocking_lock().add_traffic_record(packet(33));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| {
            s.ins.rows.len() == 3 && s.ins.selected == a && s.ins.rows[2].id == a
        });
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            w.click("traffic-query", cx);
            w.input("hidden", cx);
        })
        .unwrap();
        app.wait(cx, |s| {
            s.ins.rows.is_empty() && s.ins.selected == a && s.ins.record.is_some()
        });
        {
            let mut store = store.blocking_lock();
            for _ in 0..4998 {
                store.add_traffic_record(packet(44))
            }
            assert!(store.get_by_id(&a).is_none());
            assert!(store.get_by_id(&b).is_some());
        }
        cx.update_window(app.window, |_, w, cx| {
            app.view
                .read(cx)
                .query
                .clone()
                .update(cx, |q, cx| q.set_value("", w, cx));
        })
        .unwrap();
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| {
            s.ins.rows.len() == 5000
                && s.ins.selected.is_empty()
                && s.ins.record.is_none()
                && s.ins.rows.iter().all(|r| {
                    r.capture.as_ref().is_some_and(|v| {
                        v.timestamp == 42 && v.source == "local" && v.destination == "example.test"
                    }) && r.response_size == Some(1)
                        && r.protocol == "UDP"
                })
        });
        app.click(cx, "clear");
        app.click(cx, "cancel-clear");
        cx.run_until_parked();
        assert_eq!(store.blocking_lock().len(), 5000);
        app.click(cx, "clear");
        app.click(cx, "confirm-clear");
        app.wait(cx, |s| {
            s.ins.rows.is_empty() && app.events.borrow().contains(&WorkspaceEvent::Cleared)
        });
        assert!(store.blocking_lock().is_empty());
        app.click(cx, "Proxy");
        app.wait(cx, |s| s.route == Route::Proxy && s.ins.selected.is_empty());
    }
    #[cfg(unix)]
    #[gpui_kit::test]
    fn status_tracks_live_ports_and_recovers_lag_across_routes(cx: &mut TestAppContext) {
        use qianlier::service::tunnel::BindPolicy;
        const CHILD: &str = "QIANLIER_STATUS_LAB";
        let Some(home) = std::env::var_os(CHILD) else {
            let dir = tempfile::tempdir().unwrap();
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact","inspector::interactions::status_tracks_live_ports_and_recovers_lag_across_routes","--nocapture"])
                .env(CHILD,dir.path()).env("HOME",dir.path()).env("XDG_CONFIG_HOME",dir.path())
                .env("XDG_DATA_HOME",dir.path()).status().unwrap();
            assert!(status.success() && dir.path().join("passed").exists());
            return;
        };
        assert!(DaoSettings::config_dir().starts_with(&home));
        let app = Harness::sized_with_memory_gateway(cx, 1220., 790., true);
        let bind = || std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let sockets = [bind(), bind(), bind(), bind(), bind()];
        let [http, https, next, tls, gateway] =
            sockets.each_ref().map(|l| l.local_addr().unwrap().port());
        let gateway_owner = &app.owner.gateway;
        assert!(
            gateway_owner
                .bind_policy()
                .to_socket_addr()
                .unwrap()
                .ip()
                .is_loopback()
        );
        drop(sockets);
        app.runtime.block_on(async {
            gateway_owner
                .start_with_policy(BindPolicy {
                    host: "127.0.0.1".into(),
                    port: gateway,
                })
                .await
                .unwrap();
            gateway_owner.stop().await;
        });
        let save = |cx: &mut TestAppContext, plain, secure| {
            cx.update_window(app.window, |_, w, cx| {
                app.view.update(cx, |s, cx| {
                    s.patch_settings(w, cx, move |settings| {
                        settings.http_port = Some(plain);
                        settings.https_port = Some(secure);
                        settings.ssl_proxying_enabled = false;
                        settings.storage_enabled = false;
                        Ok(())
                    })
                });
            })
            .unwrap();
            app.wait(cx, |s| s.settings.http_port == Some(plain));
        };
        save(cx, http, https);
        // A second listener fails after HTTP bound. No partial listener may
        // survive, and neither duplicate clicks nor refresh can clear the error.
        let owner = std::net::TcpListener::bind(("127.0.0.1", https)).unwrap();
        app.click(cx, "run");
        app.click(cx, "run");
        app.dispatch(cx, DesktopCommand::Start);
        app.wait(cx, |s| {
            s.status.starts_with("Failed") && s.proxy_pending.is_none()
        });
        assert!(std::net::TcpListener::bind(("127.0.0.1", http)).is_ok());
        assert_eq!(gateway_owner.state().as_str(), "idle");
        app.dispatch(cx, DesktopCommand::Refresh);
        app.click(cx, "Settings");
        cx.executor().advance_clock(Duration::from_secs(15));
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert!(
                w.find("notifications")
                    .label()
                    .unwrap()
                    .contains(&format!("端口 {https} 已被占用"))
            );
            w.click("locale", cx);
            assert!(
                w.find("notifications")
                    .label()
                    .unwrap()
                    .contains(&format!("Port {https} in use"))
            );
            w.click("locale", cx);
            w.click("Proxy", cx);
            w.click("notifications", cx);
            assert!(w.find("proxy-retry").visible());
            w.press("escape", cx);
            w.render_frame(cx);
            assert!(!app.view.read(cx).notifications.open);
            assert_eq!(w.find("notifications").focused(), Some(true));
            assert!(
                w.find("notifications")
                    .label()
                    .unwrap()
                    .contains(&format!("端口 {https} 已被占用"))
            );
            w.press("enter", cx);
            w.render_frame(cx);
            assert!(app.view.read(cx).notifications.open);
            assert!(w.find("proxy-retry").visible());
            drop(owner);
            w.click("proxy-retry", cx);
            assert!(
                w.find("notifications")
                    .label()
                    .unwrap()
                    .contains(&https.to_string())
            );
            assert_eq!(w.find("run").disabled(), Some(true));
        })
        .unwrap();
        app.wait(cx, |s| {
            s.status == "Running"
                && s.proxy_pending.is_none()
                && s.settings.network_mode == NetworkMode::Proxy
        });
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(w.find("notifications").label(), Some("通知"));
        })
        .unwrap();
        assert_eq!(gateway_owner.state().as_str(), "listening");
        save(cx, next, tls);
        assert_eq!(DaoSettings::load_from_file().https_port, Some(tls));
        app.click(cx, "Capture");
        assert_eq!(
            DaoSettings::load_from_file().network_mode,
            NetworkMode::Proxy
        );
        // The current-thread backend cannot consume until we yield. Deliberately
        // overrun both the 1,024-record relay and the 32-update telemetry queue.
        let publication_epoch = app
            .owner
            .state
            .traffic_store
            .blocking_lock()
            .publication_epoch();
        for _ in 0..1031 {
            app.owner
                .state
                .traffic_tx
                .send(qianlier::model::traffic::TrafficPublication::untracked(
                    packet(1),
                    &publication_epoch,
                ))
                .unwrap();
        }
        app.wait(cx, |s| s.dropped == 7);
        let telemetry = app.owner.state.service.blocking_lock().dropped_traffic();
        for _ in 0..40 {
            telemetry.record(2);
        }
        app.wait(cx, |s| s.dropped == 87);
        cx.update(|cx| {
            let s = app.view.read(cx);
            assert_eq!(s.route, Route::Proxy);
            assert_eq!(
                s.service_label(),
                format!("运行中 · HTTP {http} / HTTPS {https} · 需重启")
            );
        });
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let status = w.find("service-status");
            assert!(status.visible());
            assert_eq!(
                status.label(),
                Some(
                    format!("运行中 · HTTP {http} / HTTPS {https} · 需重启 · 丢弃记录 87").as_str()
                )
            );
        })
        .unwrap();
        for route in ["Settings", "Proxy", "Settings", "Proxy"] {
            app.click(cx, route);
        }
        cx.update(|cx| {
            let s = app.view.read(cx);
            assert_eq!(s.subscriptions.len(), 2);
            assert_eq!(s.dropped, 87);
        });
        app.click(cx, "run");
        app.wait(cx, |s| s.status == "Idle" && s.running.is_none());
        app.click(cx, "run");
        app.wait(cx, |s| {
            s.dropped == 0 && s.service_label() == format!("运行中 · HTTP {next} / HTTPS {tls}")
        });
        telemetry.record(4);
        app.wait(cx, |s| s.dropped == 4);
        app.click(cx, "run");
        app.wait(cx, |s| s.status == "Idle");
        assert_eq!(gateway_owner.state().as_str(), "idle");
        app.click(cx, "Settings");
        app.click(cx, "mode-capture");
        app.wait(cx, |s| {
            s.settings.network_mode == NetworkMode::Capture && s.dropped == 0
        });
        assert_eq!(
            DaoSettings::load_from_file().network_mode,
            NetworkMode::Capture
        );
        let events = app.events.borrow();
        let transitions = events
            .iter()
            .filter_map(|e| match e {
                WorkspaceEvent::ServiceChanged(s) => Some(s.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(transitions[0], "Starting");
        assert!(transitions[1].starts_with("Failed"));
        assert_eq!(
            transitions[2..],
            ["Starting", "Running", "Stopping", "Idle"].repeat(2)
        );
        std::fs::write(std::path::PathBuf::from(home).join("passed"), []).unwrap();
    }

    #[gpui_kit::test]
    fn service_failure_updates_without_traffic(cx: &mut TestAppContext) {
        let app = Harness::new(cx);
        app.runtime.block_on(async {
            let mut service = app.owner.state.service.lock().await;
            service.set_mode(NetworkMode::Vpn).unwrap();
            let error = service
                .connect(&DaoSettings::default())
                .await
                .expect_err("UI fixture must reject system capture before startup");
            assert!(error.to_string().contains("System capture is unavailable"));
            assert_eq!(service.status(), &qianlier::service::ServiceStatus::Idle);
        });
        let context = app
            .owner
            .fixture_context()
            .expect("owned UI fixture context");
        assert_eq!(
            context.counts().0[qianlier::ui_test_guard::Boundary::ServiceStart as usize],
            1,
            "blocked service start must be attributed to this fixture"
        );
        assert!(
            !app.events
                .borrow()
                .contains(&WorkspaceEvent::ServiceChanged("Starting".into()))
        );
        assert_eq!(
            cx.update(|cx| app.view.read(cx).status().to_owned()),
            "Idle"
        );
        assert!(!app.owner.revision.has_changed().unwrap());
    }

    #[gpui_kit::test]
    fn har_scope_first_tab_focuses_matching_and_escape_returns_without_write(
        cx: &mut TestAppContext,
    ) {
        let app = Harness::new(cx);
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("escape-no-write.har");
        let mut record = proxy::mock::create_mock_traffic_records().remove(0);
        record.id = "B".into();
        record.response.as_mut().unwrap().body =
            Some(proxy::BodyRecord::new_text("focus-B".into(), false));
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(record)));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.iter().any(|row| row.id == "B"));
        app.click(cx, "B");
        app.wait(cx, |s| {
            s.ins.selected == "B"
                && s.ins.record.is_some()
                && s.ins.scope_ready
                && s.ins.export_ids == vec!["B".to_owned()]
                && *app.owner.revision.borrow() == s.ins.source_revision
        });
        let trigger_focus = cx
            .update_window(app.window, |_, w, cx| {
                w.render_frame(cx);
                w.click("traffic-query", cx);
                w.focused(cx)
            })
            .unwrap();
        app.wait(cx, |s| {
            s.ins.scope_ready
                && s.ins.export_ids == vec!["B".to_owned()]
                && *app.owner.revision.borrow() == s.ins.source_revision
        });
        app.dispatch(cx, DesktopCommand::ExportHar);
        cx.run_until_parked();
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert!(
                w.try_find("har-export-cancel").is_some(),
                "dialog frame must be ready"
            );
            assert!(
                w.try_find("har-export-matching").is_some(),
                "general HAR scope must be rendered"
            );
            assert_eq!(w.find("har-export-cancel").focused(), Some(true));
        })
        .unwrap();
        cx.update_window(app.window, |_, w, app_cx| w.press("tab", app_cx))
            .unwrap();
        cx.update_window(app.window, |_, w, app_cx| {
            assert!(w.try_find("har-export-matching").is_some(), "matching scope must remain registered after Tab");
            assert!(
                w.find("har-export-matching").focused() == Some(true),
                "first Tab from Cancel must focus the matching export button; focused={:?}, cancel={:?}, all={:?}, dialog={:?}, trigger={:?}",
                w.focused(app_cx),
                w.find("har-export-cancel").focused(),
                w.try_find("har-export-all").map(|element| element.focused()),
                w.try_find(("dialog-host", 0usize)).map(|element| element.focused()),
                w.try_find("traffic-query").map(|element| element.focused()),
            );
        })
        .unwrap();
        cx.simulate_keystrokes(app.window, "escape");
        cx.run_until_parked();
        assert!(!target.exists());
        assert!(!app.events.borrow().iter().any(|e| matches!(
            e,
            WorkspaceEvent::HarExported(_) | WorkspaceEvent::Notice(_)
        )));
        assert_eq!(
            cx.update_window(app.window, |_, w, cx| w.focused(cx))
                .unwrap(),
            trigger_focus
        );

        let single_target = dir.path().join("single-escape-no-write.har");
        app.choose(cx, "request-more", "导出所选 HAR…");
        cx.run_until_parked();
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert!(
                w.try_find("har-export-target").is_some(),
                "single-session target must be rendered"
            );
            assert_eq!(w.find("har-export-cancel").focused(), Some(true));
        })
        .unwrap();
        cx.update_window(app.window, |_, w, cx| w.press("tab", cx))
            .unwrap();
        cx.update_window(app.window, |_, w, _| {
            assert_eq!(w.find("har-export-target").focused(), Some(true));
        })
        .unwrap();
        cx.update_window(app.window, |_, w, cx| w.press("escape", cx))
            .unwrap();
        cx.run_until_parked();
        assert!(!single_target.exists());
        assert!(!app.events.borrow().iter().any(|e| matches!(
            e,
            WorkspaceEvent::HarExported(_) | WorkspaceEvent::Notice(_)
        )));
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let workspace = app.view.read(cx);
            assert_eq!(
                w.find("request-more").focused(),
                Some(true),
                "single-session Escape must restore request-more; focused={:?}, request_handle={}, session_handle={}, trigger={:?}",
                w.focused(cx),
                workspace.menu_focus.request.is_focused(w),
                workspace.menu_focus.sessions.is_focused(w),
                w.find("request-more").focused(),
            );
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn har_original_context_menu_after_b_row_hit_targets_b_not_c(cx: &mut TestAppContext) {
        let app = Harness::new(cx);
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("context-b-target.har");
        let mut contexts = vec![("B".to_owned(), "visible-marker-B".to_owned())];
        contexts.extend((0..10).map(|index| {
            (
                format!("padding-{index}"),
                format!("padding-marker-{index}"),
            )
        }));
        contexts.push(("C".into(), "previous-marker-C".into()));
        for (id, marker) in contexts {
            let mut record = proxy::mock::create_mock_traffic_records()
                .into_iter()
                .next()
                .unwrap();
            record.id = id;
            record.response.as_mut().unwrap().body =
                Some(proxy::BodyRecord::new_text(marker, false));
            app.owner
                .state
                .traffic_store
                .blocking_lock()
                .add_traffic_record(TrafficRecord::Proxy(Box::new(record)));
        }
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| {
            s.ins.rows.iter().any(|row| row.id == "B") && s.ins.rows.iter().any(|row| row.id == "C")
        });
        app.click(cx, "C");
        app.wait(cx, |s| s.ins.selected == "C" && s.ins.record.is_some());

        cx.update_window(app.window, |_, window, cx| {
            window.render_frame(cx);
            window.right_click("C", cx);
        })
        .unwrap();
        cx.run_until_parked();
        let (menu_bounds, b_bounds) = cx
            .update_window(app.window, |_, window, cx| {
                window.render_frame(cx);
                let menu_bounds = window.find("popup-menu").bounds();
                let menu_item = window.within("popup-menu").find_by_label("导出 HAR…");
                assert!(menu_item.visible());
                let b_row = window.find("B");
                assert!(b_row.visible());
                (menu_bounds, b_row.bounds())
            })
            .unwrap();
        let b_is_outside_c_menu = b_bounds.right() <= menu_bounds.left()
            || menu_bounds.right() <= b_bounds.left()
            || b_bounds.bottom() <= menu_bounds.top()
            || menu_bounds.bottom() <= b_bounds.top();
        assert!(
            b_is_outside_c_menu,
            "B must be visibly outside C's open menu; menu={menu_bounds:?}, B={b_bounds:?}"
        );
        cx.update_window(app.window, |_, window, cx| {
            window.render_frame(cx);
            window.click("B", cx);
        })
        .unwrap();
        cx.run_until_parked();
        app.wait(cx, |s| s.ins.selected == "B" && s.ins.record.is_some());
        assert_eq!(
            app.events
                .borrow()
                .iter()
                .filter(|event| matches!(event, WorkspaceEvent::HarExported(_)))
                .count(),
            0
        );

        cx.update_window(app.window, |_, window, cx| {
            window.render_frame(cx);
            window.right_click("B", cx);
        })
        .unwrap();
        cx.run_until_parked();
        cx.update_window(app.window, |_, window, cx| {
            window.render_frame(cx);
            let mut menu = window.within("popup-menu");
            let item = menu.find_by_label("导出 HAR…");
            assert!(item.visible());
            menu.click(item.path().last().unwrap().clone(), cx);
        })
        .unwrap();
        cx.run_until_parked();
        app.click(cx, "har-export-target");
        cx.simulate_new_path_selection(|_| Some(target.clone()));
        app.wait(cx, |_| {
            target.exists()
                && app
                    .events
                    .borrow()
                    .iter()
                    .any(|event| matches!(event, WorkspaceEvent::HarExported(_)))
        });
        let har: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&target).unwrap()).unwrap();
        let entries = har["log"]["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 1);
        let serialized = har.to_string();
        assert!(serialized.contains("visible-marker-B"));
        assert!(!serialized.contains("previous-marker-C"));
        assert_eq!(
            app.events
                .borrow()
                .iter()
                .filter(|event| matches!(event, WorkspaceEvent::HarExported(_)))
                .count(),
            1
        );
    }

    #[gpui_kit::test]
    fn har_matching_scope_rejects_same_id_update_after_picker_before_write(
        cx: &mut TestAppContext,
    ) {
        let app = Harness::new(cx);
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("stale-b-target.har");
        let sentinel = b"keep-existing-target";
        std::fs::write(&target, sentinel).unwrap();
        let mut record = proxy::mock::create_mock_traffic_records().remove(0);
        record.id = "B".into();
        record.response.as_mut().unwrap().body =
            Some(proxy::BodyRecord::new_text("before-B".into(), false));
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(record)));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.iter().any(|row| row.id == "B"));
        app.click(cx, "B");
        app.wait(cx, |s| s.ins.selected == "B" && s.ins.record.is_some());
        app.dispatch(cx, DesktopCommand::ExportHar);
        app.click(cx, "har-export-matching");
        assert!(cx.did_prompt_for_new_path());
        let mut replacement = proxy::mock::create_mock_traffic_records().remove(0);
        replacement.id = "B".into();
        replacement.response.as_mut().unwrap().body =
            Some(proxy::BodyRecord::new_text("after-B".into(), false));
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(replacement)));
        cx.simulate_new_path_selection(|_| Some(target.clone()));
        app.wait(cx, |_| {
            app.events
                .borrow()
                .iter()
                .any(|e| matches!(e, WorkspaceEvent::Notice(_)))
        });
        assert_eq!(std::fs::read(&target).unwrap(), sentinel);
        assert!(
            !app.events
                .borrow()
                .iter()
                .any(|e| matches!(e, WorkspaceEvent::HarExported(_)))
        );
    }
    fn write_check_record(id: &str, host: &str, marker: &str) -> TrafficRecord {
        let mut record = proxy::mock::create_mock_traffic_records()
            .into_iter()
            .next()
            .unwrap();
        record.id = id.to_owned();
        record.request.host = Some(host.to_owned());
        record.request.path = format!("/{id}");
        record.request.uri = format!("https://{host}/{id}");
        record.response.as_mut().unwrap().body =
            Some(proxy::BodyRecord::new_text(marker.to_owned(), false));
        TrafficRecord::Proxy(Box::new(record))
    }

    fn write_check_count(app: &Harness, success: bool) -> usize {
        app.events
            .borrow()
            .iter()
            .filter(|event| {
                matches!(
                    (success, event),
                    (true, WorkspaceEvent::HarExported(_)) | (false, WorkspaceEvent::Notice(_))
                )
            })
            .count()
    }

    #[gpui_kit::test]
    fn har_unrelated_arrivals_during_picker_reject_old_snapshot_then_reselection_exports_b(
        cx: &mut TestAppContext,
    ) {
        let app = Harness::new(cx);
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("arrival-target.har");
        let sentinel = b"old-target-bytes";
        std::fs::write(&target, sentinel).unwrap();
        let store = &app.owner.state.traffic_store;
        store.blocking_lock().add_traffic_record(write_check_record(
            "B",
            "b-scope.invalid",
            "before-B",
        ));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.iter().any(|row| row.id == "B"));
        cx.update_window(app.window, |_, window, cx| {
            window.render_frame(cx);
            window.click("traffic-query", cx);
            window.input("b-scope.invalid", cx);
        })
        .unwrap();
        app.wait(cx, |s| s.ins.rows.len() == 1 && s.ins.rows[0].id == "B");
        app.dispatch(cx, DesktopCommand::ExportHar);
        app.click(cx, "har-export-matching");
        let mut revision = store.blocking_lock().change_revision();
        for index in 1..=3 {
            store.blocking_lock().add_traffic_record(write_check_record(
                &format!("C{index}"),
                &format!("unrelated-{index}.invalid"),
                &format!("unrelated-{index}"),
            ));
            let next = store.blocking_lock().change_revision();
            assert!(next > revision);
            revision = next;
        }
        cx.simulate_new_path_selection(|_| Some(target.clone()));
        app.wait(cx, |_| write_check_count(&app, false) == 1);
        assert_eq!(std::fs::read(&target).unwrap(), sentinel);
        assert_eq!(write_check_count(&app, true), 0);

        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.len() == 1 && s.ins.rows[0].id == "B");
        app.dispatch(cx, DesktopCommand::ExportHar);
        app.click(cx, "har-export-matching");
        cx.simulate_new_path_selection(|_| Some(target.clone()));
        app.wait(cx, |_| write_check_count(&app, true) == 1);
        let har: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&target).unwrap()).unwrap();
        let entries = har["log"]["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 1);
        assert!(har.to_string().contains("before-B"));
        assert!(!har.to_string().contains("unrelated-"));
        assert_eq!(write_check_count(&app, false), 1);
    }

    #[gpui_kit::test]
    fn har_clear_reuse_after_final_check_writes_only_frozen_b(cx: &mut TestAppContext) {
        let app = Harness::new(cx);
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("frozen-after-check.har");
        let store = &app.owner.state.traffic_store;
        store
            .blocking_lock()
            .add_traffic_record(write_check_record("B", "b.invalid", "before-B"));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.iter().any(|row| row.id == "B"));
        let (release, gate) = tokio::sync::oneshot::channel();
        *super::HAR_BEFORE_FILE_WRITE_GATE.lock().unwrap() = Some(gate);
        app.dispatch(cx, DesktopCommand::ExportHar);
        app.click(cx, "har-export-matching");
        cx.simulate_new_path_selection(|_| Some(target.clone()));
        app.wait(cx, |_| {
            super::HAR_BEFORE_FILE_WRITE_GATE.lock().unwrap().is_none()
        });
        assert_eq!(write_check_count(&app, true), 0);
        {
            let mut store = store.blocking_lock();
            store.clear().expect("clear test store");
            store.add_traffic_record(write_check_record("B", "b.invalid", "after-clear-B"));
        }
        release.send(()).unwrap();
        app.wait(cx, |_| write_check_count(&app, true) == 1);
        let har: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&target).unwrap()).unwrap();
        assert_eq!(har["log"]["entries"].as_array().unwrap().len(), 1);
        let serialized = har.to_string();
        assert!(serialized.contains("before-B"));
        assert!(!serialized.contains("after-clear-B"));
        assert_eq!(write_check_count(&app, false), 0);
    }

    #[gpui_kit::test]
    fn har_post_prefix_write_failure_keeps_confirmed_target_and_reports_failure(
        cx: &mut TestAppContext,
    ) {
        let app = Harness::new(cx);
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("write-failure.har");
        let sentinel = b"confirmed-original";
        std::fs::write(&target, sentinel).unwrap();
        let store = &app.owner.state.traffic_store;
        store
            .blocking_lock()
            .add_traffic_record(write_check_record("B", "b.invalid", "before-B"));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.iter().any(|row| row.id == "B"));
        app.dispatch(cx, DesktopCommand::ExportHar);
        app.click(cx, "har-export-matching");
        super::HAR_FAIL_AFTER_PREFIX.store(true, std::sync::atomic::Ordering::Release);
        cx.simulate_new_path_selection(|_| Some(target.clone()));
        app.wait(cx, |_| write_check_count(&app, false) == 1);
        assert_eq!(std::fs::read(&target).unwrap(), sentinel);
        assert_eq!(write_check_count(&app, true), 0);
        assert_eq!(
            std::fs::read_dir(dir.path())
                .unwrap()
                .filter_map(Result::ok)
                .count(),
            1,
            "the temporary sibling must be removed after a post-prefix failure"
        );
        assert!(!super::HAR_FAIL_AFTER_PREFIX.load(std::sync::atomic::Ordering::Acquire));
    }

    #[cfg(unix)]
    #[test]
    fn har_writer_is_private_before_bytes_and_never_widens_existing_mode() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("permissions.har");
        std::fs::write(&target, b"old").unwrap();
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o640)).unwrap();
        let mut observed_mode = None;
        Workspace::write_har_atomically_with_ops(
            &target,
            b"replacement",
            |file, bytes| {
                observed_mode = Some(file.metadata()?.permissions().mode() & 0o777);
                std::io::Write::write_all(file, bytes)
            },
            |file| file.sync_all(),
            || Ok(()),
            |temporary, target| std::fs::rename(temporary, target),
        )
        .unwrap();
        assert_eq!(observed_mode, Some(0o600));
        assert_eq!(
            std::fs::metadata(&target).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(std::fs::read(&target).unwrap(), b"replacement");
    }

    #[cfg(unix)]
    #[test]
    fn har_writer_rejects_read_only_existing_targets_without_changing_bytes() {
        use std::io::{Read, Seek, SeekFrom};
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        for mode in [0o400, 0o000] {
            let target = dir.path().join(format!("readonly-{mode:o}.har"));
            std::fs::write(&target, b"preserve-original").unwrap();
            let mut original = std::fs::File::open(&target).unwrap();
            std::fs::set_permissions(&target, std::fs::Permissions::from_mode(mode)).unwrap();
            let result = Workspace::write_har_atomically(&target, b"replacement");
            assert!(result.is_err(), "mode {mode:o} should be rejected");
            original.seek(SeekFrom::Start(0)).unwrap();
            let mut bytes = Vec::new();
            original.read_to_end(&mut bytes).unwrap();
            assert_eq!(bytes, b"preserve-original");
            std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o600)).unwrap();
        }
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn har_writer_respects_deny_write_acl_on_existing_target() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("acl-denied.har");
        std::fs::write(&target, b"acl-protected-original").unwrap();
        let status = std::process::Command::new("/bin/chmod")
            .arg("+a")
            .arg("everyone deny write")
            .arg(&target)
            .status()
            .unwrap();
        assert!(status.success(), "macOS ACL setup failed: {status}");
        let result = Workspace::write_har_atomically(&target, b"replacement");
        assert!(result.is_err());
        assert_eq!(std::fs::read(&target).unwrap(), b"acl-protected-original");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[test]
    fn har_writer_short_sync_and_replace_failures_preserve_old_target_and_cleanup() {
        let dir = tempfile::tempdir().unwrap();
        for failure in ["short", "sync", "replace"] {
            let target = dir.path().join(format!("{failure}.har"));
            std::fs::write(&target, b"old-complete-target").unwrap();
            let result = Workspace::write_har_atomically_with_ops(
                &target,
                b"new-complete-target",
                |file, bytes| {
                    if failure == "short" {
                        std::io::Write::write_all(file, &bytes[..4])?;
                        return Err(std::io::Error::other("injected short-write failure"));
                    }
                    std::io::Write::write_all(file, bytes)
                },
                |file| {
                    if failure == "sync" {
                        return Err(std::io::Error::other("injected sync failure"));
                    }
                    file.sync_all()
                },
                || Ok(()),
                |temporary, target| {
                    if failure == "replace" {
                        return Err(std::io::Error::other("injected replace failure"));
                    }
                    std::fs::rename(temporary, target)
                },
            );
            assert!(result.is_err());
            assert_eq!(std::fs::read(&target).unwrap(), b"old-complete-target");
        }
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 3);
    }

    #[cfg(unix)]
    #[test]
    fn har_writer_rejects_nonregular_and_symlink_swapped_before_recheck() {
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir().unwrap();
        let directory_target = dir.path().join("directory-target");
        std::fs::create_dir(&directory_target).unwrap();
        assert!(Workspace::write_har_atomically(&directory_target, b"har").is_err());
        assert!(directory_target.is_dir());

        let target = dir.path().join("regular-target.har");
        let referent = dir.path().join("unrelated.txt");
        std::fs::write(&target, b"old-target").unwrap();
        std::fs::write(&referent, b"unrelated-object").unwrap();
        let result = Workspace::write_har_atomically_with_ops(
            &target,
            b"new-har",
            std::io::Write::write_all,
            |file| file.sync_all(),
            || {
                std::fs::remove_file(&target)?;
                symlink(&referent, &target)
            },
            |temporary, target| std::fs::rename(temporary, target),
        );
        assert!(result.is_err());
        assert!(
            std::fs::symlink_metadata(&target)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(std::fs::read(&referent).unwrap(), b"unrelated-object");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 3);
    }
    #[gpui_kit::test]
    fn host_commands_dispatch_once_and_har_reports_only_success(cx: &mut TestAppContext) {
        let app = Harness::new(cx);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("selected.har");
        let store = &app.owner.state.traffic_store;
        let fixture = proxy::mock::create_mock_traffic_records().remove(0);
        let id = fixture.id.clone();
        store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(fixture)));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.len() == 1);
        app.dispatch(cx, DesktopCommand::Search);
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(w.find("traffic-query").focused(), Some(true));
            w.input("empty-filter", cx);
        })
        .unwrap();
        app.wait(cx, |s| s.ins.rows.is_empty());
        app.dispatch(cx, DesktopCommand::ClearSearch);
        app.wait(cx, |s| s.ins.rows.len() == 1);
        app.dispatch(cx, DesktopCommand::ToggleTree);
        app.wait(cx, |s| s.ins.tree && s.ins.rows.len() == 3);
        let group = cx.update(|cx| app.view.read(cx).ins.rows[0].id.clone());
        app.click(cx, group.clone());
        app.wait(cx, |s| s.ins.rows.len() == 1);
        app.click(cx, group);
        app.wait(cx, |s| s.ins.rows.len() == 3);
        app.click(cx, id);
        app.wait(cx, |s| s.ins.record.is_some());
        app.dispatch(cx, DesktopCommand::ReplaySelected);
        app.click(cx, "replay-cancel");
        cx.run_until_parked();
        assert!(!cx.has_pending_prompt());
        assert_eq!(store.blocking_lock().len(), 1);
        app.dispatch(cx, DesktopCommand::ExportHar);
        app.click(cx, "har-export-matching");
        assert!(cx.did_prompt_for_new_path());
        cx.simulate_new_path_selection(|_| None);
        assert!(!cx.did_prompt_for_new_path());
        app.wait(cx, |_| true);
        assert!(!file.exists());
        let exports = || {
            app.events
                .borrow()
                .iter()
                .filter(|e| matches!(e, WorkspaceEvent::HarExported(_)))
                .count()
        };
        assert_eq!(exports(), 0);
        app.dispatch(cx, DesktopCommand::ExportHar);
        app.click(cx, "har-export-matching");
        cx.simulate_new_path_selection(|_| Some(dir.path().to_owned()));
        app.wait(cx, |_| {
            app.events
                .borrow()
                .iter()
                .any(|e| matches!(e, WorkspaceEvent::Notice(_)))
        });
        assert_eq!(exports(), 0);
        app.choose(cx, "request-more", "导出所选 HAR…");
        app.click(cx, "har-export-target");
        cx.simulate_new_path_selection(|_| Some(file.clone()));
        app.wait(cx, |_| exports() == 1);
        assert!(
            app.events
                .borrow()
                .contains(&WorkspaceEvent::HarExported(file.clone()))
        );
        let data: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(data["log"]["entries"].as_array().unwrap().len(), 1);
        app.click(cx, "clear");
        app.click(cx, "confirm-clear");
        app.wait(cx, |_| {
            app.events.borrow().contains(&WorkspaceEvent::Cleared)
        });
        let broken = dir.path().join("broken.har");
        std::fs::write(&broken, "broken").unwrap();
        app.dispatch(cx, DesktopCommand::ImportHar);
        cx.simulate_path_prompt_response(|_| Some(vec![broken]));
        app.wait(cx, |_| {
            app.events
                .borrow()
                .iter()
                .filter(|e| matches!(e, WorkspaceEvent::Notice(_)))
                .count()
                == 2
        });
        assert!(store.blocking_lock().is_empty());
        app.dispatch(cx, DesktopCommand::ImportHar);
        cx.simulate_path_prompt_response(|_| Some(vec![file]));
        app.wait(cx, |s| s.ins.rows.iter().any(|r| r.record_type == "Proxy"));
        assert_eq!(store.blocking_lock().len(), 1);
        assert_eq!(exports(), 1);
        app.dispatch(cx, DesktopCommand::CertificateGuide);
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer("关闭");
        app.wait(cx, |s| s.route == Route::Devices);
    }

    #[gpui_kit::test]
    fn ssl_host_feedback_and_restart_scope(cx: &mut TestAppContext) {
        use qianlier::commands::ssl_proxying::HostUpdate;
        let app = Harness::new(cx);
        let fixture = proxy::mock::create_mock_traffic_records().remove(0);
        let id = fixture.id.clone();
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(fixture)));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.len() == 1);
        app.click(cx, id);
        app.wait(cx, |s| s.ins.record.is_some());
        app.choose(cx, "request-more", "SSL");
        // Alternate addition and removal. The fourth result still needs a
        // restart for an unrelated change, but this host is no longer pending.
        for (i, (running, decrypting, restart_required, expected)) in [
            (true, false, true, "已保存，重启代理后才能解密此主机。"),
            (true, false, false, "已移除主机，新连接将直接转发。"),
            (true, true, false, "已保存，仅尝试解密 SNI 匹配的新连接。"),
            (true, false, true, "已移除主机，新连接将直接转发。"),
            (false, false, false, "已保存，下次启动代理时应用。"),
            (true, false, false, "已移除主机，新连接将直接转发。"),
        ]
        .into_iter()
        .enumerate()
        {
            cx.update(|cx| {
                app.view.update(cx, |s, _| {
                    s.ins.ssl_result = Some(HostUpdate {
                        running,
                        decrypting,
                        restart_required,
                    })
                })
            });
            app.choose(
                cx,
                "request-more",
                if i % 2 == 0 {
                    "添加 SSL 主机"
                } else {
                    "移除 SSL 主机"
                },
            );
            app.wait(cx, |s| {
                s.restart_required == restart_required
                    && app
                        .events
                        .borrow()
                        .iter()
                        .filter(|e| matches!(e, WorkspaceEvent::SettingsSaved { .. }))
                        .count()
                        == i + 1
            });
            cx.update_window(app.window, |_, w, cx| {
                w.render_frame(cx);
                let feedback = w.find("ssl-feedback");
                assert!(feedback.visible());
                assert_eq!(feedback.label(), Some(expected));
                println!(
                    "ssl-host step={} restart={} feedback={expected}",
                    i + 1,
                    restart_required
                );
            })
            .unwrap();
        }
    }

    #[gpui_kit::test]
    fn minimum_window_inspects_and_returns_to_selected_row(cx: &mut TestAppContext) {
        let app = Harness::sized(cx, 480., 320.);
        let mut row = proxy::mock::create_mock_traffic_records().remove(0);
        row.id = "compact".into();
        row.request.uri = format!("https://example.test/{}", "路径".repeat(1500));
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(row)));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.matched == 1);
        app.click(cx, "locale");
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let row = w.find("compact");
            assert!(row.visible() && row.bounds().right() <= px(480.));
        })
        .unwrap();
        app.click(cx, "compact");
        app.wait(cx, |s| s.ins.record.is_some());
        app.click(cx, "toggle-details");
        app.click(cx, "Request");
        app.click(cx, "toggle-details");
        app.click(cx, "filters");
        app.click(cx, "advanced");
        app.wait(cx, |s| {
            s.ins
                .library
                .results
                .choices
                .contains_key(&super::filters::Field::Protocol)
        });
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let value = app.view.read(cx).ins.library.results.choices
                [&super::filters::Field::Protocol][0]
                .0
                .clone();
            let id = format!("filter-Protocol-{value}");
            assert!(w.find(id.clone()).visible());
            w.click(id, cx);
        })
        .unwrap();
        app.click(cx, "apply-once");
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.find("compact").visible());
            assert_eq!(app.view.read(cx).ins.selected, "compact");
            assert_eq!(app.view.read(cx).ins.tab, 1);
            for id in [
                "run",
                "sessions-more",
                "traffic-query",
                "filters",
                "toggle-details",
                "clear",
            ] {
                let item = w.find(id);
                assert!(
                    item.visible() && item.bounds().right() <= px(480.),
                    "{id} {:?}",
                    item.bounds()
                );
            }
            w.click("sessions-more", cx);
            for label in ["Group by host", "Import HAR…", "Export HAR…"] {
                let item = w.within("popup-menu").find_by_label(label);
                assert!(
                    item.visible() && item.bounds().right() <= px(480.),
                    "{label} {:?}",
                    item.bounds()
                );
            }
        })
        .unwrap();
    }
    #[gpui_kit::test]
    fn proxy_scope_filters_compose_and_count_real_sessions(cx: &mut TestAppContext) {
        let app = Harness::new(cx);
        let store = &app.owner.state.traffic_store;
        let mut base = proxy::mock::create_mock_traffic_records().remove(0);
        base.request.host = Some("scope.example.test".into());
        base.request.uri = "https://scope.example.test/path".into();
        base.request.method = "GET".into();
        base.response.as_mut().unwrap().status_code = 201;
        base.metadata.tls_enabled = true;
        base.metadata.device_name = Some("Phone".into());
        base.metadata.device_id = Some("phone-1".into());
        base.metadata.source = proxy::TrafficSource::Tunnel;
        base.metadata.inspection_mode = Some(proxy::InspectionMode::HttpsMitm);
        base.set_source_app(proxy::SourceApp {
            name: Some("Browser".into()),
            bundle_id: Some("test.browser".into()),
            ..Default::default()
        });
        for i in 0..7 {
            let mut r = base.clone();
            r.id = format!("sample-{i}");
            match i {
                1 => {
                    r.metadata.source = proxy::TrafficSource::Proxy;
                    r.metadata.device_id = None;
                    r.metadata.device_name = None;
                }
                2 => r.metadata.device_id = Some("phone-2".into()),
                3 => r.metadata.source_app.as_mut().unwrap().bundle_id = Some("test.other".into()),
                4 => r.request.method = "POST".into(),
                5 => r.response.as_mut().unwrap().status_code = 404,
                6 => {
                    r.metadata.inspection_mode = None;
                    r.metadata.tls_enabled = false;
                }
                _ => {}
            }
            store
                .blocking_lock()
                .add_traffic_record(TrafficRecord::Proxy(Box::new(r)));
        }
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.matched == 7);
        app.click(cx, "sample-0");
        app.wait(cx, |s| s.ins.record.is_some());
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let row = w.find("sample-0");
            let title = row.label().unwrap();
            assert!(
                title.contains("🔓 HTTPS · MITM") && title.contains("Phone · phone-1 · Browser"),
                "{title}"
            );
        })
        .unwrap();
        app.click(cx, "filters");
        app.click(cx, "advanced");
        app.wait(cx, |s| s.ins.library.results.counts.contains_key(&0));
        for (ix, (field, value)) in [
            ("Source", "Tunnel"),
            ("Device", "phone-1"),
            ("App", "test.browser"),
            ("Method", "GET"),
            ("Status", "2xx"),
            ("Protocol", "HTTPS"),
        ]
        .into_iter()
        .enumerate()
        {
            app.click(cx, format!("filter-{field}-{value}"));
            app.wait(cx, |s| {
                s.ins.library.results.counts.get(&0) == Some(&(6 - ix)) && s.ins.matched == 7
            });
        }
        app.click(cx, "filter-Protocol-HTTP");
        app.click(cx, "apply-once");
        app.wait(cx, |s| s.ins.matched == 2);
        app.choose(cx, "sessions-more", "按主机分组");
        app.wait(cx, |s| s.ins.rows.len() == 4);
        app.click(cx, "group-scope.example.test");
        app.wait(cx, |s| s.ins.rows.len() == 1 && s.ins.matched == 2);
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert!(
                w.find("record-count")
                    .label()
                    .unwrap()
                    .starts_with("2/7 · ")
            );
        })
        .unwrap();
        base.id = "newer".into();
        store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(base)));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| {
            s.ins.matched == 3
                && s.ins.rows.len() == 1
                && s.ins.selected == "sample-0"
                && s.ins.record.is_some()
        });
        app.click(cx, "device-link");
        app.click(cx, "scope-name");
        cx.update_window(app.window, |_, w, cx| w.input("Lab", cx))
            .unwrap();
        app.click(cx, "save-scope");
        app.click(cx, "device-link");
        app.click(cx, "reset-filters");
        app.wait(cx, |s| s.ins.matched == 8);
        app.click(cx, "device-link");
        app.click(cx, "use-scope-Lab");
        app.wait(cx, |s| s.ins.matched == 5);
        app.click(cx, "forget-scope-Lab");
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.try_find("use-scope-Lab").is_none());
        })
        .unwrap();
        app.click(cx, "device-link");
        app.click(cx, "clear");
        app.click(cx, "confirm-clear");
        app.wait(cx, |s| {
            s.ins.matched == 0
                && s.ins.rows.is_empty()
                && s.ins.selected.is_empty()
                && s.ins.record.is_none()
        });
    }
    #[gpui_kit::test]
    fn proxy_tree_filter_and_body_modes_share_the_selected_session(cx: &mut TestAppContext) {
        let app = Harness::new(cx);
        let mut fixture = proxy::mock::create_mock_traffic_records().remove(0);
        fixture.request.host = Some("paging.example.test".into());
        let data = serde_json::json!({"a/b~":(0..101).collect::<Vec<_>>()}).to_string();
        fixture.request.body = Some(proxy::BodyRecord::new_text(data.clone(), false));
        let id = fixture.id.clone();
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(fixture)));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.len() == 1);
        app.click(cx, id.clone());
        app.wait(cx, |s| s.ins.record.is_some());
        app.choose(cx, "sessions-more", "按主机分组");
        app.wait(cx, |s| s.ins.rows.len() == 3);
        app.click(cx, "group-paging.example.test");
        app.wait(cx, |s| {
            s.ins.rows.len() == 1
                && s.ins.rows[0].record_type == "Group"
                && s.ins.selected == id
                && s.ins.selected_ix.is_none()
                && s.ins.record.is_some()
        });
        app.click(cx, "group-paging.example.test");
        app.wait(cx, |s| {
            s.ins.rows.len() == 3 && s.ins.rows[2].id == id && s.ins.selected_ix == Some(2)
        });
        app.dispatch(cx, DesktopCommand::ToggleTree);
        app.wait(cx, |s| s.ins.rows.len() == 1 && s.ins.rows[0].id == id);
        app.click(cx, "traffic-query");
        cx.update_window(app.window, |_, w, cx| w.input("unmatched.invalid", cx))
            .unwrap();
        app.wait(cx, |s| s.ins.rows.is_empty() && s.ins.selected == id);
        app.dispatch(cx, DesktopCommand::ClearSearch);
        app.wait(cx, |s| s.ins.rows.len() == 1 && s.ins.rows[0].id == id);
        app.click(cx, "Request");
        app.choose(cx, "body-format", "Pretty");
        app.wait(cx, |s| {
            s.ins.lines.iter().any(|line| line.contains("\"a/b~\": ["))
        });
        app.choose(cx, "body-format", "Raw");
        app.wait(cx, |s| s.ins.lines.iter().any(|line| line.as_ref() == data));
        app.choose(cx, "body-format", "Hex");
        app.wait(cx, |s| {
            s.ins
                .lines
                .iter()
                .any(|line| line.contains("7b 22 61 2f 62 7e"))
        });
        app.choose(cx, "body-format", "JSON");
        app.wait(cx, |s| s.ins.formatted.nodes.len() == 1);
        app.click(cx, "node-/a~1b~0");
        app.wait(cx, |s| {
            s.ins.formatted.nodes.len() == 100 && s.ins.formatted.more
        });
        app.click(cx, "next");
        app.wait(cx, |s| {
            s.ins.page == 1
                && s.ins.formatted.nodes.len() == 1
                && s.ins.formatted.nodes[0].0 == "/a~1b~0/100"
        });
        app.click(cx, "up");
        app.wait(cx, |s| {
            s.ins.page == 0 && s.ins.path.is_empty() && s.ins.formatted.nodes.len() == 1
        });
        app.click(cx, "toggle-find");
        app.click(cx, "body-query");
        cx.update_window(app.window, |_, w, cx| w.input("100", cx))
            .unwrap();
        app.click(cx, "find");
        app.wait(cx, |s| {
            s.ins.formatted.nodes.len() == 1
                && s.ins.formatted.nodes[0].0 == "/a~1b~0/100"
                && s.ins.selected == id
        });
    }

    #[gpui_kit::test]
    fn body_matches_move_across_pages_and_open_the_escaped_node(cx: &mut TestAppContext) {
        let app = Harness::new(cx);
        let mut record = proxy::mock::create_mock_traffic_records().remove(0);
        let id = record.id.clone();
        let json = serde_json::json!({"a/b~":vec!["findme";101]});
        record.request.body = Some(proxy::BodyRecord::new_text(json.to_string(), false));
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(record)));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.len() == 1);
        app.click(cx, id);
        app.wait(cx, |s| s.ins.record.is_some());
        app.click(cx, "Request");
        app.choose(cx, "body-format", "Raw");
        app.click(cx, "toggle-find");
        app.click(cx, "body-query");
        cx.update_window(app.window, |_, w, cx| w.input("findme", cx))
            .unwrap();
        app.click(cx, "find");
        app.wait(cx, |s| {
            s.ins.formatted.highlights.len() == 100 && s.ins.formatted.hits == 101
        });
        app.click(cx, "match-next");
        app.wait(cx, |s| s.ins.navigation.current == 1);
        app.click(cx, "match-prev");
        app.wait(cx, |s| s.ins.navigation.current == 0);
        app.choose(cx, "body-format", "JSON");
        app.wait(cx, |s| s.ins.formatted.nodes.len() == 100);
        app.click(cx, "match-prev");
        app.wait(cx, |s| {
            s.ins.page == 1 && s.ins.navigation.current == 100 && s.ins.formatted.nodes.len() == 1
        });
        app.click(cx, "match-next");
        app.wait(cx, |s| {
            s.ins.page == 0 && s.ins.navigation.current == 0 && s.ins.formatted.nodes.len() == 100
        });
        app.click(cx, "node-/a~1b~0/0");
        app.wait(cx, |s| {
            s.ins.path == "/a~1b~0/0"
                && s.ins.lines.iter().any(|line| line.as_ref() == "\"findme\"")
        });
    }

    #[gpui_kit::test]
    fn stored_ws_frames_survive_refresh_and_page_in_both_directions(cx: &mut TestAppContext) {
        let app = Harness::new(cx);
        let mut tracker = proxy::tunnel::WsConnectionTracker::new(
            "ws.example.test".into(),
            ([127, 0, 0, 1], 1234).into(),
            ([127, 0, 0, 1], 5678).into(),
            None,
        );
        tracker.observe(b"\x81\x85\x37\xfa\x21\x3d\x7f\x9f\x4d\x51\x58", true);
        tracker.observe(b"\x82\x02\x01\x02", false);
        for _ in 2..101 {
            tracker.observe(b"\x89\x00", false);
        }
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        tracker.finish(&tx);
        let record = rx.try_recv().unwrap();
        assert_eq!(record.ws_frames[0].payload_bytes, b"Hello");
        let id = record.id.clone();
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(record)));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.len() == 1);
        app.click(cx, id.clone());
        app.wait(cx, |s| s.ins.record.is_some());
        app.click(cx, "WS");
        let count_line = |s: &Workspace| {
            format!(
                "{} 101",
                s.t("Recorded WebSocket frames:", "已记录 WebSocket 帧：")
            )
        };
        let first = |s: &Workspace| {
            s.ins.tab == 5
                && s.ins.page == 0
                && s.ins.formatted.more
                && s.ins
                    .lines
                    .first()
                    .is_some_and(|line| line.as_ref() == count_line(s).as_str())
                && s.ins
                    .lines
                    .iter()
                    .any(|line| line.as_ref() == "#0  C → S  Text  5 B")
        };
        let assert_first_page = |s: &Workspace| {
            let lines = &s.ins.lines;
            let expected_count = count_line(s);
            assert_eq!(
                lines.first().map(|line| line.as_ref()),
                Some(expected_count.as_str())
            );
            let first_frame = lines
                .iter()
                .position(|line| line.as_ref() == "#0  C → S  Text  5 B")
                .expect("frame 0 must be visibly rendered after the summary");
            assert_eq!(
                lines.get(first_frame + 1).map(|line| line.as_ref()),
                Some("\"Hello\"")
            );
            let second_frame = lines
                .iter()
                .position(|line| line.as_ref() == "#1  S → C  Binary  2 B")
                .expect("frame 1 identity, direction, type and byte count");
            assert!(
                lines
                    .get(second_frame + 1)
                    .is_some_and(|line| line.contains("01 02"))
            );
            assert!(
                lines
                    .iter()
                    .any(|line| line.as_ref() == "#99  S → C  Ping  0 B")
            );
        };
        app.wait(cx, first);
        cx.update(|cx| assert_first_page(app.view.read(cx)));
        app.click(cx, "next");
        app.wait(cx, |s| {
            s.ins.page == 1
                && !s.ins.formatted.more
                && s.ins
                    .lines
                    .first()
                    .is_some_and(|line| line.as_ref() == count_line(s).as_str())
                && s.ins
                    .lines
                    .iter()
                    .any(|line| line.as_ref() == "#100  S → C  Ping  0 B")
        });
        cx.update(|cx| {
            let s = app.view.read(cx);
            let expected_count = count_line(s);
            assert_eq!(
                s.ins.lines.first().map(|line| line.as_ref()),
                Some(expected_count.as_str())
            );
            assert!(
                s.ins
                    .lines
                    .iter()
                    .any(|line| line.as_ref() == "#100  S → C  Ping  0 B")
            );
            assert!(!s.ins.formatted.more);
        });
        app.click(cx, "prev");
        app.wait(cx, first);
        cx.update(|cx| assert_first_page(app.view.read(cx)));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.selected == id && first(s));
        cx.update(|cx| assert_first_page(app.view.read(cx)));
    }

    fn synthetic_http_200(id: &str) -> proxy::TrafficRecord {
        let mut record = proxy::mock::create_mock_traffic_records().remove(0);
        record.id = id.to_owned();
        record.metadata.http_version = "HTTP/1.1".into();
        record.request.method = "GET".into();
        record.request.headers.clear();
        let response = record.response.as_mut().expect("synthetic HTTP response");
        response.status_code = 200;
        response.headers.clear();
        response.body = Some(proxy::BodyRecord::new_text(
            "HTTP-200-ONLY-4C3A".into(),
            false,
        ));
        response.content_length = Some(18);
        record
    }

    fn synthetic_ws_record(id: &str) -> proxy::TrafficRecord {
        let mut tracker = proxy::tunnel::WsConnectionTracker::new(
            "ws.example.test".into(),
            ([127, 0, 0, 1], 1234).into(),
            ([127, 0, 0, 1], 5678).into(),
            None,
        );
        tracker.observe(b"\x81\x85\x37\xfa\x21\x3d\x7f\x9f\x4d\x51\x58", true);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        tracker.finish(&tx);
        let mut record = rx.try_recv().expect("synthetic WebSocket record");
        record.id = id.to_owned();
        record
    }

    fn assert_painted_response_body(w: &Window, marker: &str) {
        use gpui_kit::base::test_support::texts;

        let response_tab = w.find("Response");
        let source = w.find("body-source");
        let pane = w.find("response-detail-pane");
        let source_id = ElementId::from("body-source");
        let painted: Vec<_> = texts(w)
            .into_iter()
            .filter(|text| text.text().contains(marker) && text.path().contains(&source_id))
            .collect();
        let viewport = Bounds {
            origin: point(px(0.), px(0.)),
            size: w.viewport_size(),
        };
        let visible_left = pane.bounds().left().max(viewport.left());
        let visible_top = pane.bounds().top().max(viewport.top());
        let visible_right = pane.bounds().right().min(viewport.right());
        let visible_bottom = pane.bounds().bottom().min(viewport.bottom());

        assert!(response_tab.visible());
        assert!(source.visible());
        assert!(pane.visible());
        assert_eq!(
            painted.len(),
            1,
            "response marker must be painted once; source={:?}, pane={:?}, text={:?}",
            source.bounds(),
            pane.bounds(),
            texts(w)
                .into_iter()
                .map(|text| (text.text().to_owned(), text.path().to_vec()))
                .collect::<Vec<_>>()
        );
        assert!(painted[0].visible(), "response marker is clipped");
        let bounds = painted[0].bounds();
        assert!(bounds.left() >= visible_left && bounds.right() <= visible_right);
        assert!(bounds.top() >= visible_top && bounds.bottom() <= visible_bottom);
    }

    #[gpui_kit::test]
    fn ws_tab_returns_to_http_response_and_manual_ws_selection_survives_refresh_at_both_widths(
        cx: &mut TestAppContext,
    ) {
        let ws_id = "synthetic-ws-for-http-switch";
        let http_id = "synthetic-http-after-ws";
        let wide = Harness::new(cx);
        let wide_store = &wide.owner.state.traffic_store;
        wide_store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(synthetic_ws_record(ws_id))));
        wide_store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(synthetic_http_200(http_id))));
        wide.dispatch(cx, DesktopCommand::Refresh);
        wide.wait(cx, |s| s.ins.rows.len() == 2);
        wide.click(cx, ws_id);
        wide.wait(cx, |s| s.ins.selected == ws_id);
        wide.click(cx, "WS");
        wide.wait(cx, |s| {
            s.ins.tab == 5 && s.ins.lines.iter().any(|line| line.contains("#0  C → S"))
        });
        wide.click(cx, http_id);
        wide.wait(cx, |s| {
            s.ins.selected == http_id
                && s.ins.tab == 2
                && s.ins.record.is_some()
                && s.ins
                    .lines
                    .iter()
                    .any(|line| line.contains("HTTP-200-ONLY-4C3A"))
                && !s.ins.lines.iter().any(|line| line.contains("#0  C → S"))
        });
        cx.update_window(wide.window, |_, w, cx| {
            w.render_frame(cx);
            assert_painted_response_body(w, "HTTP-200-ONLY-4C3A");
        })
        .unwrap();
        cx.update(|cx| {
            let state = wide.view.read(cx);
            let record = state
                .ins
                .record
                .as_ref()
                .and_then(|record| record.as_proxy());
            assert_eq!(
                state.ins.tab, 2,
                "ordinary response did not auto-select Response"
            );
            assert_eq!(
                record.and_then(|record| record.response.as_ref().map(|r| r.status_code)),
                Some(200)
            );
            assert!(
                state
                    .ins
                    .lines
                    .iter()
                    .any(|line| line.contains("HTTP-200-ONLY-4C3A"))
            );
        });
        wide.click(cx, ws_id);
        wide.wait(cx, |s| s.ins.selected == ws_id);
        wide.click(cx, "WS");
        wide.wait(cx, |s| {
            s.ins.tab == 5 && s.ins.lines.iter().any(|line| line.contains("#0  C → S"))
        });
        wide.dispatch(cx, DesktopCommand::Refresh);
        wide.wait(cx, |s| {
            s.ins.selected == ws_id
                && s.ins.tab == 5
                && s.ins.lines.iter().any(|line| line.contains("#0  C → S"))
        });
        cx.update(|cx| {
            let state = wide.view.read(cx);
            assert_eq!(
                state.ins.tab, 5,
                "late refresh replaced the manually selected WS page"
            );
            assert!(
                state
                    .ins
                    .lines
                    .iter()
                    .any(|line| line.contains("#0  C → S"))
            );
        });

        let narrow = Harness::sized(cx, 800., 480.);
        let narrow_store = &narrow.owner.state.traffic_store;
        narrow_store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(synthetic_ws_record(ws_id))));
        narrow_store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(synthetic_http_200(http_id))));
        narrow.dispatch(cx, DesktopCommand::Refresh);
        narrow.wait(cx, |s| s.ins.rows.len() == 2);
        narrow.click(cx, ws_id);
        narrow.wait(cx, |s| s.ins.selected == ws_id && s.ins.record.is_some());
        narrow.click(cx, "WS");
        narrow.wait(cx, |s| {
            s.ins.tab == 5 && s.ins.lines.iter().any(|line| line.contains("#0  C → S"))
        });
        narrow.click(cx, http_id);
        narrow.wait(cx, |s| {
            s.ins.selected == http_id
                && s.ins.record.is_some()
                && s.ins.tab == 2
                && s.ins
                    .lines
                    .iter()
                    .any(|line| line.contains("HTTP-200-ONLY-4C3A"))
                && !s.ins.lines.iter().any(|line| line.contains("#0  C → S"))
        });
        cx.update_window(narrow.window, |_, w, cx| {
            w.render_frame(cx);
            assert_painted_response_body(w, "HTTP-200-ONLY-4C3A");
        })
        .unwrap();
        cx.update(|cx| {
            let state = narrow.view.read(cx);
            let record = state
                .ins
                .record
                .as_ref()
                .and_then(|record| record.as_proxy());
            assert_eq!(state.ins.selected, http_id);
            assert_eq!(state.ins.tab, 2);
            assert_eq!(
                record.and_then(|record| record
                    .response
                    .as_ref()
                    .map(|response| response.status_code)),
                Some(200)
            );
            assert!(
                state
                    .ins
                    .lines
                    .iter()
                    .any(|line| line.contains("HTTP-200-ONLY-4C3A"))
            );
            assert!(
                !state
                    .ins
                    .lines
                    .iter()
                    .any(|line| line.contains("#0  C → S"))
            );
        });
        narrow.click(cx, ws_id);
        narrow.wait(cx, |s| s.ins.selected == ws_id);
        narrow.click(cx, "WS");
        narrow.wait(cx, |s| {
            s.ins.tab == 5 && s.ins.lines.iter().any(|line| line.contains("#0  C → S"))
        });
        narrow.dispatch(cx, DesktopCommand::Refresh);
        narrow.wait(cx, |s| {
            s.ins.selected == ws_id
                && s.ins.tab == 5
                && s.ins.lines.iter().any(|line| line.contains("#0  C → S"))
        });
        cx.update(|cx| {
            let state = narrow.view.read(cx);
            assert_eq!(state.ins.tab, 5);
            assert!(
                state
                    .ins
                    .lines
                    .iter()
                    .any(|line| line.contains("#0  C → S"))
            );
        });
    }

    #[gpui_kit::test]
    fn save_notes_and_tags_without_clobbering_each_other(cx: &mut TestAppContext) {
        let app = Harness::new(cx);
        let fixture = proxy::mock::create_mock_traffic_records().remove(0);
        let id = fixture.id.clone();
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(fixture)));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.len() == 1);
        app.click(cx, id);
        app.wait(cx, |s| s.ins.record.is_some());
        app.choose(cx, "request-more", "标签");
        cx.update_window(app.window, |_, w, cx| {
            app.view
                .read(cx)
                .tags
                .clone()
                .update(cx, |n, cx| n.set_value("", w, cx));
        })
        .unwrap();
        app.click(cx, "edit-tags");
        cx.update_window(app.window, |_, w, cx| w.input("alpha, beta", cx))
            .unwrap();
        app.click(cx, "save");
        app.wait(cx, |s| {
            s.ins
                .record
                .as_ref()
                .and_then(|r| r.as_proxy())
                .is_some_and(|p| p.metadata.tags == ["alpha", "beta"])
        });
        app.choose(cx, "request-more", "备注");
        cx.update_window(app.window, |_, w, cx| {
            app.view
                .read(cx)
                .notes
                .clone()
                .update(cx, |n, cx| n.set_value("备注", w, cx));
        })
        .unwrap();
        app.click(cx, "save");
        app.wait(cx, |s| {
            s.ins
                .record
                .as_ref()
                .and_then(|r| r.as_proxy())
                .is_some_and(|p| {
                    p.metadata.notes.as_deref() == Some("备注")
                        && p.metadata.tags == ["alpha", "beta"]
                })
        });
        cx.update_window(app.window, |_, w, cx| {
            app.view
                .read(cx)
                .notes
                .clone()
                .update(cx, |n, cx| n.set_value("", w, cx));
        })
        .unwrap();
        app.click(cx, "save");
        app.wait(cx, |s| {
            s.ins
                .record
                .as_ref()
                .and_then(|r| r.as_proxy())
                .is_some_and(|p| p.metadata.notes.is_none() && p.metadata.tags == ["alpha", "beta"])
        });
    }

    #[gpui_kit::test]
    fn same_host_a_b_a_switches_keep_unsaved_fields_and_explicit_clear_is_scoped(
        cx: &mut TestAppContext,
    ) {
        let app = Harness::new(cx);
        let host = "draft-same-host.invalid";
        let mut record_a = proxy::mock::create_mock_traffic_records().remove(0);
        let mut record_b = proxy::mock::create_mock_traffic_records().remove(0);
        record_a.id = "draft-same-host-a".into();
        record_a.request.host = Some(host.into());
        record_a.request.uri = format!("https://{host}/a");
        record_a.metadata.notes = Some("stored note A".into());
        record_a.metadata.tags = vec!["stored tag A".into()];
        record_b.id = "draft-same-host-b".into();
        record_b.request.host = Some(host.into());
        record_b.request.uri = format!("https://{host}/b");
        record_b.metadata.notes = Some("stored note B".into());
        record_b.metadata.tags = vec!["stored tag B".into()];
        let id_a = record_a.id.clone();
        let id_b = record_b.id.clone();
        {
            let mut store = app.owner.state.traffic_store.blocking_lock();
            store.add_traffic_record(TrafficRecord::Proxy(Box::new(record_a)));
            store.add_traffic_record(TrafficRecord::Proxy(Box::new(record_b)));
        }
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| {
            s.ins.rows.iter().any(|row| row.id == id_a)
                && s.ins.rows.iter().any(|row| row.id == id_b)
        });

        app.click(cx, id_a.clone());
        app.wait(cx, |s| s.ins.selected == id_a && s.ins.record.is_some());
        app.choose(cx, "request-more", "备注");
        cx.update_window(app.window, |_, w, cx| {
            app.view
                .read(cx)
                .notes
                .clone()
                .update(cx, |notes, cx| notes.set_value("draft note A", w, cx));
        })
        .unwrap();
        app.choose(cx, "request-more", "标签");
        cx.update_window(app.window, |_, w, cx| {
            app.view
                .read(cx)
                .tags
                .clone()
                .update(cx, |tags, cx| tags.set_value("draft tag A", w, cx));
        })
        .unwrap();

        app.click(cx, id_b.clone());
        app.wait(cx, |s| s.ins.selected == id_b && s.ins.record.is_some());
        cx.update(|cx| {
            let view = app.view.read(cx);
            assert_eq!(view.notes.read(cx).value(), "stored note B");
            assert_eq!(view.tags.read(cx).value(), "stored tag B");
        });
        app.choose(cx, "request-more", "备注");
        cx.update_window(app.window, |_, w, cx| {
            app.view
                .read(cx)
                .notes
                .clone()
                .update(cx, |notes, cx| notes.set_value("draft note B", w, cx));
        })
        .unwrap();
        app.choose(cx, "request-more", "标签");
        cx.update_window(app.window, |_, w, cx| {
            app.view
                .read(cx)
                .tags
                .clone()
                .update(cx, |tags, cx| tags.set_value("draft tag B", w, cx));
        })
        .unwrap();

        for next in [&id_a, &id_b, &id_a] {
            app.click(cx, next.to_owned());
            app.wait(cx, |s| {
                s.ins.selected.as_str() == next.as_str() && s.ins.record.is_some()
            });
            cx.update(|cx| {
                let view = app.view.read(cx);
                let (note, tag) = if next == &id_a {
                    ("draft note A", "draft tag A")
                } else {
                    ("draft note B", "draft tag B")
                };
                assert_eq!(view.notes.read(cx).value(), note);
                assert_eq!(view.tags.read(cx).value(), tag);
            });
        }

        let before_clear_a = app
            .owner
            .state
            .traffic_store
            .blocking_lock()
            .get_by_id(&id_a)
            .and_then(|record| {
                record
                    .as_proxy()
                    .map(|proxy| (proxy.metadata.notes.clone(), proxy.metadata.tags.clone()))
            });
        assert_eq!(
            before_clear_a,
            Some((Some("stored note A".into()), vec!["stored tag A".into()]))
        );
        let before_clear_b = app
            .owner
            .state
            .traffic_store
            .blocking_lock()
            .get_by_id(&id_b)
            .and_then(|record| {
                record
                    .as_proxy()
                    .map(|proxy| (proxy.metadata.notes.clone(), proxy.metadata.tags.clone()))
            });
        assert_eq!(
            before_clear_b,
            Some((Some("stored note B".into()), vec!["stored tag B".into()]))
        );

        app.choose(cx, "request-more", "备注");
        cx.update_window(app.window, |_, w, cx| {
            app.view
                .read(cx)
                .notes
                .clone()
                .update(cx, |notes, cx| notes.set_value("", w, cx));
        })
        .unwrap();
        app.click(cx, "save");
        app.wait(cx, |s| {
            s.ins
                .record
                .as_deref()
                .and_then(TrafficRecord::as_proxy)
                .is_some_and(|record| record.id == id_a && record.metadata.notes.is_none())
        });
        app.choose(cx, "request-more", "标签");
        cx.update_window(app.window, |_, w, cx| {
            app.view
                .read(cx)
                .tags
                .clone()
                .update(cx, |tags, cx| tags.set_value("", w, cx));
        })
        .unwrap();
        app.click(cx, "save");
        app.wait(cx, |s| {
            s.ins
                .record
                .as_deref()
                .and_then(TrafficRecord::as_proxy)
                .is_some_and(|record| record.id == id_a && record.metadata.tags.is_empty())
        });

        let stored_a = app
            .owner
            .state
            .traffic_store
            .blocking_lock()
            .get_by_id(&id_a)
            .and_then(|record| {
                record
                    .as_proxy()
                    .map(|proxy| (proxy.metadata.notes.clone(), proxy.metadata.tags.clone()))
            });
        let stored_b = app
            .owner
            .state
            .traffic_store
            .blocking_lock()
            .get_by_id(&id_b)
            .and_then(|record| {
                record
                    .as_proxy()
                    .map(|proxy| (proxy.metadata.notes.clone(), proxy.metadata.tags.clone()))
            });
        assert_eq!(stored_a, Some((None, Vec::new())));
        assert_eq!(
            stored_b,
            Some((Some("stored note B".into()), vec!["stored tag B".into()]))
        );
        cx.update(|cx| {
            let view = app.view.read(cx);
            assert_eq!(view.ins.selected, id_a);
            assert_eq!(view.notes.read(cx).value(), "");
            assert_eq!(view.tags.read(cx).value(), "");
        });
    }

    #[gpui_kit::test]
    fn newer_note_edit_during_save_is_not_marked_saved_by_older_receipt(cx: &mut TestAppContext) {
        let app = Harness::new(cx);
        let id = "edit-during-note-save".to_owned();
        let mut record = proxy::mock::create_mock_traffic_records().remove(0);
        record.id = id.clone();
        record.metadata.notes = Some("stored note".into());
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(record)));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.iter().any(|row| row.id == id));
        app.click(cx, id.clone());
        app.wait(cx, |s| s.ins.selected == id && s.ins.record.is_some());
        app.choose(cx, "request-more", "备注");
        cx.update_window(app.window, |_, w, cx| {
            app.view
                .read(cx)
                .notes
                .clone()
                .update(cx, |notes, cx| notes.set_value("version one", w, cx));
        })
        .unwrap();

        let pause = super::annotation_drafts::ReceiptPause::default();
        let (dataset, instance) = cx.update(|cx| {
            let view = app.view.read(cx);
            (view.ins.dataset, view.ins.annotation_instance)
        });
        app.view.update(cx, |view, _| {
            view.ins.annotation_receipt_pauses.insert(
                (
                    dataset,
                    id.clone(),
                    instance,
                    super::annotation_drafts::Field::Notes,
                ),
                pause.clone(),
            );
        });
        app.click(cx, "save");
        app.wait(cx, |_| pause.reached());
        let stored_after_first_save = app
            .owner
            .state
            .traffic_store
            .blocking_lock()
            .get_by_id(&id)
            .and_then(|record| {
                record
                    .as_proxy()
                    .and_then(|proxy| proxy.metadata.notes.clone())
            });
        assert_eq!(stored_after_first_save.as_deref(), Some("version one"));

        cx.update_window(app.window, |_, w, cx| {
            let focus = app.view.read(cx).notes.focus_handle(cx);
            w.focus(&focus, cx);
            w.press("secondary-a", cx);
            w.input("version two", cx);
        })
        .unwrap();
        app.wait(cx, |s| {
            s.ins
                .annotation_drafts
                .get(
                    dataset,
                    &id,
                    instance,
                    super::annotation_drafts::Field::Notes,
                )
                .is_some_and(|draft| draft.text == "version two")
        });
        let newer_revision = cx.update(|cx| {
            let view = app.view.read(cx);
            view.ins
                .annotation_drafts
                .get(
                    dataset,
                    &id,
                    instance,
                    super::annotation_drafts::Field::Notes,
                )
                .expect("new edit remains a draft")
                .revision
        });

        pause.release();
        app.wait(cx, |s| {
            !s.ins.annotation_drafts.is_in_flight(
                dataset,
                &id,
                instance,
                super::annotation_drafts::Field::Notes,
            )
        });
        cx.update(|cx| {
            let view = app.view.read(cx);
            let draft = view
                .ins
                .annotation_drafts
                .get(
                    dataset,
                    &id,
                    instance,
                    super::annotation_drafts::Field::Notes,
                )
                .expect("older receipt must retain the newer edit");
            assert_eq!(draft.text, "version two");
            assert_eq!(draft.revision, newer_revision);
            assert_eq!(
                view.ins
                    .annotation_drafts
                    .status(
                        dataset,
                        &id,
                        instance,
                        super::annotation_drafts::Field::Notes,
                    )
                    .map(|(_, chinese)| chinese),
                Some("有未保存的更改")
            );
            assert_eq!(view.notes.read(cx).value(), "version two");
            assert_eq!(
                view.ins.annotation_feedback
                    [super::annotation_drafts::AnnotationDrafts::field_index(
                        super::annotation_drafts::Field::Notes
                    )],
                None
            );
        });
        let stored_after_older_receipt = app
            .owner
            .state
            .traffic_store
            .blocking_lock()
            .get_by_id(&id)
            .and_then(|record| {
                record
                    .as_proxy()
                    .and_then(|proxy| proxy.metadata.notes.clone())
            });
        assert_eq!(stored_after_older_receipt.as_deref(), Some("version one"));

        app.click(cx, "save");
        app.wait(cx, |s| {
            s.ins
                .record
                .as_deref()
                .and_then(TrafficRecord::as_proxy)
                .is_some_and(|record| {
                    record.id == id && record.metadata.notes.as_deref() == Some("version two")
                })
                && s.ins
                    .annotation_drafts
                    .get(
                        dataset,
                        &id,
                        instance,
                        super::annotation_drafts::Field::Notes,
                    )
                    .is_none()
        });
        cx.update(|cx| {
            let view = app.view.read(cx);
            assert_eq!(view.notes.read(cx).value(), "version two");
            assert_eq!(
                view.ins.annotation_feedback
                    [super::annotation_drafts::AnnotationDrafts::field_index(
                        super::annotation_drafts::Field::Notes
                    )]
                .as_deref(),
                Some("已保存")
            );
        });
    }

    #[gpui_kit::test]
    fn explicit_tag_save_commit_failure_keeps_draft_error_and_same_record_retry(
        cx: &mut TestAppContext,
    ) {
        let app = Harness::new(cx);
        let storage = Arc::new(
            app.runtime
                .block_on(proxy::TrafficStorage::memory_for_tests(8)),
        );
        app.runtime
            .block_on(storage.install_deferred_annotation_commit_failure_for_tests())
            .expect("install synthetic deferred COMMIT failure");
        app.owner
            .state
            .service
            .blocking_lock()
            .set_proxy_storage_for_tests(Some(storage.clone()));

        let mut fixture = proxy::mock::create_mock_traffic_records().remove(0);
        fixture.id = "explicit-save-commit-failure".into();
        fixture.metadata.tags = vec!["before-tag".into()];
        fixture.metadata.notes = Some("before-note".into());
        let id = fixture.id.clone();
        let instance = proxy::TrafficStorage::new_record_instance().expect("fixture identity");
        app.runtime.block_on(async {
            assert!(
                storage
                    .reserve_record_instance(&id, instance)
                    .await
                    .expect("reserve identity")
            );
            storage
                .save_with_instance(&fixture, instance)
                .await
                .expect("seed isolated SQL row");
        });
        let epoch = app
            .owner
            .state
            .traffic_store
            .blocking_lock()
            .publication_epoch();
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_publication(qianlier::model::traffic::TrafficPublication::tracked(
                TrafficRecord::Proxy(Box::new(fixture)),
                Some(instance),
                &epoch,
            ));
        app.dispatch(cx, DesktopCommand::Refresh);
        eprintln!("stage=wait-row");
        app.wait(cx, |s| s.ins.rows.iter().any(|row| row.id == id));
        eprintln!("stage=row-ready");
        app.click(cx, id.clone());
        eprintln!("stage=wait-detail");
        app.wait(cx, |s| {
            s.ins.record.is_some() && s.ins.annotation_instance == Some(instance)
        });
        eprintln!("stage=detail-ready");
        app.choose(cx, "request-more", "标签");
        cx.update_window(app.window, |_, w, cx| {
            app.view
                .read(cx)
                .tags
                .clone()
                .update(cx, |tags, cx| tags.set_value("", w, cx));
        })
        .unwrap();
        app.click(cx, "edit-tags");
        cx.update_window(app.window, |_, w, cx| w.input("after-tag", cx))
            .unwrap();
        let sql_before_save = app
            .runtime
            .block_on(storage.get(&id))
            .expect("read SQL before explicit tag Save")
            .expect("seed row remains");
        assert_eq!(sql_before_save.metadata.tags, vec!["before-tag"]);
        assert_eq!(
            sql_before_save.metadata.notes.as_deref(),
            Some("before-note")
        );
        let dataset = cx.update(|cx| app.view.read(cx).ins.dataset);
        let notifications_before = cx.update(|cx| app.view.read(cx).notifications.event_count());
        app.click(cx, "save");
        eprintln!("stage=wait-failure-feedback");
        app.wait(cx, |s| {
            let index = super::annotation_drafts::AnnotationDrafts::field_index(
                super::annotation_drafts::Field::Tags,
            );
            s.ins.annotation_feedback[index]
                .as_deref()
                .is_some_and(|text| text.contains("Couldn’t save") || text.contains("保存失败"))
                && !s.ins.annotation_drafts.is_in_flight(
                    dataset,
                    &id,
                    Some(instance),
                    super::annotation_drafts::Field::Tags,
                )
        });
        eprintln!("stage=failure-feedback-ready");
        let (draft, feedback, selected, detail_id, notifications_after) = cx.update(|cx| {
            let s = app.view.read(cx);
            let index = super::annotation_drafts::AnnotationDrafts::field_index(
                super::annotation_drafts::Field::Tags,
            );
            (
                s.tags.read(cx).value().to_string(),
                s.ins.annotation_feedback[index].clone(),
                s.ins.selected.clone(),
                s.ins
                    .record
                    .as_deref()
                    .and_then(TrafficRecord::as_proxy)
                    .map(|record| record.id.clone()),
                s.notifications.event_count(),
            )
        });
        assert_eq!(draft, "after-tag");
        assert!(
            feedback
                .as_deref()
                .is_some_and(|text| text.contains("Couldn’t save") || text.contains("保存失败"))
        );
        assert_eq!(selected, id);
        assert_eq!(detail_id.as_deref(), Some("explicit-save-commit-failure"));
        assert_eq!(
            notifications_after, notifications_before,
            "failed save must not emit a success notification"
        );
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let feedback = w
                .try_find("annotation-feedback")
                .expect("visible error node");
            assert!(feedback.visible());
            let label = feedback.label().unwrap_or_default();
            assert!(label.contains("Couldn’t save") || label.contains("保存失败"));
        })
        .unwrap();
        let sql_after_failure = app
            .runtime
            .block_on(storage.get(&id))
            .expect("read SQL after commit failure")
            .expect("row remains");
        assert_eq!(sql_after_failure.metadata.tags, vec!["before-tag"]);
        assert_eq!(
            sql_after_failure.metadata.notes.as_deref(),
            Some("before-note")
        );
        let memory_after_failure = app
            .owner
            .state
            .traffic_store
            .blocking_lock()
            .get_by_id(&id)
            .expect("Store row remains");
        assert_eq!(
            memory_after_failure.as_proxy().unwrap().metadata.tags,
            vec!["before-tag"]
        );
        assert_eq!(
            memory_after_failure
                .as_proxy()
                .unwrap()
                .metadata
                .notes
                .as_deref(),
            Some("before-note")
        );

        app.runtime
            .block_on(storage.remove_deferred_annotation_commit_failure_for_tests())
            .expect("remove synthetic failure for retry");
        app.click(cx, "save");
        eprintln!("stage=wait-retry-success");
        app.wait(cx, |s| {
            s.ins
                .record
                .as_deref()
                .and_then(TrafficRecord::as_proxy)
                .is_some_and(|record| record.id == id && record.metadata.tags == ["after-tag"])
        });
        eprintln!("stage=retry-success-ready");
        let sql_after_retry = app
            .runtime
            .block_on(storage.get(&id))
            .expect("read SQL after retry")
            .expect("row remains");
        assert_eq!(sql_after_retry.metadata.tags, vec!["after-tag"]);
        assert_eq!(
            sql_after_retry.metadata.notes.as_deref(),
            Some("before-note")
        );
        let memory_after_retry = app
            .owner
            .state
            .traffic_store
            .blocking_lock()
            .get_by_id(&id)
            .expect("Store row after retry");
        assert_eq!(
            memory_after_retry.as_proxy().unwrap().metadata.tags,
            vec!["after-tag"]
        );
        assert_eq!(
            memory_after_retry
                .as_proxy()
                .unwrap()
                .metadata
                .notes
                .as_deref(),
            Some("before-note")
        );
        cx.update(|cx| {
            let s = app.view.read(cx);
            let index = super::annotation_drafts::AnnotationDrafts::field_index(
                super::annotation_drafts::Field::Tags,
            );
            assert!(
                s.ins.annotation_feedback[index]
                    .as_deref()
                    .is_some_and(|text| text == "Saved" || text == "已保存")
            );
        });
    }

    #[gpui_kit::test]
    fn explicit_notes_save_commit_failure_keeps_draft_and_same_record_retry_reads_back(
        cx: &mut TestAppContext,
    ) {
        let app = Harness::new(cx);
        let storage = Arc::new(
            app.runtime
                .block_on(proxy::TrafficStorage::memory_for_tests(8)),
        );
        app.runtime
            .block_on(storage.install_deferred_annotation_commit_failure_for_tests())
            .expect("install synthetic deferred COMMIT failure");
        app.owner
            .state
            .service
            .blocking_lock()
            .set_proxy_storage_for_tests(Some(storage.clone()));

        let mut fixture = proxy::mock::create_mock_traffic_records().remove(0);
        fixture.id = "explicit-note-commit-failure".into();
        fixture.metadata.notes = Some("before-note".into());
        fixture.metadata.tags = vec!["kept-tag".into()];
        let id = fixture.id.clone();
        let instance = proxy::TrafficStorage::new_record_instance().expect("fixture identity");
        app.runtime.block_on(async {
            assert!(
                storage
                    .reserve_record_instance(&id, instance)
                    .await
                    .expect("reserve")
            );
            storage
                .save_with_instance(&fixture, instance)
                .await
                .expect("seed SQL row");
        });
        let epoch = app
            .owner
            .state
            .traffic_store
            .blocking_lock()
            .publication_epoch();
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_publication(qianlier::model::traffic::TrafficPublication::tracked(
                TrafficRecord::Proxy(Box::new(fixture)),
                Some(instance),
                &epoch,
            ));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.iter().any(|row| row.id == id));
        app.click(cx, id.clone());
        app.wait(cx, |s| {
            s.ins.record.is_some() && s.ins.annotation_instance == Some(instance)
        });
        app.choose(cx, "request-more", "备注");
        app.wait(cx, |s| s.ins.tab == 7);
        cx.update_window(app.window, |_, w, cx| {
            let focus = app.view.read(cx).notes.focus_handle(cx);
            w.focus(&focus, cx);
            w.press("secondary-a", cx);
            w.input("after-note", cx);
        })
        .unwrap();
        let sql_before_save = app
            .runtime
            .block_on(storage.get(&id))
            .expect("read before Save")
            .expect("seed row");
        assert_eq!(
            sql_before_save.metadata.notes.as_deref(),
            Some("before-note")
        );
        app.click(cx, "save");
        app.wait(cx, |s| {
            s.ins.annotation_feedback[super::annotation_drafts::AnnotationDrafts::field_index(
                super::annotation_drafts::Field::Notes,
            )]
            .as_deref()
            .is_some_and(|text| text.contains("保存失败") || text.contains("Couldn’t save"))
        });
        let failed_sql = app
            .runtime
            .block_on(storage.get(&id))
            .expect("read failed SQL")
            .expect("row remains");
        assert_eq!(failed_sql.metadata.notes.as_deref(), Some("before-note"));
        assert_eq!(failed_sql.metadata.tags, vec!["kept-tag"]);
        let failed_store = app
            .owner
            .state
            .traffic_store
            .blocking_lock()
            .get_by_id(&id)
            .expect("Store row remains");
        assert_eq!(
            failed_store
                .as_proxy()
                .and_then(|r| r.metadata.notes.as_deref()),
            Some("before-note")
        );
        assert_eq!(
            failed_store.as_proxy().map(|r| r.metadata.tags.clone()),
            Some(vec!["kept-tag".into()])
        );
        cx.update(|cx| assert_eq!(app.view.read(cx).notes.read(cx).value(), "after-note"));

        app.runtime
            .block_on(storage.remove_deferred_annotation_commit_failure_for_tests())
            .expect("remove failure");
        app.click(cx, "save");
        app.wait(cx, |s| {
            s.ins
                .record
                .as_deref()
                .and_then(TrafficRecord::as_proxy)
                .is_some_and(|record| {
                    record.id == id && record.metadata.notes.as_deref() == Some("after-note")
                })
        });
        let retried_sql = app
            .runtime
            .block_on(storage.get(&id))
            .expect("read retry SQL")
            .expect("row remains");
        assert_eq!(retried_sql.metadata.notes.as_deref(), Some("after-note"));
        assert_eq!(retried_sql.metadata.tags, vec!["kept-tag"]);
        let retried_store = app
            .owner
            .state
            .traffic_store
            .blocking_lock()
            .get_by_id(&id)
            .expect("Store row after retry");
        assert_eq!(
            retried_store
                .as_proxy()
                .and_then(|r| r.metadata.notes.as_deref()),
            Some("after-note")
        );
        assert_eq!(
            retried_store.as_proxy().map(|r| r.metadata.tags.clone()),
            Some(vec!["kept-tag".into()])
        );
    }

    #[gpui_kit::test]
    fn same_id_storage_handle_replacement_does_not_cross_write_explicit_note_save(
        cx: &mut TestAppContext,
    ) {
        let app = Harness::new(cx);
        let storage_a = Arc::new(
            app.runtime
                .block_on(proxy::TrafficStorage::memory_for_tests(8)),
        );
        let storage_b = Arc::new(
            app.runtime
                .block_on(proxy::TrafficStorage::memory_for_tests(8)),
        );
        let id = "same-id-different-test-databases".to_owned();
        let mut record_a = proxy::mock::create_mock_traffic_records().remove(0);
        record_a.id = id.clone();
        record_a.metadata.notes = Some("database-A-before".into());
        let mut record_b = record_a.clone();
        record_b.metadata.notes = Some("database-B-before".into());
        let instance_a = proxy::TrafficStorage::new_record_instance().expect("A token");
        let instance_b = proxy::TrafficStorage::new_record_instance().expect("B token");
        app.runtime.block_on(async {
            assert!(
                storage_a
                    .reserve_record_instance(&id, instance_a)
                    .await
                    .expect("reserve A")
            );
            storage_a
                .save_with_instance(&record_a, instance_a)
                .await
                .expect("seed A");
            assert!(
                storage_b
                    .reserve_record_instance(&id, instance_b)
                    .await
                    .expect("reserve B")
            );
            storage_b
                .save_with_instance(&record_b, instance_b)
                .await
                .expect("seed B");
        });
        app.owner
            .state
            .service
            .blocking_lock()
            .set_proxy_storage_for_tests(Some(storage_a.clone()));
        let epoch = app
            .owner
            .state
            .traffic_store
            .blocking_lock()
            .publication_epoch();
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_publication(qianlier::model::traffic::TrafficPublication::tracked(
                TrafficRecord::Proxy(Box::new(record_a)),
                Some(instance_a),
                &epoch,
            ));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.iter().any(|row| row.id == id));
        app.click(cx, id.clone());
        app.wait(cx, |s| {
            s.ins.record.is_some() && s.ins.annotation_instance == Some(instance_a)
        });
        app.choose(cx, "request-more", "备注");
        app.wait(cx, |s| s.ins.tab == 7);
        cx.update_window(app.window, |_, w, cx| {
            let focus = app.view.read(cx).notes.focus_handle(cx);
            w.focus(&focus, cx);
            w.press("secondary-a", cx);
            w.input("A-stale-input", cx);
        })
        .unwrap();
        // The selected record still carries A's token, but the service now points at B's DB.
        app.owner
            .state
            .service
            .blocking_lock()
            .set_proxy_storage_for_tests(Some(storage_b.clone()));
        app.click(cx, "save");
        app.wait(cx, |s| {
            s.ins.annotation_feedback[super::annotation_drafts::AnnotationDrafts::field_index(
                super::annotation_drafts::Field::Notes,
            )]
            .as_deref()
            .is_some_and(|text| text.contains("保存失败") || text.contains("Couldn’t save"))
        });
        let row_a = app
            .runtime
            .block_on(storage_a.get(&id))
            .expect("read A")
            .expect("A row");
        let row_b = app
            .runtime
            .block_on(storage_b.get(&id))
            .expect("read B")
            .expect("B row");
        assert_eq!(row_a.metadata.notes.as_deref(), Some("database-A-before"));
        assert_eq!(row_b.metadata.notes.as_deref(), Some("database-B-before"));
        let current = app
            .owner
            .state
            .traffic_store
            .blocking_lock()
            .get_by_id(&id)
            .expect("Store row");
        assert_eq!(
            current.as_proxy().and_then(|r| r.metadata.notes.as_deref()),
            Some("database-A-before")
        );
        cx.update(|cx| assert_eq!(app.view.read(cx).notes.read(cx).value(), "A-stale-input"));
    }

    #[gpui_kit::test]
    fn unsubmitted_annotation_does_not_write_and_route_return_restores_editor(
        cx: &mut TestAppContext,
    ) {
        let app = Harness::new(cx);
        let mut record = proxy::mock::create_mock_traffic_records().remove(0);
        record.id = "unsaved-note".into();
        record.metadata.notes = None;
        record.metadata.tags.clear();
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(record)));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| {
            s.ins.rows.iter().any(|row| row.id == "unsaved-note")
        });
        app.click(cx, "unsaved-note");
        app.wait(cx, |s| s.ins.record.is_some());
        app.choose(cx, "request-more", "备注");
        cx.update_window(app.window, |_, w, cx| {
            app.view.read(cx).notes.clone().update(cx, |notes, cx| {
                notes.set_value("typed but not submitted", w, cx);
            });
        })
        .unwrap();
        app.choose(cx, "request-more", "标签");
        cx.update_window(app.window, |_, w, cx| {
            app.view.read(cx).tags.clone().update(cx, |tags, cx| {
                tags.set_value("tag not submitted", w, cx);
            });
        })
        .unwrap();
        app.click(cx, "Settings");
        app.wait(cx, |s| s.route == Route::Settings);
        let stored_before_return = app
            .owner
            .state
            .traffic_store
            .blocking_lock()
            .get_by_id("unsaved-note")
            .and_then(|record| {
                record
                    .as_proxy()
                    .map(|p| (p.metadata.notes.clone(), p.metadata.tags.clone()))
            });
        assert_eq!(stored_before_return, Some((None, Vec::new())));
        app.click(cx, "Proxy");
        app.wait(cx, |s| {
            s.route == Route::Proxy && s.ins.selected == "unsaved-note" && s.ins.record.is_some()
        });
        cx.update(|cx| {
            let view = app.view.read(cx);
            assert_eq!(view.notes.read(cx).value(), "typed but not submitted");
            assert_eq!(view.tags.read(cx).value(), "tag not submitted");
        });
        let stored_after_return = app
            .owner
            .state
            .traffic_store
            .blocking_lock()
            .get_by_id("unsaved-note")
            .and_then(|record| {
                record
                    .as_proxy()
                    .map(|p| (p.metadata.notes.clone(), p.metadata.tags.clone()))
            });
        assert_eq!(stored_after_return, Some((None, Vec::new())));
    }

    #[gpui_kit::test]
    fn clear_then_same_id_b_unsaved_notes_and_tags_survive_a_late_receipt(cx: &mut TestAppContext) {
        let app = Harness::new(cx);
        let id = "clear-late-same-id".to_owned();
        let storage = std::sync::Arc::new(
            app.runtime
                .block_on(proxy::TrafficStorage::memory_for_tests(8)),
        );
        let instance_a = proxy::TrafficStorage::new_record_instance().expect("A identity");
        let instance_b = proxy::TrafficStorage::new_record_instance().expect("B identity");
        let mut record_a = proxy::mock::create_mock_traffic_records().remove(0);
        record_a.id = id.clone();
        record_a.metadata.notes = Some("A-before".into());
        record_a.metadata.tags = vec!["A-tag".into()];
        app.runtime.block_on(async {
            assert!(
                storage
                    .reserve_record_instance(&id, instance_a)
                    .await
                    .expect("reserve A")
            );
            storage
                .save_with_instance(&record_a, instance_a)
                .await
                .expect("seed A");
        });
        app.owner
            .state
            .service
            .blocking_lock()
            .set_proxy_storage_for_tests(Some(storage.clone()));
        let epoch = app
            .owner
            .state
            .traffic_store
            .blocking_lock()
            .publication_epoch();
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_publication(qianlier::model::traffic::TrafficPublication::tracked(
                TrafficRecord::Proxy(Box::new(record_a)),
                Some(instance_a),
                &epoch,
            ));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.iter().any(|row| row.id == id));
        app.click(cx, id.clone());
        app.wait(cx, |s| {
            s.ins.record.is_some() && s.ins.annotation_instance == Some(instance_a)
        });
        cx.update_window(app.window, |_, w, cx| {
            app.view
                .update(cx, |s, cx| s.set_detail_tab(7, true, w, cx));
        })
        .unwrap();
        app.wait(cx, |s| s.ins.tab == 7);
        cx.update_window(app.window, |_, w, cx| {
            let focus = app.view.read(cx).notes.focus_handle(cx);
            w.focus(&focus, cx);
            w.press("secondary-a", cx);
            w.input("A-after", cx);
        })
        .unwrap();
        let pause_a = super::annotation_drafts::ReceiptPause::default();
        app.view.update(cx, |s, _| {
            s.ins.annotation_receipt_pauses.insert(
                (
                    s.ins.dataset,
                    id.clone(),
                    Some(instance_a),
                    super::annotation_drafts::Field::Notes,
                ),
                pause_a.clone(),
            )
        });
        // The receipt key belongs to the pre-clear publication generation.
        let dataset_a = cx.update(|cx| app.view.read(cx).ins.dataset);
        app.click(cx, "save");
        app.wait(cx, |_| pause_a.reached());
        let a_sql = app
            .runtime
            .block_on(storage.get(&id))
            .expect("A SQL read")
            .expect("A SQL row");
        assert_eq!(a_sql.metadata.notes.as_deref(), Some("A-after"));

        app.click(cx, "clear");
        app.click(cx, "confirm-clear");
        app.wait(cx, |s| {
            !s.ins.clearing && s.ins.selected.is_empty() && s.ins.rows.is_empty()
        });
        assert!(
            app.owner
                .state
                .traffic_store
                .blocking_lock()
                .get_by_id(&id)
                .is_none()
        );
        let historical_after_clear = app
            .runtime
            .block_on(storage.get(&id))
            .expect("SQL after clear")
            .expect("A SQL row is retained after visible dataset clear");
        assert_eq!(
            historical_after_clear.metadata.notes.as_deref(),
            Some("A-after")
        );
        assert_eq!(historical_after_clear.metadata.tags, ["A-tag"]);

        let mut record_b = proxy::mock::create_mock_traffic_records().remove(0);
        record_b.id = id.clone();
        record_b.metadata.notes = Some("B-before".into());
        record_b.metadata.tags = vec!["B-tag".into()];
        app.runtime.block_on(async {
            assert!(
                storage
                    .reserve_record_instance(&id, instance_b)
                    .await
                    .expect("reserve B")
            );
            storage
                .save_with_instance(&record_b, instance_b)
                .await
                .expect("seed B");
        });
        let epoch_b = app
            .owner
            .state
            .traffic_store
            .blocking_lock()
            .publication_epoch();
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_publication(qianlier::model::traffic::TrafficPublication::tracked(
                TrafficRecord::Proxy(Box::new(record_b)),
                Some(instance_b),
                &epoch_b,
            ));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.iter().any(|row| row.id == id));
        app.click(cx, id.clone());
        app.wait(cx, |s| {
            s.ins.record.is_some() && s.ins.annotation_instance == Some(instance_b)
        });
        cx.update_window(app.window, |_, w, cx| {
            app.view
                .update(cx, |s, cx| s.set_detail_tab(7, true, w, cx));
        })
        .unwrap();
        app.wait(cx, |s| s.ins.tab == 7);
        cx.update_window(app.window, |_, w, cx| {
            let focus = app.view.read(cx).notes.focus_handle(cx);
            w.focus(&focus, cx);
            w.press("secondary-a", cx);
            w.input("B-unsaved-note", cx);
        })
        .unwrap();
        cx.update_window(app.window, |_, w, cx| {
            app.view
                .update(cx, |s, cx| s.set_detail_tab(6, true, w, cx));
        })
        .unwrap();
        app.wait(cx, |s| s.ins.tab == 6);
        cx.update_window(app.window, |_, w, cx| {
            let focus = app.view.read(cx).tags.focus_handle(cx);
            w.focus(&focus, cx);
            w.press("secondary-a", cx);
            w.input("B-unsaved-tag", cx);
        })
        .unwrap();
        let sql_before_receipt = app
            .runtime
            .block_on(storage.get(&id))
            .expect("B SQL read")
            .expect("B SQL row");
        assert_eq!(
            sql_before_receipt.metadata.notes.as_deref(),
            Some("B-before")
        );
        assert_eq!(sql_before_receipt.metadata.tags, ["B-tag"]);
        let store_before_receipt = app
            .owner
            .state
            .traffic_store
            .blocking_lock()
            .get_by_id(&id)
            .expect("B Store row before A receipt");
        assert_eq!(
            store_before_receipt
                .as_proxy()
                .and_then(|r| r.metadata.notes.as_deref()),
            Some("B-before")
        );
        assert_eq!(
            store_before_receipt
                .as_proxy()
                .map(|r| r.metadata.tags.clone()),
            Some(vec!["B-tag".to_owned()])
        );
        let dataset_b = cx.update(|cx| {
            let view = app.view.read(cx);
            assert_eq!(view.ins.selected, id);
            assert_eq!(view.ins.annotation_instance, Some(instance_b));
            view.ins.dataset
        });
        assert_ne!(dataset_a, dataset_b);
        pause_a.release();
        app.wait(cx, |s| {
            s.ins.completed_annotation_receipts.contains(&(
                dataset_a,
                id.clone(),
                Some(instance_a),
                super::annotation_drafts::Field::Notes,
            ))
        });
        let sql_after_receipt = app
            .runtime
            .block_on(storage.get(&id))
            .expect("B SQL after A receipt")
            .expect("B SQL row remains");
        assert_eq!(
            sql_after_receipt.metadata.notes.as_deref(),
            Some("B-before")
        );
        assert_eq!(sql_after_receipt.metadata.tags, ["B-tag"]);
        let store_after_receipt = app
            .owner
            .state
            .traffic_store
            .blocking_lock()
            .get_by_id(&id)
            .expect("B Store row");
        assert_eq!(
            store_after_receipt
                .as_proxy()
                .and_then(|r| r.metadata.notes.as_deref()),
            Some("B-before")
        );
        assert_eq!(
            store_after_receipt
                .as_proxy()
                .map(|r| r.metadata.tags.clone()),
            Some(vec!["B-tag".to_owned()])
        );
        cx.update_window(app.window, |_, w, cx| {
            let view = app.view.read(cx);
            assert_eq!(view.ins.dataset, dataset_b);
            assert_eq!(view.ins.selected, id);
            assert_eq!(view.ins.annotation_instance, Some(instance_b));
            assert!(view.tags.focus_handle(cx).is_focused(w));
            assert_eq!(view.notes.read(cx).value(), "B-unsaved-note");
            assert_eq!(view.tags.read(cx).value(), "B-unsaved-tag");
            assert!(
                view.ins
                    .annotation_drafts
                    .get(
                        dataset_b,
                        &id,
                        Some(instance_b),
                        super::annotation_drafts::Field::Notes
                    )
                    .is_some()
            );
            assert!(
                view.ins
                    .annotation_drafts
                    .get(
                        dataset_b,
                        &id,
                        Some(instance_b),
                        super::annotation_drafts::Field::Tags
                    )
                    .is_some()
            );
            assert_eq!(
                view.ins.annotation_feedback
                    [super::annotation_drafts::AnnotationDrafts::field_index(
                        super::annotation_drafts::Field::Notes
                    )],
                None
            );
            assert_eq!(
                view.ins.annotation_feedback
                    [super::annotation_drafts::AnnotationDrafts::field_index(
                        super::annotation_drafts::Field::Tags
                    )],
                None
            );
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn same_id_replacement_instance_old_note_receipt_cannot_clear_b_save(cx: &mut TestAppContext) {
        let app = Harness::new(cx);
        let id = "same-instance-id".to_owned();
        let instance_a = proxy::TrafficStorage::new_record_instance().expect("A token");
        let instance_b = proxy::TrafficStorage::new_record_instance().expect("B token");
        let mut record_a = proxy::mock::create_mock_traffic_records().remove(0);
        record_a.id = id.clone();
        record_a.metadata.notes = Some("A-before".into());
        record_a.metadata.tags = vec!["A-tag".into()];
        let epoch = app
            .owner
            .state
            .traffic_store
            .blocking_lock()
            .publication_epoch();
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_publication(qianlier::model::traffic::TrafficPublication::tracked(
                TrafficRecord::Proxy(Box::new(record_a)),
                Some(instance_a),
                &epoch,
            ));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.iter().any(|row| row.id == id));
        app.click(cx, id.clone());
        app.wait(cx, |s| {
            s.ins.record.is_some() && s.ins.annotation_instance == Some(instance_a)
        });
        app.choose(cx, "request-more", "备注");
        cx.update_window(app.window, |_, w, cx| {
            app.view
                .read(cx)
                .notes
                .clone()
                .update(cx, |notes, cx| notes.set_value("A-after", w, cx));
        })
        .unwrap();
        let pause_a = super::annotation_drafts::ReceiptPause::default();
        cx.update(|cx| {
            app.view.update(cx, |s, _| {
                s.ins.annotation_receipt_pauses.insert(
                    (
                        s.ins.dataset,
                        id.clone(),
                        Some(instance_a),
                        super::annotation_drafts::Field::Notes,
                    ),
                    pause_a.clone(),
                );
            })
        });
        app.click(cx, "save");
        app.wait(cx, |_| pause_a.reached());

        let mut record_b = proxy::mock::create_mock_traffic_records().remove(0);
        record_b.id = id.clone();
        record_b.metadata.notes = Some("B-before".into());
        record_b.metadata.tags = vec!["B-tag".into()];
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_publication(qianlier::model::traffic::TrafficPublication::tracked(
                TrafficRecord::Proxy(Box::new(record_b)),
                Some(instance_b),
                &epoch,
            ));
        app.click(cx, "Settings");
        app.wait(cx, |s| s.route == Route::Settings);
        app.click(cx, "Proxy");
        app.wait(cx, |s| {
            s.route == Route::Proxy
                && s.ins.selected == id
                && s.ins.record.is_some()
                && s.ins.annotation_instance == Some(instance_b)
        });
        cx.update(|cx| {
            let s = app.view.read(cx);
            assert_eq!(s.notes.read(cx).value(), "B-before");
            assert_eq!(s.tags.read(cx).value(), "B-tag");
            assert!(
                s.ins
                    .annotation_drafts
                    .get(
                        s.ins.dataset,
                        &id,
                        Some(instance_b),
                        super::annotation_drafts::Field::Notes
                    )
                    .is_none()
            );
            assert!(
                s.ins
                    .annotation_drafts
                    .get(
                        s.ins.dataset,
                        &id,
                        Some(instance_b),
                        super::annotation_drafts::Field::Tags
                    )
                    .is_none()
            );
            assert_eq!(
                s.ins.annotation_feedback[super::annotation_drafts::AnnotationDrafts::field_index(
                    super::annotation_drafts::Field::Notes
                )],
                None
            );
        });
        cx.update_window(app.window, |_, w, cx| {
            app.view
                .read(cx)
                .notes
                .clone()
                .update(cx, |notes, cx| notes.set_value("B-after", w, cx));
        })
        .unwrap();
        let pause_b = super::annotation_drafts::ReceiptPause::default();
        cx.update(|cx| {
            app.view.update(cx, |s, _| {
                s.ins.annotation_receipt_pauses.insert(
                    (
                        s.ins.dataset,
                        id.clone(),
                        Some(instance_b),
                        super::annotation_drafts::Field::Notes,
                    ),
                    pause_b.clone(),
                );
            })
        });
        app.click(cx, "save");
        app.wait(cx, |_| pause_b.reached());

        app.choose(cx, "request-more", "标签");
        cx.update_window(app.window, |_, w, cx| {
            app.view
                .read(cx)
                .tags
                .clone()
                .update(cx, |tags, cx| tags.set_value("B-tag-after", w, cx));
        })
        .unwrap();
        let pause_b_tags = super::annotation_drafts::ReceiptPause::default();
        cx.update(|cx| {
            app.view.update(cx, |s, _| {
                s.ins.annotation_receipt_pauses.insert(
                    (
                        s.ins.dataset,
                        id.clone(),
                        Some(instance_b),
                        super::annotation_drafts::Field::Tags,
                    ),
                    pause_b_tags.clone(),
                );
            })
        });
        app.click(cx, "save");
        app.wait(cx, |_| pause_b_tags.reached());

        pause_a.release();
        app.wait(cx, |s| {
            !s.ins.annotation_drafts.is_in_flight(
                s.ins.dataset,
                &id,
                Some(instance_a),
                super::annotation_drafts::Field::Notes,
            )
        });
        cx.update(|cx| {
            let s = app.view.read(cx);
            assert!(s.ins.annotation_drafts.is_in_flight(
                s.ins.dataset,
                &id,
                Some(instance_b),
                super::annotation_drafts::Field::Notes
            ));
            assert!(s.ins.annotation_drafts.is_in_flight(
                s.ins.dataset,
                &id,
                Some(instance_b),
                super::annotation_drafts::Field::Tags
            ));
            assert_eq!(s.notes.read(cx).value(), "B-after");
            assert_eq!(s.tags.read(cx).value(), "B-tag-after");
            assert_eq!(
                s.ins.annotation_feedback[super::annotation_drafts::AnnotationDrafts::field_index(
                    super::annotation_drafts::Field::Notes
                )],
                None
            );
            assert_eq!(
                s.ins.annotation_feedback[super::annotation_drafts::AnnotationDrafts::field_index(
                    super::annotation_drafts::Field::Tags
                )],
                None
            );
        });

        pause_b.release();
        pause_b_tags.release();
        app.wait(cx, |s| {
            s.ins
                .annotation_drafts
                .get(
                    s.ins.dataset,
                    &id,
                    Some(instance_b),
                    super::annotation_drafts::Field::Notes,
                )
                .is_none()
                && s.ins
                    .annotation_drafts
                    .get(
                        s.ins.dataset,
                        &id,
                        Some(instance_b),
                        super::annotation_drafts::Field::Tags,
                    )
                    .is_none()
        });
        let stored = app
            .owner
            .state
            .traffic_store
            .blocking_lock()
            .get_by_id(&id)
            .and_then(|record| {
                record
                    .as_proxy()
                    .map(|p| (p.metadata.notes.clone(), p.metadata.tags.clone()))
            });
        assert_eq!(
            stored,
            Some((Some("B-after".to_owned()), vec!["B-tag-after".to_owned()]))
        );
        cx.update(|cx| {
            let s = app.view.read(cx);
            assert_eq!(s.ins.annotation_instance, Some(instance_b));
            assert_eq!(s.notes.read(cx).value(), "B-after");
            assert_eq!(s.tags.read(cx).value(), "B-tag-after");
            assert_eq!(
                s.ins.annotation_feedback[super::annotation_drafts::AnnotationDrafts::field_index(
                    super::annotation_drafts::Field::Notes
                )]
                .as_deref(),
                Some("已保存")
            );
            assert_eq!(
                s.ins.annotation_feedback[super::annotation_drafts::AnnotationDrafts::field_index(
                    super::annotation_drafts::Field::Tags
                )]
                .as_deref(),
                Some("已保存")
            );
        });
    }

    fn passthrough_record(id: &str, host: &str, uri: &str) -> TrafficRecord {
        let mut record = proxy::mock::create_mock_traffic_records().remove(0);
        record.id = id.into();
        record.ws_frame = None;
        record.ws_frames.clear();
        record.request.method = "CONNECT".into();
        record.request.scheme = Some("https".into());
        record.request.host = Some(host.into());
        record.request.uri = uri.into();
        record.request.path = "/".into();
        record.request.query = None;
        record.request.headers.clear();
        record
            .request
            .headers
            .insert("Host".into(), vec![uri.into()]);
        record.request.body = None;
        record.request.content_type = None;
        record.request.content_length = None;
        record.metadata.source = proxy::TrafficSource::Proxy;
        record.metadata.device_id = None;
        record.metadata.device_name = None;
        record.metadata.tls_enabled = true;
        record.metadata.tls_version = Some("TLS 1.3".into());
        record.metadata.inspection_mode = Some(proxy::InspectionMode::TlsPassthrough);
        record.metadata.tags.clear();
        record.metadata.notes = None;
        if let Some(response) = record.response.as_mut() {
            response.status_code = 200;
            response.status_text = "Connection Established".into();
            response.headers.clear();
            response.headers.insert(
                "X-Qianlier-Tunnel".into(),
                vec!["Tunnel relayed without decryption".into()],
            );
            response
                .headers
                .insert("X-Qianlier-Connect-Status".into(), vec!["200".into()]);
            response.body = None;
            response.content_type = None;
            response.content_length = None;
            response.body_omitted = false;
        }
        TrafficRecord::Proxy(Box::new(record))
    }

    #[gpui_kit::test]
    fn passthrough_detail_adds_host_once_and_keeps_session_mode(cx: &mut TestAppContext) {
        use qianlier::commands::ssl_proxying::HostUpdate;
        let app = Harness::new(cx);
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_traffic_record(passthrough_record(
                "pass",
                "Pinned.Example.COM.:443",
                "https://Pinned.Example.COM.:443",
            ));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.len() == 1);
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let row = w.find("pass");
            let label = row.label().unwrap();
            assert!(
                label.contains("TLS 透传")
                    && label.contains("未解密")
                    && label.contains("没有 URL"),
                "{label}"
            );
            let button = w.find("allowlist-pass");
            assert!(button.visible() && button.disabled() != Some(true));
            assert!(
                button
                    .label()
                    .unwrap()
                    .contains("加入 HTTPS 解密白名单 · pinned.example.com")
            );
        })
        .unwrap();
        app.click(cx, "pass");
        app.wait(cx, |s| s.ins.record.is_some());
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.find("passthrough-notice").visible());
            let switch = w.find("passthrough-allowlist");
            assert!(switch.visible() && switch.disabled() != Some(true));
            assert_eq!(switch.checked(), Some(false));
            let label = switch.label().unwrap();
            assert!(
                label.contains("未加入 HTTPS 解密白名单")
                    && label.contains("pinned.example.com")
                    && label.contains("已记录会话保持不变"),
                "{label}"
            );
            let header = w.find("passthrough-notice-header");
            let notice = header.label().unwrap();
            assert!(notice.contains("新连接直通"), "{notice}");
            assert!(!notice.contains("pinned.example.com"), "{notice}");
        })
        .unwrap();
        app.click(cx, "Request");
        app.wait(cx, |s| {
            s.ins.formatted.notice
                == Some(("TLS 透传", "此连接未解密，因此没有 URL、请求或响应内容。"))
        });
        cx.update(|cx| {
            app.view.update(cx, |s, _| {
                s.ins.ssl_result = Some(HostUpdate {
                    running: true,
                    decrypting: true,
                    restart_required: false,
                })
            })
        });
        app.click(cx, "passthrough-allowlist");
        app.wait(cx, |s| {
            s.settings.ssl_proxying_hosts == ["pinned.example.com"]
                && s.ins.ssl_feedback.is_some()
                && app
                    .events
                    .borrow()
                    .iter()
                    .filter(|e| matches!(e, WorkspaceEvent::SettingsSaved { .. }))
                    .count()
                    == 1
        });
        cx.update(|cx| {
            let s = app.view.read(cx);
            assert!(!s.restart_required);
            assert_eq!(
                s.ins
                    .record
                    .as_deref()
                    .and_then(|r| r.as_proxy())
                    .and_then(|r| r.metadata.inspection_mode),
                Some(proxy::InspectionMode::TlsPassthrough)
            );
        });
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let feedback = w.find("ssl-feedback");
            assert!(feedback.visible());
            assert_eq!(
                feedback.label(),
                Some("已保存，仅尝试解密 SNI 匹配的新连接。")
            );
            let detail = w.find("passthrough-allowlist");
            assert_eq!(detail.checked(), Some(true));
            assert_ne!(detail.disabled(), Some(true));
            let label = detail.label().unwrap();
            assert!(
                label.contains("已加入 HTTPS 解密白名单")
                    && label.contains("pinned.example.com")
                    && label.contains("已记录会话保持不变")
                    && label.contains("仅对后续匹配的新连接生效"),
                "{label}"
            );
            let row = w.find("allowlist-pass");
            assert_eq!(row.disabled(), Some(true));
            assert!(
                row.label()
                    .unwrap()
                    .contains("已加入 HTTPS 解密白名单 · pinned.example.com")
            );
            let row = w.find("pass");
            let label = row.label().unwrap();
            assert!(
                label.contains("TLS 透传") && label.contains("没有 URL"),
                "{label}"
            );
        })
        .unwrap();
        // Toggling the switch off removes the host without changing this
        // session's pass-through mode.
        cx.update(|cx| {
            app.view.update(cx, |s, _| {
                s.ins.ssl_result = Some(HostUpdate {
                    running: true,
                    decrypting: false,
                    restart_required: false,
                })
            })
        });
        app.click(cx, "passthrough-allowlist");
        app.wait(cx, |s| {
            s.settings.ssl_proxying_hosts.is_empty()
                && app
                    .events
                    .borrow()
                    .iter()
                    .filter(|e| matches!(e, WorkspaceEvent::SettingsSaved { .. }))
                    .count()
                    == 2
        });
        cx.update(|cx| {
            let s = app.view.read(cx);
            assert_eq!(
                s.ins
                    .record
                    .as_deref()
                    .and_then(|r| r.as_proxy())
                    .and_then(|r| r.metadata.inspection_mode),
                Some(proxy::InspectionMode::TlsPassthrough)
            );
        });
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(
                w.find("ssl-feedback").label(),
                Some("已移除主机，新连接将直接转发。")
            );
            assert_eq!(w.find("passthrough-allowlist").checked(), Some(false));
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn passthrough_notice_is_persistent_and_localized_in_narrow_detail(cx: &mut TestAppContext) {
        let app = Harness::sized(cx, 480., 320.);
        app.click(cx, "Proxy");
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_traffic_record(passthrough_record(
                "narrow-pass-notice",
                "narrow.example.test:9443",
                "https://narrow.example.test:9443/long/path",
            ));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.len() == 1);
        app.click(cx, "narrow-pass-notice");
        app.wait(cx, |s| s.ins.record.is_some());
        app.click(cx, "toggle-details");
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.find("passthrough-notice").visible());
            assert!(w.find("passthrough-allowlist").visible());
            assert!(
                w.find("passthrough-notice-header")
                    .label()
                    .unwrap()
                    .contains("新连接直通")
            );
        })
        .unwrap();
        cx.update(|cx| {
            app.view.update(cx, |s, cx| {
                s.chinese = false;
                cx.notify();
            })
        });
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let header = w.find("passthrough-notice-header");
            assert!(header.visible());
            assert!(
                header
                    .label()
                    .unwrap()
                    .contains("new connections pass through")
            );
            let switch = w.find("passthrough-allowlist");
            assert!(switch.visible());
            assert!(switch.label().unwrap().contains("narrow.example.test"));
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn passthrough_row_buttons_hint_invalid_and_respect_listed_hosts(cx: &mut TestAppContext) {
        use qianlier::commands::ssl_proxying::HostUpdate;
        let app = Harness::new(cx);
        app.runtime.block_on(async {
            app.owner.state.settings.lock().await.ssl_proxying_hosts =
                vec!["listed.example.com".into()];
        });
        cx.update(|cx| {
            app.view.update(cx, |s, _| {
                s.settings.ssl_proxying_hosts = vec!["listed.example.com".into()]
            })
        });
        let store = &app.owner.state.traffic_store;
        for record in [
            passthrough_record(
                "row-add",
                "Row.Example.COM.:443",
                "https://Row.Example.COM.:443",
            ),
            passthrough_record(
                "pass-ipv6",
                "[2001:DB8::1]:443",
                "https://[2001:DB8::1]:443/",
            ),
            passthrough_record("pass-bad", "bad host", "not a url"),
            passthrough_record(
                "pass-listed",
                "Listed.Example.com.",
                "https://Listed.Example.com.:443",
            ),
        ] {
            store.blocking_lock().add_traffic_record(record);
        }
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.len() == 4);
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let add = w.find("allowlist-row-add");
            assert!(add.visible() && add.disabled() != Some(true));
            assert!(
                add.label()
                    .unwrap()
                    .contains("加入 HTTPS 解密白名单 · row.example.com")
            );
            let listed = w.find("allowlist-pass-listed");
            assert_eq!(listed.disabled(), Some(true));
            assert!(
                listed
                    .label()
                    .unwrap()
                    .contains("已加入 HTTPS 解密白名单 · listed.example.com")
            );
            let ipv6 = w.find("allowlist-pass-ipv6");
            assert_eq!(ipv6.disabled(), Some(true));
            assert!(ipv6.label().unwrap().contains("IPv6"));
            let bad = w.find("allowlist-pass-bad");
            assert_eq!(bad.disabled(), Some(true));
            assert!(bad.label().unwrap().contains("有效主机名"));
        })
        .unwrap();
        app.click(cx, "row-add");
        app.wait(cx, |s| {
            s.ins.selected == "row-add" && s.ins.record.is_some()
        });
        cx.update(|cx| {
            app.view.update(cx, |s, _| {
                s.ins.ssl_result = Some(HostUpdate {
                    running: true,
                    decrypting: false,
                    restart_required: true,
                })
            })
        });
        app.click(cx, "allowlist-row-add");
        app.wait(cx, |s| {
            s.settings.ssl_proxying_hosts == ["listed.example.com", "row.example.com"]
                && s.ins.ssl_feedback.is_some()
        });
        cx.update(|cx| {
            let s = app.view.read(cx);
            assert!(s.restart_required);
            assert_eq!(
                s.settings.ssl_proxying_hosts,
                ["listed.example.com", "row.example.com"]
            );
        });
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(
                w.find("ssl-feedback").label(),
                Some("已保存，重启代理后才能解密此主机。")
            );
            assert_eq!(w.find("allowlist-row-add").disabled(), Some(true));
            let detail = w.find("passthrough-allowlist");
            assert_eq!(detail.checked(), Some(true));
            assert_ne!(detail.disabled(), Some(true));
            let label = detail.label().unwrap();
            assert!(
                label.contains("已保存到 HTTPS 解密白名单")
                    && label.contains("需重启代理生效")
                    && label.contains("row.example.com"),
                "{label}"
            );
        })
        .unwrap();
        for (id, needle) in [
            ("pass-ipv6", "会话入口不能添加 IPv6"),
            ("pass-bad", "有效主机名"),
        ] {
            app.click(cx, id);
            app.wait(cx, |s| s.ins.selected == id && s.ins.record.is_some());
            cx.update_window(app.window, |_, w, cx| {
                w.render_frame(cx);
                let hint = w.find("passthrough-allowlist-hint");
                assert!(hint.visible());
                assert!(hint.label().unwrap().contains(needle));
                assert!(w.find_all("passthrough-allowlist").is_empty());
                if id == "pass-ipv6" {
                    let target = w.find("session-target");
                    assert!(
                        target.label().unwrap().contains("[2001:DB8::1]:443"),
                        "{}",
                        target.label().unwrap()
                    );
                }
            })
            .unwrap();
        }
        cx.update(|cx| {
            assert_eq!(
                app.view.read(cx).settings.ssl_proxying_hosts,
                ["listed.example.com", "row.example.com"]
            );
        });
    }

    #[gpui_kit::test]
    fn ssl_feedback_distinguishes_save_failure_and_live_apply_failure(cx: &mut TestAppContext) {
        let app = Harness::new(cx);
        app.click(cx, "Proxy");
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_traffic_record(passthrough_record(
                "ssl-failure-feedback",
                "feedback.example.test",
                "https://feedback.example.test:443/",
            ));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.len() == 1);
        app.click(cx, "ssl-failure-feedback");
        app.wait(cx, |s| s.ins.record.is_some());

        cx.update(|cx| {
            app.view.update(cx, |s, _| {
                s.ins.ssl_error = Some(("simulated persistence failure".into(), false));
            })
        });
        app.click(cx, "passthrough-allowlist");
        app.wait(cx, |s| s.ins.ssl_error_feedback.is_some());
        cx.update(|cx| {
            let s = app.view.read(cx);
            assert!(s.settings.ssl_proxying_hosts.is_empty());
            assert!(s.ins.ssl_feedback.is_none());
        });
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let status = w.find("ssl-error-feedback");
            assert!(status.visible());
            let label = status.label().unwrap();
            assert!(label.contains("更改 HTTPS 监听失败"), "{label}");
            assert!(!label.contains("feedback.example.test"), "{label}");
            assert!(!label.contains("simulated persistence failure"), "{label}");
        })
        .unwrap();

        cx.update(|cx| {
            app.view.update(cx, |s, _| {
                s.ins.ssl_error = Some(("simulated live update failure".into(), true));
            })
        });
        app.click(cx, "passthrough-allowlist");
        app.wait(cx, |s| {
            s.settings.ssl_proxying_hosts == ["feedback.example.test"]
                && s.ins.ssl_error_feedback.is_some()
        });
        assert_eq!(
            app.events
                .borrow()
                .iter()
                .filter(|event| matches!(
                    event,
                    WorkspaceEvent::SettingsSaved {
                        restart_required: true
                    }
                ))
                .count(),
            1
        );
        cx.update(|cx| assert!(app.view.read(cx).restart_required));
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let status = w.find("ssl-error-feedback");
            let label = status.label().unwrap();
            assert!(label.contains("已保存，但运行中更新失败"), "{label}");
            assert!(!label.contains("feedback.example.test"), "{label}");
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn delayed_ssl_results_keep_kit_notifications_generic_and_session_scoped(
        cx: &mut TestAppContext,
    ) {
        use qianlier::commands::ssl_proxying::HostUpdate;

        let start = |app: &Harness, cx: &mut TestAppContext, id: &str, host: &str, uri: &str| {
            app.click(cx, "Proxy");
            app.owner
                .state
                .traffic_store
                .blocking_lock()
                .add_traffic_record(passthrough_record(id, host, uri));
            app.dispatch(cx, DesktopCommand::Refresh);
            app.wait(cx, |s| s.ins.rows.iter().any(|row| row.id == id));
            app.click(cx, id);
            app.wait(cx, |s| {
                s.ins
                    .record
                    .as_deref()
                    .is_some_and(|r| qianlier::model::traffic::record_id(r) == Some(id))
            });
            let (sender, receiver) = tokio::sync::oneshot::channel();
            cx.update(|cx| {
                app.view
                    .update(cx, |s, _| s.ins.ssl_delayed_result = Some(receiver))
            });
            app.click(cx, "passthrough-allowlist");
            cx.update(|cx| assert!(app.view.read(cx).ssl_busy));
            sender
        };

        let app = Harness::new(cx);
        app.click(cx, "Proxy");
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_traffic_record(passthrough_record(
                "late-a-session",
                "late-a.private.test",
                "https://late-a.private.test:443/",
            ));
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_traffic_record(passthrough_record(
                "late-b-session",
                "late-b.private.test",
                "https://late-b.private.test:443/",
            ));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.len() == 2);
        app.click(cx, "late-a-session");
        app.wait(cx, |s| {
            s.ins
                .record
                .as_deref()
                .is_some_and(|r| qianlier::model::traffic::record_id(r) == Some("late-a-session"))
        });
        let (send, receive) = tokio::sync::oneshot::channel();
        cx.update(|cx| {
            app.view
                .update(cx, |s, _| s.ins.ssl_delayed_result = Some(receive))
        });
        app.click(cx, "passthrough-allowlist");
        app.click(cx, "late-b-session");
        app.wait(cx, |s| {
            s.ins
                .record
                .as_deref()
                .is_some_and(|r| qianlier::model::traffic::record_id(r) == Some("late-b-session"))
        });
        app.owner.state.settings.blocking_lock().ssl_proxying_hosts =
            vec!["late-a.private.test".into()];
        assert!(
            send.send(Ok(HostUpdate {
                running: true,
                decrypting: true,
                restart_required: false,
            }))
            .is_ok()
        );
        app.wait(cx, |s| !s.ssl_busy);
        cx.update(|cx| {
            let s = app.view.read(cx);
            assert!(s.ins.ssl_feedback.is_none());
            assert!(s.ins.ssl_error_feedback.is_none());
            assert!(s.ins.record.as_deref().is_some_and(|record| {
                qianlier::model::traffic::record_id(record) == Some("late-b-session")
            }));
            let payload = s.ins.ssl_notification_payloads.as_slice();
            assert_eq!(payload, ["已保存，仅尝试解密 SNI 匹配的新连接。"]);
        });
        cx.update_window(app.window, |_, w, cx| {
            assert_eq!(
                w.notifications(cx).len(),
                1,
                "one GPUI Kit notice is mounted"
            );
        })
        .unwrap();
        cx.update(|cx| {
            let payload = app.view.read(cx).ins.ssl_notification_payloads.as_slice();
            for forbidden in ["late-a.private.test", "late-b.private.test"] {
                assert!(!payload.iter().any(|notice| notice.contains(forbidden)));
            }
        });

        let app = Harness::new(cx);
        let send = start(
            &app,
            cx,
            "same-host-session-a",
            "same.private.test",
            "https://same.private.test:443/a",
        );
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_traffic_record(passthrough_record(
                "same-host-session-b",
                "same.private.test",
                "https://same.private.test:443/b",
            ));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| {
            s.ins.rows.iter().any(|row| row.id == "same-host-session-b")
        });
        app.click(cx, "same-host-session-b");
        app.wait(cx, |s| {
            s.ins.record.as_deref().is_some_and(|r| {
                qianlier::model::traffic::record_id(r) == Some("same-host-session-b")
            })
        });
        app.owner.state.settings.blocking_lock().ssl_proxying_hosts =
            vec!["same.private.test".into()];
        assert!(
            send.send(Err(
                "SSL host saved, but live update failed: secret backend endpoint and address"
                    .into(),
            ))
            .is_ok()
        );
        app.wait(cx, |s| !s.ssl_busy);
        cx.update(|cx| {
            let s = app.view.read(cx);
            assert!(s.ins.ssl_feedback.is_none());
            assert!(s.ins.ssl_error_feedback.is_none());
            assert!(s.ins.record.as_deref().is_some_and(|record| {
                qianlier::model::traffic::record_id(record) == Some("same-host-session-b")
            }));
            let payload = s.ins.ssl_notification_payloads.as_slice();
            assert_eq!(
                payload,
                ["已保存，但运行中更新失败。重启代理后再重新连接。"]
            );
        });
        cx.update_window(app.window, |_, w, cx| {
            assert_eq!(
                w.notifications(cx).len(),
                1,
                "one GPUI Kit notice is mounted"
            );
        })
        .unwrap();
        cx.update(|cx| {
            let payload = app.view.read(cx).ins.ssl_notification_payloads.as_slice();
            for forbidden in ["same.private.test", "secret backend endpoint", "address"] {
                assert!(!payload.iter().any(|notice| notice.contains(forbidden)));
            }
        });

        let app = Harness::new(cx);
        let send = start(
            &app,
            cx,
            "route-left-session",
            "route-left.private.test",
            "https://route-left.private.test:443/",
        );
        cx.update(|cx| {
            app.view.update(cx, |s, _| {
                s.pages.capture.use_synthetic_interfaces(&[]);
            })
        });
        app.click(cx, "Capture");
        app.wait(cx, |s| {
            s.route == Route::Capture && s.pages.capture.test_load_succeeded()
        });
        cx.update(|cx| {
            let s = app.view.read(cx);
            assert_eq!(s.pages.capture.test_source_counts(), (1, 0));
        });
        assert!(
            send.send(Err("persistence error contains private address".into()))
                .is_ok()
        );
        app.wait(cx, |s| !s.ssl_busy);
        cx.update(|cx| {
            let s = app.view.read(cx);
            assert_eq!(s.route, Route::Capture);
            assert!(s.ins.ssl_feedback.is_none());
            assert!(s.ins.ssl_error_feedback.is_none());
            let payload = s.ins.ssl_notification_payloads.as_slice();
            assert_eq!(payload, ["更改 HTTPS 监听失败，请重试。"]);
        });
        cx.update_window(app.window, |_, w, cx| {
            assert_eq!(
                w.notifications(cx).len(),
                1,
                "one GPUI Kit notice is mounted"
            );
        })
        .unwrap();
        cx.update(|cx| {
            let payload = app.view.read(cx).ins.ssl_notification_payloads.as_slice();
            for forbidden in ["route-left.private.test", "persistence error", "address"] {
                assert!(!payload.iter().any(|notice| notice.contains(forbidden)));
            }
        });
    }

    fn session_record(
        id: &str,
        method: &str,
        url: &str,
        host: &str,
        path: &str,
        status: u16,
    ) -> TrafficRecord {
        let mut record = proxy::mock::create_mock_traffic_records().remove(0);
        record.id = id.into();
        record.ws_frame = None;
        record.ws_frames.clear();
        record.request.method = method.into();
        record.request.scheme = Some(
            if url.starts_with("http://") {
                "http"
            } else {
                "https"
            }
            .into(),
        );
        record.request.host = Some(host.into());
        record.request.uri = url.into();
        record.request.path = path.into();
        record.request.query = None;
        record.request.headers.clear();
        record.request.body = None;
        record.request.content_type = None;
        record.request.content_length = None;
        record.metadata.source = proxy::TrafficSource::Proxy;
        record.metadata.device_id = None;
        record.metadata.device_name = None;
        record.metadata.tls_enabled = true;
        record.metadata.inspection_mode = Some(proxy::InspectionMode::HttpsMitm);
        record.metadata.connection_id = None;
        record.metadata.tags.clear();
        record.metadata.notes = None;
        record.metadata.replay_of = None;
        record.metadata.source_app = None;
        record.timing.total_duration_ms = Some(12);
        if let Some(response) = record.response.as_mut() {
            response.status_code = status;
            response.status_text = String::new();
            response.headers.clear();
            response.body = Some(proxy::BodyRecord::new_text("x".repeat(2048), false));
            response.content_type = None;
            response.content_length = None;
            response.body_omitted = false;
        }
        TrafficRecord::Proxy(Box::new(record))
    }

    fn client_tls_failed_record(id: &str) -> TrafficRecord {
        let TrafficRecord::Proxy(mut record) = passthrough_record(
            id,
            "Failed.Example.COM.:443",
            "https://Failed.Example.COM.:443",
        ) else {
            unreachable!()
        };
        record.metadata.inspection_mode = None;
        record.metadata.connection_id = None;
        if let Some(response) = record.response.as_mut() {
            response.status_code = 525;
            response.status_text = String::new();
            response.headers.clear();
        }
        record.timing.network = Some(Box::new(proxy::timing::NetworkTiming {
            failure: Some(proxy::timing::Failure::ClientTls),
            ..Default::default()
        }));
        TrafficRecord::Proxy(record)
    }

    #[gpui_kit::test]
    fn session_rows_are_flat_compact_and_status_is_icon_only(cx: &mut TestAppContext) {
        let app = Harness::new(cx);
        let store = &app.owner.state.traffic_store;
        for record in [
            session_record(
                "normal",
                "GET",
                "https://api.example.test/v1/users",
                "api.example.test",
                "/v1/users",
                200,
            ),
            session_record(
                "missing",
                "GET",
                "https://api.example.test/v1/missing",
                "api.example.test",
                "/v1/missing",
                404,
            ),
            passthrough_record(
                "pass",
                "Pinned.Example.COM.:443",
                "https://Pinned.Example.COM.:443",
            ),
            client_tls_failed_record("tls-fail"),
        ] {
            store.blocking_lock().add_traffic_record(record);
        }
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.len() == 4);
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let list = w.find("traffic-list").bounds();
            for id in ["normal", "missing", "pass", "tls-fail"] {
                let row = w.find(id);
                assert_eq!(row.bounds().size.height, px(28.), "{id}");
                assert_eq!(row.bounds().size.width, list.size.width, "{id}");
                assert!(
                    w.try_find(format!("row-status-{id}"))
                        .is_some_and(|e| e.visible()),
                    "status icon missing for {id}"
                );
                assert!(
                    w.try_find(format!("row-code-{id}"))
                        .is_some_and(|e| e.visible()),
                    "exact code missing for {id}"
                );
                assert!(
                    w.try_find(format!("row-method-{id}"))
                        .is_some_and(|e| e.visible()),
                    "method missing for {id}"
                );
            }
            assert!(
                w.try_find("row-meta-normal").is_some_and(|e| e.visible()),
                "wide row keeps duration/size"
            );

            let normal = w.find("normal");
            let label = normal.label().unwrap();
            assert!(
                label.contains("GET 200 https://api.example.test/v1/users"),
                "{label}"
            );
            assert!(label.contains("响应成功"), "{label}");
            assert!(label.contains("🔓 HTTPS · MITM · 代理"), "{label}");

            let missing = w.find("missing");
            let label = missing.label().unwrap();
            assert!(
                label.contains("GET 404 https://api.example.test/v1/missing"),
                "{label}"
            );
            assert!(label.contains("客户端错误"), "{label}");

            let pass = w.find("pass");
            let label = pass.label().unwrap();
            assert!(
                label.contains("CONNECT 200 https://Pinned.Example.COM.:443"),
                "{label}"
            );
            assert!(
                label.contains("TLS 透传") && label.contains("未解密"),
                "{label}"
            );
            assert!(label.contains("没有 URL"), "{label}");

            let tls = w.find("tls-fail");
            let label = tls.label().unwrap();
            assert!(
                label.contains("CONNECT 525 https://Failed.Example.COM.:443"),
                "{label}"
            );
            assert!(label.contains("客户端 TLS 握手失败"), "{label}");
            assert!(label.contains("本地代理阶段"), "{label}");
            for forbidden in [
                "根证书",
                "证书",
                "拒证",
                "成功",
                "TLS 已建立",
                "直通",
                "Tunnel error",
                "TLS tunnel",
                "TLS 隧道",
            ] {
                assert!(!label.contains(forbidden), "{forbidden}: {label}");
            }
        })
        .unwrap();

        app.click(cx, "normal");
        app.wait(cx, |s| s.ins.selected == "normal" && s.ins.record.is_some());
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let normal = w.find("normal");
            assert_eq!(normal.selected(), Some(true));
            assert!(normal.label().unwrap().contains("已选中"));
            assert!(w.try_find("row-target-normal").is_some_and(|e| e.visible()));
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn narrow_rows_keep_target_and_drop_metadata_first(cx: &mut TestAppContext) {
        let app = Harness::sized(cx, 900., 700.);
        let record = session_record(
            "narrow",
            "OPTIONS",
            "https://api.example.test/very/long/path/segment/endpoint",
            "api.example.test",
            "/very/long/path/segment/endpoint",
            200,
        );
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_traffic_record(record);
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.len() == 1);
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let row = w.find("narrow");
            assert_eq!(row.bounds().size.height, px(28.));
            assert!(row.bounds().right() <= px(900.));
            assert!(row.bounds().size.width <= px(313.));
            assert!(
                w.try_find("row-target-narrow").is_some_and(|e| e.visible()),
                "target stays visible"
            );
            assert!(
                w.try_find("row-code-narrow").is_some_and(|e| e.visible()),
                "exact code stays visible"
            );
            assert!(
                w.try_find("row-meta-narrow").is_some_and(|e| e.visible()),
                "narrow rows keep compact duration/size before dropping it"
            );
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn tree_group_listener_switch_is_independent_and_layout_safe(cx: &mut TestAppContext) {
        use qianlier::commands::ssl_proxying::HostUpdate;
        let app = Harness::new(cx);
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_traffic_record(passthrough_record(
                "pass",
                "Pinned.Example.COM.:443",
                "https://Pinned.Example.COM.:443",
            ));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.len() == 1);
        app.dispatch(cx, DesktopCommand::ToggleTree);
        app.wait(cx, |s| s.ins.rows.len() == 2 && s.ins.tree);
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let group = w.find("group-pinned.example.com");
            assert_eq!(group.bounds().size.height, px(28.));
            assert_eq!(group.expanded(), Some(true));
            let label = group.label().unwrap();
            assert!(label.contains("主机组"), "{label}");
            assert!(label.contains("1 条会话"), "{label}");
            assert!(label.contains("已展开"), "{label}");
            let toggle = w.find("listen-pinned.example.com");
            assert_eq!(toggle.checked(), Some(false));
            assert_ne!(toggle.disabled(), Some(true));
            let label = toggle.label().unwrap();
            assert!(label.contains("未加入 HTTPS 解密白名单"), "{label}");
            assert!(label.contains("pinned.example.com"), "{label}");
        })
        .unwrap();

        cx.update(|cx| {
            app.view.update(cx, |s, _| {
                s.ins.ssl_result = Some(HostUpdate {
                    running: true,
                    decrypting: true,
                    restart_required: false,
                })
            })
        });
        app.click(cx, "listen-pinned.example.com");
        app.wait(cx, |s| {
            s.settings.ssl_proxying_hosts == ["pinned.example.com"] && !s.ssl_busy
        });
        app.wait(cx, |s| s.ins.rows.len() == 2);
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(w.find("group-pinned.example.com").expanded(), Some(true));
            let toggle = w.find("listen-pinned.example.com");
            assert_eq!(toggle.checked(), Some(true));
            let label = toggle.label().unwrap();
            assert!(label.contains("已加入 HTTPS 解密白名单"), "{label}");
            assert!(label.contains("仅影响新连接"), "{label}");
        })
        .unwrap();

        cx.update(|cx| {
            app.view.update(cx, |s, _| {
                s.runtime_ssl_hosts = Some(std::collections::HashSet::new());
            })
        });
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let toggle = w.find("listen-pinned.example.com");
            assert_eq!(toggle.checked(), Some(true));
            assert!(toggle.label().unwrap().contains("需重启代理生效"));
        })
        .unwrap();

        cx.update(|cx| {
            app.view.update(cx, |s, _| {
                s.settings.ssl_proxying_hosts.clear();
                s.runtime_ssl_hosts = Some(["pinned.example.com".to_owned()].into_iter().collect());
            })
        });
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let toggle = w.find("listen-pinned.example.com");
            assert_eq!(toggle.checked(), Some(false));
            let label = toggle.label().unwrap();
            assert!(label.contains("已从 HTTPS 解密白名单移除"), "{label}");
            assert!(label.contains("需重启代理生效"), "{label}");
        })
        .unwrap();

        cx.update(|cx| {
            app.view.update(cx, |s, cx| {
                s.chinese = false;
                cx.notify();
            })
        });
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let label = w
                .find("listen-pinned.example.com")
                .label()
                .unwrap()
                .to_owned();
            assert!(
                label.contains("Removed from HTTPS decryption allowlist")
                    && label.contains("restart the proxy"),
                "{label}"
            );
        })
        .unwrap();
    }

    #[gpui_kit::test]
    fn favorite_button_toggles_without_selecting_the_row(cx: &mut TestAppContext) {
        let app = Harness::new(cx);
        for record in [
            session_record("one", "GET", "https://one.test/", "one.test", "/", 200),
            session_record("two", "GET", "https://two.test/", "two.test", "/", 200),
        ] {
            app.owner
                .state
                .traffic_store
                .blocking_lock()
                .add_traffic_record(record);
        }
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.len() == 2);
        app.click(cx, "one");
        app.wait(cx, |s| s.ins.selected == "one" && s.ins.record.is_some());
        app.click(cx, "star-two");
        app.wait(cx, |s| s.ins.filters.favorites.contains("two"));
        cx.update(|cx| {
            assert_eq!(app.view.read(cx).ins.selected, "one");
        });
    }

    #[test]
    fn route_draft_token_is_invalidated_by_new_selection() {
        let mut state = Inspector::default();
        state.route_drafts = Some(RouteDrafts {
            dataset: state.dataset,
            request: state.request,
            selected: "draft-a".to_owned(),
            annotation_instance: None,
            selection_epoch: state.selection_epoch,
            focus: RouteFocus::Route,
        });

        state.begin_detail("record-b".to_owned());

        assert!(state.route_drafts.is_none());
    }
}
