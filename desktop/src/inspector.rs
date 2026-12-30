mod list;
mod network;
pub(crate) use network::NetworkTool;
mod overview;
mod replay;
mod ssl;
mod status;
mod tree;
use super::*;
mod filters;
use filters::Filters;
#[cfg(test)]
use gpui_kit::test::TestSupportExt;
use qianlier::model::status::ListenerState;
use std::collections::HashSet;
mod body_view;
#[cfg(test)]
mod tree_projection_tests;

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

#[derive(Default)]
pub(super) struct Inspector {
    tools: network::Tools,
    filters: Filters,
    devices: filters::Devices,
    scopes: filters::Scopes,
    library: filters::Library,
    editor: Option<filters::Editor>,
    matched: usize,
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
    confirm_clear: Option<FocusHandle>,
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
    record: Option<Arc<TrafficRecord>>,
    overview: Option<overview::Overview>,
    overview_raw_open: bool,
    tab: usize,
    mode: usize,
    path: String,
    page: usize,
    formatted: body::Page,
    navigation: body_view::Navigation,
    no_wrap: [bool; 2],
    body_modes: [usize; 2],
    back_to_304: Option<String>,
    request: u64,
    lines: Vec<SharedString>,
    route_return: Option<RouteReturn>,
    route_drafts: Option<RouteDrafts>,
}

/// Bounded navigation state kept while the proxy view is unmounted. It holds
/// only identity and a scroll handle, never a TrafficRecord or body bytes.
struct RouteReturn {
    dataset: u64,
    selected: String,
    tab: usize,
    scroll: UniformListScrollHandle,
    detail_scroll: UniformListScrollHandle,
}

#[derive(Clone)]
struct RouteDrafts {
    dataset: u64,
    request: u64,
    selected: String,
    selection_epoch: u64,
}

struct RestoredRoute {
    selected: String,
    detail_scroll: UniformListScrollHandle,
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
    secure_packets: usize,
    download: u64,
    tunnel: bool,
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

impl Inspector {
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
        self.back_to_304 = None;
        self.headers_open = false;
        self.show_find = false;
        self.ssl_feedback = None;
        self.ssl_error_feedback = None;
        self.record = None;
        self.overview = None;
        self.overview_raw_open = false;
        self.difference = None;
        self.comparing = false;
        self.show_difference = false;
        self.return_to = None;
        self.selection_epoch += 1;
        self.pending_action = None;
        self.reconcile_favorite = false;
        self.request += 1;
        self.lines.clear();
        self.formatted = body::Page::default();
        self.navigation = Default::default();
        self.page = 0;
        self.path.clear();
        self.request
    }
    fn accepts_detail(&self, id: &str, request: u64) -> bool {
        self.request == request && self.selected == id
    }
    pub(super) fn reset(&mut self) {
        self.revision += 1;
        self.tools.reset();
        self.rows.clear();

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

    pub(super) fn leave_proxy_route(&mut self) {
        if !self.selected.is_empty() {
            self.route_return = Some(RouteReturn {
                dataset: self.dataset,
                selected: self.selected.clone(),
                tab: self.tab,
                scroll: self.scroll.clone(),
                detail_scroll: self.navigation.scroll.clone(),
            });
        }
        self.reset();
    }

    fn take_route_return(&mut self, dataset: u64) -> Option<Option<RestoredRoute>> {
        let context = self.route_return.take()?;
        if context.dataset != dataset {
            return Some(None);
        }
        self.tab = context.tab;
        self.scroll = context.scroll;
        Some(Some(RestoredRoute {
            selected: context.selected,
            detail_scroll: context.detail_scroll,
        }))
    }

    pub(super) fn discard_route_return(&mut self) {
        self.route_return = None;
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
        if self.clear_unavailable() || self.ins.confirm_clear.is_some() {
            return;
        }
        self.dismiss_pickers();
        self.ins.confirm_clear = Some(
            w.focused(cx)
                .unwrap_or_else(|| self.menu_focus.clear.clone()),
        );
        w.focus(&self.menu_focus.cancel, cx);
        cx.notify();
    }
    fn finish_clear(&mut self, accepted: bool, w: &mut Window, cx: &mut Cx) {
        let Some(target) = self.ins.confirm_clear.take() else {
            return;
        };
        w.focus(&target, cx);
        cx.notify();
        if !accepted || self.ins.clearing {
            return;
        }
        self.ins.clearing = true;
        self.ins.drafts.clear();
        self.ins.reset();
        self.ins.library.clear_selection();
        let b = self.backend.clone();
        self.run(
            w,
            cx,
            async move { Ok(b.clear_traffic().await) },
            |s, result, w, cx| {
                s.ins.clearing = false;
                s.ins.reset();
                s.notes.update(cx, |n, cx| n.set_value("", w, cx));
                s.tags.update(cx, |n, cx| n.set_value("", w, cx));
                s.refresh(w, cx);
                if let Err(error) = result {
                    s.failure(s.t("Couldn’t clear sessions", "无法清空会话"), error, w, cx)
                } else {
                    cx.emit(WorkspaceEvent::Cleared)
                }
            },
        );
    }

    pub(super) fn refresh(&mut self, w: &Window, cx: &Cx) {
        if self.ins.clearing || !matches!(self.route, Route::Proxy | Route::Capture) {
            return;
        }
        let query = self.query.read(cx).value().to_lowercase();
        let b = self.backend.clone();
        let capture = self.route == Route::Capture;
        let tree = self.ins.tree;
        let mut groups = self.ins.groups.clone();
        let filters = self.ins.filters.clone();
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
                let (hot, mut records, latest, dataset) = {
                    let store = b.state.traffic_store.lock().await;
                    let hot = store.hot_records().to_vec();
                    let cold = if capture {
                        vec![]
                    } else {
                        store.cold_summaries().iter().map(cold_summary).collect()
                    };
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
                    (hot, cold, latest, store.generation())
                };
                let mut rows = Vec::with_capacity(hot.len() + records.len());
                rows.extend(hot.iter().filter_map(|record| hot_summary(record, capture)));
                // Keep at most the selected connection. Release other Arcs
                // before filtering and sorting, even if a clear raced this job.
                drop(hot);
                rows.append(&mut records);
                let records = rows;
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
                Ok((
                    dataset,
                    removed,
                    records.len(),
                    preview.map(|request| request.evaluate(&records, &filters)),
                    project(records, capture, query, tree, groups, &filters, analysis),
                    expired,
                    threads,
                    latest,
                ))
            },
            move |s, (dataset, removed, total, preview, rows, expired, threads, latest), w, cx| {
                if revision != s.ins.revision {
                    return;
                }
                if s.ins.dataset != dataset {
                    s.ins.dataset = dataset;
                    s.ins.tools.reset();
                    s.ins.drafts.clear();
                    s.ins.begin_detail(String::new());
                }
                s.ins.drafts.retain(|id, _| !removed.contains(id));
                s.ins.total = total;
                s.receive_preview(preview);
                s.ins.threads = threads;
                let expired = expired.filter(|_| s.ins.selection_epoch == epoch);
                s.ins.apply_rows(revision, rows, expired);
                if s.route == Route::Proxy
                    && let Some(target) = s.ins.take_route_return(dataset)
                {
                    if let Some(target) = target {
                        let selected = target.selected;
                        s.open_detail(selected.clone(), false, w, cx);
                        s.ins.route_drafts = Some(RouteDrafts {
                            dataset,
                            request: s.ins.request,
                            selected,
                            selection_epoch: s.ins.selection_epoch,
                        });
                        s.ins.navigation.scroll = target.detail_scroll;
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
                    s.ins.record = Some(record);
                    s.format_at(w, cx, s.ins.navigation.current);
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
        if original != id || self.route != Route::Proxy {
            return;
        }
        let child_id = self.ins.selected.clone();
        let epoch = self.ins.selection_epoch;
        let dataset = self.ins.dataset;
        let source_id = id.clone();
        let backend = self.backend.clone();
        self.run(
            w,
            cx,
            async move {
                let store = backend.state.traffic_store.lock().await;
                let generation = store.generation();
                let record = store
                    .hot_records()
                    .iter()
                    .find(|record| {
                        qianlier::model::traffic::record_id(record) == Some(source_id.as_str())
                    })
                    .cloned()
                    .or_else(|| store.get_by_id(&source_id).map(Arc::new));
                Ok((generation, record))
            },
            move |s, (generation, record), w, cx| {
                if s.route != Route::Proxy
                    || s.ins.dataset != dataset
                    || generation != dataset
                    || s.ins.selection_epoch != epoch
                    || s.ins.selected != child_id
                {
                    return;
                }
                let Some(record) = record else {
                    s.alert(s.t("Couldn’t load original", "无法加载原请求"), w, cx);
                    return;
                };
                if record.as_proxy().is_none() {
                    s.alert(s.t("Couldn’t load original", "无法加载原请求"), w, cx);
                    return;
                }
                s.open_loaded_detail(id, record, w, cx);
            },
        );
    }

    fn open_loaded_detail(
        &mut self,
        id: String,
        record: Arc<TrafficRecord>,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        if self.route != Route::Proxy {
            return;
        }
        if let Some(ix) = self
            .ins
            .rows
            .iter()
            .position(|row| row.is_entity() && row.id == id)
        {
            self.ins.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
        }
        if self.ins.selected == id {
            return;
        }
        self.ins.begin_detail(id);
        if let Some(proxy) = record.as_proxy() {
            self.find.update(cx, |q, cx| q.set_value("", w, cx));
            self.notes.update(cx, |n, cx| {
                n.set_value(proxy.metadata.notes.clone().unwrap_or_default(), w, cx)
            });
            self.tags.update(cx, |n, cx| {
                n.set_value(proxy.metadata.tags.join(", "), w, cx)
            });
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

    fn open_checked_detail(
        &mut self,
        id: String,
        compare_live: bool,
        history: Option<Arc<TrafficRecord>>,
        w: &mut Window,
        cx: &mut Cx,
    ) {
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
                let record = load_record(&b, &id).await.filter(|candidate| {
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
                Ok((id, record, difference))
            },
            move |s, (id, r, difference), w, cx| {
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
                let Some(r) = r else {
                    s.ins.begin_detail(String::new());
                    s.alert(s.t("Session expired", "记录已过期"), w, cx);
                    return;
                };
                let restoring_drafts = s.ins.route_drafts.take().is_some_and(|draft| {
                    draft.dataset == s.ins.dataset
                        && draft.request == request
                        && draft.selected == id
                        && draft.selection_epoch == s.ins.selection_epoch
                });
                if let Some(r) = r.as_proxy() {
                    s.find.update(cx, |q, cx| q.set_value("", w, cx));
                    if !restoring_drafts {
                        s.notes.update(cx, |n, cx| {
                            n.set_value(r.metadata.notes.clone().unwrap_or_default(), w, cx)
                        });
                        s.tags
                            .update(cx, |n, cx| n.set_value(r.metadata.tags.join(", "), w, cx));
                    }
                }
                s.ins.show_difference = difference.is_some();
                s.ins.difference = difference;
                let pending = r.as_proxy().is_some_and(pending_relay);
                s.ins.record = Some(r);
                if s.route == Route::Proxy {
                    s.format(w, cx);
                    // Close the race with a terminal event during detail load.
                    if pending {
                        s.refresh(w, cx);
                    }
                    if let Some(action) = s.ins.pending_action.take() {
                        s.run_row_action(action, w, cx);
                    }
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
        self.run(
            w,
            cx,
            async move {
                let mut view = body::Page::default();
                if let Some(r) = record.as_proxy() {
                    let req = &r.request;
                    match tab {
                        1 | 2 => {
                            view =
                                body_view::preview(r, tab == 1, mode, &path, &query, page, locale);
                            if tab == 2 && r.response.as_ref().is_some_and(|v| v.status_code == 304)
                            {
                                view.previous = body_view::history::previous(&backend, r).await;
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
                        5 => view = body::ws_page(r, page),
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
                Ok((view, lines, layout))
            },
            move |s, (view, lines, layout), _, _| {
                if s.ins.request != request {
                    return;
                }
                s.ins.navigation.loading = false;
                s.ins.navigation.source = layout;
                s.ins.install_body(request, view, lines, target);
            },
        );
    }
    pub(super) fn har(&self, import: bool, w: &Window, cx: &Cx) {
        self.har_selection(import, None, w, cx)
    }
    fn har_selection(&self, import: bool, ids: Option<Vec<String>>, w: &Window, cx: &Cx) {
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
            let reply = cx.prompt_for_new_path(
                &dirs::download_dir().unwrap_or_default(),
                Some("Qianlier.har"),
            );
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
                    let text = commands::traffic::export_traffic_har(&b.state, ids).await?;
                    tokio::fs::write(&file, text)
                        .await
                        .map_err(|e| e.to_string())?;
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
                    }
                },
            );
        }
    }
    fn reveal_after_switch(&mut self) {
        self.ins.reveal_selection = true;
        if self.ins.tree && !self.ins.selected.is_empty() {
            self.ins.groups.request_reveal(self.ins.selected.clone());
        }
    }

    pub(super) fn toggle_tree(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.route == Route::Proxy {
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
            return routes::capture::details(Arc::clone(record), self.ins.request, self.locale());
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
                                    s.run_row_action(action, w, cx);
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
                let editor = if tags {
                    Input::new(&self.tags).id("edit-tags").into_any_element()
                } else {
                    Textarea::new(&self.notes)
                        .h(rems(if short { 4. } else { 9. }))
                        .into_any_element()
                };
                return pane
                    .child(editor)
                    .child(button("save", self.t("Save", "保存")).on_click(cx.listener(
                        move |s, _, w, cx| {
                            let b = s.backend.clone();
                            let id = s.ins.selected.clone();
                            let epoch = s.ins.selection_epoch;
                            let text = s.notes.read(cx).value().to_string();
                            let values = s
                                .tags
                                .read(cx)
                                .value()
                                .split(',')
                                .map(str::trim)
                                .filter(|v| !v.is_empty())
                                .map(str::to_owned)
                                .collect();
                            s.run_named(
                                s.t("Couldn’t update the session", "无法更新会话"),
                                w,
                                cx,
                                async move {
                                    if tags {
                                        b.state
                                            .traffic_store
                                            .lock()
                                            .await
                                            .update_tags(&id, values)
                                            .map_err(|e| e.to_string())?;
                                    } else {
                                        commands::traffic::update_traffic_notes(
                                            &b.state,
                                            id.clone(),
                                            text,
                                        )
                                        .await?;
                                    }
                                    b.notify_traffic_changed();
                                    let record = load_record(&b, &id).await;
                                    Ok((id, record))
                                },
                                move |s, (id, record), w, cx| {
                                    if s.ins.selected == id && s.ins.selection_epoch == epoch {
                                        // A save can finish just after the terminal
                                        // update. Never replace it with an older handshake.
                                        if record
                                            .as_deref()
                                            .and_then(TrafficRecord::as_proxy)
                                            .is_some_and(pending_relay)
                                            && s.ins
                                                .record
                                                .as_deref()
                                                .and_then(TrafficRecord::as_proxy)
                                                .is_some_and(
                                                    qianlier::model::traffic::is_relay_update,
                                                )
                                        {
                                            return;
                                        }
                                        s.ins.record = record;
                                        if s.ins.record.is_none() {
                                            s.ins.begin_detail(String::new());
                                        }
                                        s.format(w, cx);
                                    }
                                },
                            );
                        },
                    )))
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
    use super::{Inspector, Projection, Row, TrafficRecord, hot_summary, project};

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
    fn route_return_is_discarded_when_dataset_generation_changes() {
        let mut state = Inspector::proxy();
        state.dataset = 7;
        state.selected = "route-return-source".into();
        state.leave_proxy_route();

        assert!(matches!(state.take_route_return(8), Some(None)));
        assert!(state.take_route_return(7).is_none());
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
    use super::{DetailLoadGate, Inspector, RouteDrafts, TrafficRecord, Workspace};
    use crate::{DesktopCommand, Route, WorkspaceEvent, mount};
    use gpui_kit::{
        AnyWindowHandle, AppContext, Entity, SharedString, TestAppContext,
        component::{Root, WindowExt},
        px, size,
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
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let owner = runtime.block_on(async { Arc::new(Backend::for_ui_tests()) });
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
                            "timed out: route={:?}, rows={}, selection={}, events={:?}",
                            s.route,
                            s.ins.rows.len(),
                            s.ins.selected,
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
        let app = Harness::new(cx);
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
            assert!(w.try_find("proxy-retry").is_none());
            assert_eq!(w.find("notifications").focused(), Some(true));
            w.press("enter", cx);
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
        for _ in 0..1031 {
            app.owner.state.traffic_tx.send(packet(1)).unwrap();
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
            assert!(service.connect(&DaoSettings::default()).await.is_err());
        });
        app.wait(cx, |s| s.status().starts_with("Failed"));
        assert!(
            app.events
                .borrow()
                .contains(&WorkspaceEvent::ServiceChanged("Starting".into()))
        );
        assert!(!app.owner.revision.has_changed().unwrap());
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
        cx.simulate_new_path_selection(|_| Some(dir.path().to_owned()));
        app.wait(cx, |_| {
            app.events
                .borrow()
                .iter()
                .any(|e| matches!(e, WorkspaceEvent::Notice(_)))
        });
        assert_eq!(exports(), 0);
        app.choose(cx, "request-more", "导出所选 HAR…");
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
        app.click(cx, id);
        app.wait(cx, |s| s.ins.record.is_some());
        app.click(cx, "WS");
        let first = |s: &Workspace| s.ins.tab == 5 && s.ins.page == 0 && s.ins.formatted.more;
        app.wait(cx, first);
        cx.update(|cx| {
            let s = app.view.read(cx);
            let lines = &s.ins.lines;
            assert_eq!(lines[0].as_ref(), "#0  C → S  Text  5 B");
            assert_eq!(lines[1].as_ref(), "\"Hello\"");
            assert_eq!(lines[2].as_ref(), "#1  S → C  Binary  2 B");
            assert!(lines[3].contains("01 02"));
            assert_eq!(lines.last().unwrap().as_ref(), "#99  S → C  Ping  0 B");
        });
        app.click(cx, "next");
        app.wait(cx, |s| s.ins.page == 1 && s.ins.lines.len() == 1);
        cx.update(|cx| {
            let s = app.view.read(cx);
            assert_eq!(s.ins.lines[0].as_ref(), "#100  S → C  Ping  0 B");
            assert!(!s.ins.formatted.more);
        });
        app.click(cx, "prev");
        app.wait(cx, first);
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
            selection_epoch: state.selection_epoch,
        });

        state.begin_detail("record-b".to_owned());

        assert!(state.route_drafts.is_none());
    }
}
