use super::tree::GroupKey;
use super::*;
use crate::Locale;
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::empty::Empty;
use qianlier::model::status::{ListenerState, StatusClass, StatusKind};
use ui::{Glyph, icon, icon_button, unit};

const ROW_INSET_LEFT: f32 = 6.;
const ROW_INSET_STEP: f32 = 12.;
const ROW_INSET_RIGHT: f32 = 8.;
const ROW_PRIMARY_MIN: f32 = 96.;
const ROW_TAIL_MAX: f32 = 112.;
const ROW_META_WIDTH: f32 = 96.;
const ROW_META_COMPACT_WIDTH: f32 = 48.;

fn shaped_host_title_width(title: &str, window: &Window) -> Pixels {
    let mut style = window.text_style();
    style.font_size = unit(13.).into();
    style.font_weight = FontWeight::SEMIBOLD;
    let font_size = style.font_size.to_pixels(window.rem_size());
    let run = style.to_run(title.len());
    window
        .text_system()
        .shape_line(title.to_owned().into(), font_size, &[run], None)
        .width()
}

pub(super) fn host_title_for_width(
    candidates: &HostTitleCandidates,
    available: Pixels,
    window: &Window,
) -> String {
    let mut literal_choice = None::<(String, Pixels)>;
    for (index, candidate) in candidates.literal.iter().enumerate() {
        let advance = shaped_host_title_width(candidate, window);
        if index == 0 && advance <= available {
            return candidate.clone();
        }
        if index > 0 && advance <= available {
            match literal_choice.as_ref() {
                Some((_, current)) if advance <= *current => {}
                _ => literal_choice = Some((candidate.clone(), advance)),
            }
        }
    }
    if let Some((title, _)) = literal_choice {
        return title;
    }
    let mut shortest = None::<(String, Pixels)>;
    for candidate in &candidates.literal {
        let advance = shaped_host_title_width(candidate, window);
        match shortest.as_ref() {
            Some((_, current)) if advance >= *current => {}
            _ => shortest = Some((candidate.clone(), advance)),
        }
    }
    shortest
        .map(|(title, _)| title)
        .unwrap_or_else(|| "…".to_owned())
}

fn row_indent(depth: usize) -> f32 {
    ROW_INSET_LEFT + ROW_INSET_STEP * depth as f32
}

// One unit-based height shared by host, path and leaf rows.
fn session_height(w: &Window) -> f32 {
    if w.viewport_size().height <= w.rem_size() * 37.5 {
        26.
    } else {
        28.
    }
}

// Let only the prefix shrink. The right-hand label keeps the trailing DNS
// labels and, crucially, the non-default port even in a deeply indented tree.
fn authority_parts(host: &str) -> (&str, &str) {
    let (hostname, port) = if let Some(rest) = host.strip_prefix('[') {
        match rest.split_once(']') {
            Some((_, after)) => {
                let end = host.len() - after.len();
                (&host[..end], after)
            }
            None => (host, ""),
        }
    } else {
        match host.rsplit_once(':') {
            Some((name, port)) if !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()) => {
                (name, &host[name.len()..])
            }
            _ => (host, ""),
        }
    };
    let tail = if hostname.starts_with('[') {
        hostname
    } else {
        let labels: Vec<&str> = hostname
            .split('.')
            .filter(|label| !label.is_empty())
            .collect();
        if labels.len() >= 2 {
            let start = hostname.len()
                - labels[labels.len() - 2].len()
                - 1
                - labels[labels.len() - 1].len();
            &hostname[start..]
        } else {
            hostname
        }
    };
    let cut = host.len() - (tail.len() + port.len());
    if host[cut..].chars().count() > 16 {
        let fallback = host.char_indices().rev().nth(8).map_or(0, |(i, _)| i);
        host.split_at(fallback)
    } else {
        host.split_at(cut)
    }
}

fn scheme_of(row: &Row) -> String {
    row.url
        .as_deref()
        .and_then(|url| {
            url.split_once("://")
                .map(|(scheme, _)| scheme.to_ascii_lowercase())
        })
        .unwrap_or_else(|| row.protocol_label().to_ascii_lowercase())
}

fn split_target<'a>(url: &'a str, method: &str) -> (&'a str, &'a str) {
    let stripped = without_http_scheme(url);
    let split = stripped.find(['/', '?']).unwrap_or(stripped.len());
    let (authority, path) = stripped.split_at(split);
    if matches!(method, "CONNECT" | "TUNNEL") {
        (authority, "")
    } else {
        (authority, path)
    }
}

fn authority_has_port(authority: &str) -> bool {
    if let Some(rest) = authority.strip_prefix('[') {
        rest.split_once(']')
            .is_some_and(|(_, after)| after.starts_with(':'))
    } else {
        authority
            .rsplit_once(':')
            .is_some_and(|(_, port)| !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()))
    }
}

fn effective_port(authority: &str, scheme: &str) -> String {
    let explicit = if let Some(rest) = authority.strip_prefix('[') {
        rest.split_once(']')
            .and_then(|(_, after)| after.strip_prefix(':'))
            .filter(|port| !port.is_empty())
    } else {
        authority
            .rsplit_once(':')
            .map(|(_, port)| port)
            .filter(|port| !port.is_empty() && port.chars().all(|c| c.is_ascii_digit()))
    };
    explicit.map(str::to_owned).unwrap_or_else(|| match scheme {
        "https" | "wss" => "443".into(),
        "http" | "ws" => "80".into(),
        _ => String::new(),
    })
}

fn leaf_name(path: &str) -> &str {
    let path = path.split(['?', '#']).next().unwrap_or(path);
    if path.is_empty() || path == "/" {
        return path;
    }
    let trimmed = path.trim_end_matches('/');
    trimmed.rsplit('/').next().unwrap_or(trimmed)
}

// Keep the last path segment fixed while the leading directories may shrink.
fn split_path_tail(path: &str, max_chars: usize) -> (&str, &str) {
    if path.is_empty() {
        return ("", "");
    }
    let cut = path.rfind('/').unwrap_or(0);
    let tail = &path[cut..];
    if tail.chars().count() > max_chars {
        let keep = max_chars.saturating_sub(1);
        let offset = tail
            .char_indices()
            .rev()
            .nth(keep)
            .map_or(0, |(index, _)| index);
        (&path[..cut + offset], &path[cut + offset..])
    } else {
        (&path[..cut], tail)
    }
}

// Classify each host group once per projection so rows never scan siblings.
pub(super) fn assign_target_context(rows: &mut [Row]) {
    use std::collections::{HashMap, HashSet};

    #[derive(Default)]
    struct GroupContext {
        ports: HashSet<String>,
        schemes: HashSet<String>,
        leaf_targets: HashMap<String, HashSet<String>>,
    }

    let mut groups: HashMap<String, GroupContext> = HashMap::new();
    for row in rows.iter() {
        if row.record_type != "Proxy" || row.capture.is_some() {
            continue;
        }
        let host = tree::host_key(row);
        let scheme = scheme_of(row);
        let method = row.method.as_deref().unwrap_or_default();
        let url = row.url.as_deref().unwrap_or(&row.title);
        let (authority, path) = split_target(url, method);
        let port = effective_port(authority, &scheme);
        let leaf = leaf_name(path).to_owned();
        let target = format!("{scheme}://{authority}:{port}|{path}");
        let group = groups.entry(host).or_default();
        group.ports.insert(port);
        group.schemes.insert(scheme);
        group.leaf_targets.entry(leaf).or_default().insert(target);
    }
    for row in rows.iter_mut() {
        if row.record_type != "Proxy" || row.capture.is_some() {
            continue;
        }
        let host = tree::host_key(row);
        let method = row.method.as_deref().unwrap_or_default();
        let url = row.url.as_deref().unwrap_or(&row.title);
        let (_, path) = split_target(url, method);
        let leaf = leaf_name(path).to_owned();
        if let Some(group) = groups.get(&host) {
            row.target_context = TargetContext {
                mixed_port: group.ports.len() > 1,
                mixed_scheme: group.schemes.len() > 1,
                ambiguous_leaf: group
                    .leaf_targets
                    .get(&leaf)
                    .is_some_and(|targets| targets.len() > 1),
            };
        }
    }
}

#[derive(Default, Debug, PartialEq, Eq)]
struct TargetDisplay {
    scheme: Option<String>,
    host_prefix: String,
    host_suffix: String,
    path_prefix: String,
    path_tail: String,
}

fn target_display(row: &Row, ancestors_visible: bool) -> TargetDisplay {
    let method = row.method.as_deref().unwrap_or_default();
    let url = row.url.as_deref().unwrap_or(&row.title);
    let (authority, mut path) = split_target(url, method);
    let authority = if authority.is_empty() {
        row.host.as_deref().unwrap_or_default()
    } else {
        authority
    };
    let context = row.target_context;
    let scheme = context.mixed_scheme.then(|| scheme_of(row));
    let shorten = ancestors_visible
        && row.depth > 1
        && !matches!(method, "CONNECT" | "TUNNEL")
        && !context.mixed_port
        && !context.mixed_scheme
        && !context.ambiguous_leaf;
    if shorten
        && let Some(prefix) = tree::directories(row).nth(row.depth - 2)
        && let Some(rest) = path.strip_prefix(prefix)
    {
        path = rest;
    }
    let explicit = context
        .mixed_port
        .then(|| {
            let port = effective_port(authority, &scheme_of(row));
            (!port.is_empty() && !authority_has_port(authority))
                .then(|| format!("{authority}:{port}"))
        })
        .flatten();
    let authority = explicit.as_deref().unwrap_or(authority);
    let (host_prefix, host_suffix) = authority_parts(authority);
    let (path_prefix, path_tail) = split_path_tail(path, 16);
    TargetDisplay {
        scheme,
        host_prefix: host_prefix.to_owned(),
        host_suffix: host_suffix.to_owned(),
        path_prefix: path_prefix.to_owned(),
        path_tail: path_tail.to_owned(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum MetaFit {
    None,
    Compact,
    Full,
}

#[derive(Clone, Copy)]
struct RowFit {
    show_method: bool,
    meta: MetaFit,
    show_ssl: bool,
    show_content: bool,
    show_replay: bool,
    show_device: bool,
    show_allowlist: bool,
}

fn method_width(method: &str) -> f32 {
    (method.chars().count() as f32 * 6. + 2.).clamp(24., 44.)
}

#[derive(Clone, Copy, Default)]
struct RowFlags {
    ssl: bool,
    content: bool,
    replay: bool,
    device: bool,
    allowlist: bool,
    meta: bool,
    both_meta: bool,
}

fn row_fit(usable: f32, method: &str, status: &StatusClass, flags: RowFlags) -> RowFit {
    let ordinary = matches!(status.kind, StatusKind::Success | StatusKind::NotModified);
    let status_full = 14. + 4. + method_width(method) + 4. + 24.;
    let status_compact = 14. + 4. + 24.;
    let item_width = |item: &str| -> f32 {
        match item {
            "ssl" | "content" | "replay" | "device" => 12.,
            "allowlist" | "favorite" => 20.,
            _ => 0.,
        }
    };
    let tail_width = |items: &[&str]| -> f32 {
        let sum: f32 = items.iter().map(|item| item_width(item)).sum();
        sum + 4. * items.len().saturating_sub(1) as f32
    };
    let meta_width = |meta: MetaFit| -> f32 {
        if !flags.meta {
            return 0.;
        }
        match meta {
            MetaFit::None => 0.,
            MetaFit::Compact => ROW_META_COMPACT_WIDTH + 4.,
            MetaFit::Full => {
                if flags.both_meta {
                    ROW_META_WIDTH + 4.
                } else {
                    ROW_META_COMPACT_WIDTH + 4.
                }
            }
        }
    };
    let total = |show_method: bool, items: &[&str], meta: MetaFit| -> f32 {
        let status = if show_method {
            status_full
        } else {
            status_compact
        };
        status + 8. + ROW_PRIMARY_MIN + tail_width(items) + meta_width(meta)
    };
    let initial: Vec<&'static str> = [
        flags.ssl.then_some("ssl"),
        flags.content.then_some("content"),
        flags.replay.then_some("replay"),
        flags.device.then_some("device"),
        flags.allowlist.then_some("allowlist"),
        Some("favorite"),
    ]
    .into_iter()
    .flatten()
    .collect();
    let drop_order = ["device", "replay", "content", "allowlist", "ssl"];
    let fits = |show_method: bool, items: &[&'static str], meta: MetaFit| -> bool {
        total(show_method, items, meta) <= usable && tail_width(items) <= ROW_TAIL_MAX
    };
    let initial_meta = if flags.meta {
        if flags.both_meta {
            MetaFit::Full
        } else {
            MetaFit::Compact
        }
    } else {
        MetaFit::None
    };
    let attempt =
        |show_method: bool, items: &mut Vec<&'static str>, start: MetaFit| -> (bool, MetaFit) {
            let mut meta = start;
            loop {
                if fits(show_method, items, meta) {
                    return (true, meta);
                }
                meta = match meta {
                    MetaFit::Full => MetaFit::Compact,
                    MetaFit::Compact => MetaFit::None,
                    MetaFit::None => break,
                };
            }
            for name in drop_order {
                if let Some(index) = items.iter().position(|item| *item == name) {
                    items.remove(index);
                    if fits(show_method, items, MetaFit::None) {
                        return (true, MetaFit::None);
                    }
                }
            }
            (fits(show_method, items, MetaFit::None), MetaFit::None)
        };
    let mut items = initial.clone();
    let mut show_method = true;
    let (mut ok, mut meta) = attempt(show_method, &mut items, initial_meta);
    if !ok && ordinary {
        show_method = false;
        items = initial;
        let (compact_ok, compact_meta) = attempt(show_method, &mut items, initial_meta);
        ok = compact_ok;
        meta = compact_meta;
    }
    let _ = ok;
    let has = |name: &str| items.contains(&name);
    RowFit {
        show_method,
        meta,
        show_ssl: has("ssl"),
        show_content: has("content"),
        show_replay: has("replay"),
        show_device: has("device"),
        show_allowlist: has("allowlist"),
    }
}

pub(super) fn format_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.)
    } else {
        format!("{:.1} MB", bytes as f64 / (1024. * 1024.))
    }
}

fn row_meta(row: &Row) -> Option<String> {
    let duration = row.duration_ms.map(|ms| format!("{ms} ms"));
    let size = row.response_size.map(format_size);
    match (duration, size) {
        (Some(duration), Some(size)) => Some(format!("{duration} · {size}")),
        (Some(duration), None) => Some(duration),
        (None, Some(size)) => Some(size),
        (None, None) => None,
    }
}

fn meta_parts(row: &Row) -> (Option<String>, Option<String>) {
    (
        row.duration_ms.map(|ms| format!("{ms} ms")),
        row.response_size.map(format_size),
    )
}

fn meta_text(duration: Option<&str>, size: Option<&str>, fit: MetaFit) -> Option<String> {
    match fit {
        MetaFit::None => None,
        MetaFit::Compact => duration.or(size).map(str::to_owned),
        MetaFit::Full => match (duration, size) {
            (Some(duration), Some(size)) => Some(format!("{duration} · {size}")),
            (Some(duration), None) => Some(duration.to_owned()),
            (None, Some(size)) => Some(size.to_owned()),
            (None, None) => None,
        },
    }
}

fn group_a11y(row: &Row, locale: Locale, closed: bool) -> String {
    let kind = match (locale, row.group_key()) {
        (Locale::En, Some(GroupKey::Tunnel(_))) => "CONNECT tunnel group".to_owned(),
        (Locale::ZhCn, Some(GroupKey::Tunnel(_))) => "CONNECT 隧道组".to_owned(),
        (Locale::En, _) if row.depth == 0 => "Host group".to_owned(),
        (Locale::En, _) => format!("Path group level {}", row.depth),
        (Locale::ZhCn, _) if row.depth == 0 => "主机组".to_owned(),
        (Locale::ZhCn, _) => format!("路径组第 {} 层", row.depth),
    };
    let state = if closed {
        locale.text("collapsed", "已折叠")
    } else {
        locale.text("expanded", "已展开")
    };
    let count = match locale {
        Locale::En => format!("{} sessions", row.count),
        Locale::ZhCn => format!("{} 条会话", row.count),
    };
    let mut label = format!("{kind} · {} · {count} · {state}", row.title);
    if let Some(status) = row.bucket.as_ref().and_then(|bucket| bucket.status) {
        label.push_str(" · ");
        if let Some(code) = group_status_code(row) {
            label.push_str(&code.to_string());
            label.push_str(" · ");
        }
        label.push_str(super::status::kind_description(status.kind, locale));
    }
    if row.added > 0 {
        label.push_str(" · ");
        match locale {
            Locale::En => label.push_str(&format!("{} new", row.added)),
            Locale::ZhCn => label.push_str(&format!("新增 {}", row.added)),
        }
    }
    label
}

fn group_display_title(row: &Row, parent_visible: bool) -> String {
    if parent_visible && let Some(GroupKey::Tunnel(key)) = row.group_key() {
        format!(":{}", key.port)
    } else if row.depth == 0 && matches!(row.group_key(), Some(GroupKey::Host(_))) {
        row.display_title
            .as_ref()
            .and_then(|candidates| candidates.literal.first())
            .cloned()
            .unwrap_or_else(|| row.title.clone())
    } else {
        row.title.clone()
    }
}

fn group_status_code(row: &Row) -> Option<u16> {
    row.bucket.as_ref().and_then(|bucket| bucket.response_code)
}

fn tunnel_failure_label(row: &Row, locale: Locale) -> Option<&'static str> {
    match row.bucket.as_ref()?.state {
        StatusKind::ConnectClientTlsFailed => {
            Some(locale.text("Local TLS failed", "本地 TLS 失败"))
        }
        StatusKind::ConnectDialFailed => Some(locale.text("Dial failed", "上游拨号失败")),
        _ => None,
    }
}

// A leaf may shorten its path only when every visible ancestor group row is
// still on screen above it (host, then each directory). Keys come from the
// same typed constructors as grouping, reveal and keyboard navigation.
fn ancestors_visible(rows: &[Row], first: usize, ix: usize) -> bool {
    if ix < first {
        return false;
    }
    let row = &rows[ix];
    let host = tree::host_key(row);
    let mut keys = vec![tree::GroupKey::Host(host.clone()).id()];
    if row.depth > 1 {
        keys.extend(tree::directories(row).take(row.depth - 1).map(|dir| {
            tree::GroupKey::Path {
                host: host.clone(),
                prefix: dir.to_owned(),
            }
            .id()
        }));
    }
    keys.iter()
        .all(|key| (first..ix).any(|index| rows[index].id == *key))
}

// Compute against this frame's geometry, including fractional wheel offsets.
// The list still measures and renders only its visible range.
struct PinnedSelection {
    owner: WeakEntity<Workspace>,
    ix: usize,
}

impl UniformListDecoration for PinnedSelection {
    fn compute(
        &self,
        _: std::ops::Range<usize>,
        bounds: Bounds<Pixels>,
        offset: Point<Pixels>,
        height: Pixels,
        _: usize,
        w: &mut Window,
        cx: &mut App,
    ) -> AnyElement {
        let y = height * self.ix as f32 + offset.y;
        let bottom = (bounds.size.height - height).max(Pixels::ZERO);
        if (Pixels::ZERO..=bottom).contains(&y) {
            return div().into_any_element();
        }
        let Some(owner) = self.owner.upgrade() else {
            return div().into_any_element();
        };
        owner.update(cx, |s, cx| {
            if s.ins.selected_ix != Some(self.ix) {
                return div().into_any_element();
            }
            div()
                .id("pinned-session")
                .relative()
                .top(y.clamp(Pixels::ZERO, bottom) - offset.y)
                .w(bounds.size.width)
                .h(height)
                .bg(cx.theme().background)
                .occlude()
                .child(s.row(self.ix, false, false, w, cx))
                .into_any_element()
        })
    }
}

pub(super) fn status_color(code: Option<u16>, cx: &App) -> Hsla {
    match code.map(|v| v / 100) {
        Some(2) => cx.theme().success,
        Some(3) => cx.theme().info,
        Some(4) => cx.theme().warning,
        Some(5) => cx.theme().danger,
        _ => cx.theme().muted_foreground,
    }
}

pub(super) fn method_color(method: &str, cx: &App) -> Hsla {
    match method {
        "GET" | "HEAD" => cx.theme().info,
        _ => cx.theme().foreground,
    }
}

fn protocol_color(protocol: &str, cx: &App) -> Hsla {
    match protocol {
        "UDP" => cx.theme().warning,
        "TLS" | "TLSv13" | "HTTPS" | "QUIC" => cx.theme().success,
        "DNS" => ui::palette(cx).code_key,
        "TCP" => cx.theme().info,
        "ICMP" => cx.theme().danger,
        _ => cx.theme().foreground,
    }
}

// The header and packet row share all seven tracks. At minimum width
// endpoints move to a second line instead of compressing into tiny columns.
fn packet_grid(values: [String; 7], narrow: bool, header: bool, cx: &App) -> Div {
    let mut line = h_flex()
        .w_full()
        .min_w_0()
        .when(header, |line| line.font_weight(FontWeight::MEDIUM))
        .when(!header, |line| {
            line.font_family(cx.theme().mono_font_family.clone())
        })
        .text_size(unit(12.));
    let widths = if narrow {
        [42., 119., 0., 0., 72., 58., 0.]
    } else {
        [56., 124., 0., 0., 92., 76., 88.]
    };
    for (ix, value) in values.into_iter().enumerate() {
        if narrow && matches!(ix, 2 | 3) {
            continue;
        }
        let width = widths[ix];
        let mut cell = div()
            .truncate()
            .min_w_0()
            .when(ix != 6, |c| c.pr_2())
            .when(matches!(ix, 0 | 5 | 6), |c| c.text_right())
            .when(width > 0., |c| c.w(unit(width)).flex_shrink_0())
            .when(width == 0., |c| c.flex_1());
        if !header && ix == 4 {
            cell = cell.text_color(protocol_color(&value, cx));
        }
        if header || ix == 0 {
            cell = cell.text_color(cx.theme().muted_foreground);
        }
        let cell = cell.child(value);
        #[cfg(test)]
        let cell = cell
            .id((
                if header {
                    "packet-heading"
                } else {
                    "packet-cell"
                },
                ix,
            ))
            .test_support();
        line = line.child(cell);
    }
    line
}

#[derive(Clone, Copy)]
pub(super) enum RowAction {
    CopyUrl,
    InspectUrl,
    Export,
    Favorite,
    Curl,
    Replay,
    Tags,
    Notes,
}

impl Workspace {
    fn open_row_action(&mut self, id: &str, action: RowAction, w: &mut Window, cx: &mut Cx) {
        if self.route != Route::Proxy
            || !self
                .ins
                .rows
                .iter()
                .any(|row| row.is_entity() && row.id == id)
        {
            self.alert(self.t("Session no longer in list", "会话已移出列表"), w, cx);
            return;
        }
        self.ins.filters.open = false;
        self.select_detail(id.to_owned(), w, cx);
        if self.ins.record.is_some() {
            self.run_row_action(action, w, cx);
        } else {
            self.ins.pending_action = Some(action);
        }
    }

    pub(super) fn run_row_action(&mut self, action: RowAction, w: &mut Window, cx: &mut Cx) {
        match action {
            RowAction::Favorite => self.toggle_favorite(&self.ins.selected.clone(), w, cx),
            RowAction::Export => {
                self.har_selection(false, Some(vec![self.ins.selected.clone()]), w, cx)
            }
            RowAction::InspectUrl => {
                if let Some(r) = self.ins.record.as_ref().and_then(|r| r.as_proxy()) {
                    self.inspect_text(self.t("Full URL", "完整网址"), request_url(r), w, cx);
                }
            }
            RowAction::CopyUrl => {
                if let Some(r) = self.ins.record.as_ref().and_then(|r| r.as_proxy()) {
                    cx.write_to_clipboard(ClipboardItem::new_string(request_url(r)));
                    self.proxy_feedback(self.t("URL copied", "已复制 URL"), w, cx);
                }
            }
            RowAction::Curl => self.copy_curl(w, cx),
            RowAction::Replay => self.replay_selected(w, cx),
            RowAction::Tags | RowAction::Notes => {
                self.ins.show_details = true;
                self.select_detail_tab(
                    if matches!(action, RowAction::Tags) {
                        6
                    } else {
                        7
                    },
                    w,
                    cx,
                );
                cx.notify();
            }
        }
    }

    fn row_allowlist_button(&self, row: &Row, cx: &Cx) -> Button {
        let target = AllowlistTarget::from_request(
            row.host.as_deref(),
            row.url.as_deref().unwrap_or(row.title.as_str()),
        );
        let locale = self.locale();
        let id = format!("allowlist-{}", row.id);
        match target {
            AllowlistTarget::Host(host) if target.listed(&self.settings) => {
                let label = locale.text(
                    "Already in HTTPS decryption allowlist",
                    "已加入 HTTPS 解密白名单",
                );
                let tip = format!("{label} · {host}");
                Button::new(id)
                    .xsmall()
                    .size_5()
                    .ghost()
                    .icon(ui::icon(ui::Glyph::Check).size_3())
                    .toggled(true)
                    .bg(cx.theme().secondary)
                    .text_color(cx.theme().foreground)
                    .disabled(true)
                    .accessibility_label(tip.clone())
                    .tooltip_show_delay(Duration::from_millis(420))
                    .tooltip(tip)
            }
            AllowlistTarget::Host(host) => {
                let label =
                    locale.text("Add to HTTPS decryption allowlist", "加入 HTTPS 解密白名单");
                let tip = format!("{label} · {host}");
                Button::new(id)
                    .xsmall()
                    .size_5()
                    .ghost()
                    .icon(ui::icon(ui::Glyph::LockOpen).size_3())
                    .disabled(self.ssl_busy)
                    .accessibility_label(tip.clone())
                    .tooltip_show_delay(Duration::from_millis(420))
                    .tooltip(tip)
                    .on_click(cx.listener(move |s, _, w, cx| {
                        cx.stop_propagation();
                        s.change_ssl_host(host.clone(), false, w, cx);
                    }))
            }
            AllowlistTarget::Ipv6Literal(_) | AllowlistTarget::Invalid => {
                let tip = target.reason(locale).unwrap_or_default().to_owned();
                Button::new(id)
                    .xsmall()
                    .size_5()
                    .ghost()
                    .icon(ui::icon(ui::Glyph::LockOpen).size_3())
                    .disabled(true)
                    .accessibility_label(tip.clone())
                    .tooltip_show_delay(Duration::from_millis(420))
                    .tooltip(tip)
            }
        }
    }

    fn row_usable_width(&self, w: &Window, depth: usize) -> f32 {
        let rem = f32::from(w.rem_size());
        if rem <= 0. {
            return 0.;
        }
        let compact = w.viewport_size().width <= w.rem_size() * 45.;
        let narrow = w.viewport_size().width < w.rem_size() * 45.;
        let rail = if narrow { 44. } else { 54. };
        let pane = if compact {
            w.viewport_size().width - w.rem_size() * (rail / 16.)
        } else {
            self.session_preference(w)
        };
        let pane_units = f32::from(pane) * 16. / rem;
        (pane_units - row_indent(depth) - ROW_INSET_RIGHT).max(0.)
    }

    fn listener_state(&self, host: &str) -> ListenerState {
        let saved = self
            .settings
            .ssl_proxying_hosts
            .iter()
            .any(|entry| entry == host);
        let runtime = self
            .runtime_ssl_hosts
            .as_ref()
            .map(|hosts| hosts.contains(host));
        super::status::listener_state(saved, runtime)
    }

    fn row(
        &self,
        ix: usize,
        narrow: bool,
        grouped: bool,
        w: &Window,
        cx: &mut Cx,
    ) -> impl IntoElement + use<> {
        let r = &self.ins.rows[ix];
        let selected = r.is_entity() && r.id == self.ins.selected;
        let id = r.id.clone();
        let menu_id = id.clone();
        let click_group = r.group_key().cloned();
        let mut row = h_flex()
            .id(SharedString::from(id.clone()))
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .aria_selected(selected)
            .when(r.is_entity() && r.record_type == "Proxy", |v| {
                v.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |s, _, w, cx| {
                        s.select(&menu_id, w, cx);
                    }),
                )
            })
            .when(selected, |d| {
                if r.record_type == "Proxy" {
                    d.bg(cx.theme().secondary)
                } else {
                    d.bg(cx.theme().secondary).rounded(cx.theme().radius)
                }
            })
            .when(!selected, |d| d.hover(|v| v.bg(cx.theme().list_hover)))
            .on_click(cx.listener(move |s, _, w, cx| {
                w.focus(&s.list_focus, cx);
                if let Some(key) = click_group.clone() {
                    s.toggle_group(key, w, cx);
                } else {
                    s.select(&id, w, cx);
                }
            }));
        let url = r.url.as_deref().unwrap_or(&r.title);
        if let Some(raw) = &r.capture {
            let ms = raw.timestamp.rem_euclid(86_400_000);
            let time = format!(
                "{:02}:{:02}:{:02}.{:03}",
                ms / 3_600_000,
                ms / 60_000 % 60,
                ms / 1000 % 60,
                ms % 1000
            );
            let seq = packet_number(&r.id).unwrap_or("—");
            let size = r.response_size.unwrap_or_default().to_string();
            let cells = packet_grid(
                [
                    seq.to_owned(),
                    time.clone(),
                    raw.source.clone(),
                    raw.destination.clone(),
                    r.protocol.clone(),
                    size.clone(),
                    r.captured_length
                        .map_or_else(|| "—".into(), |len| len.to_string()),
                ],
                narrow,
                false,
                cx,
            );
            row = row
                .h(unit(if narrow { 44. } else { 30. }))
                .border_b_1()
                .border_color(cx.theme().table_row_border)
                .aria_label(format!(
                    "{seq} {time} {} → {} {} {size} B",
                    raw.source, raw.destination, r.protocol
                ))
                .child(
                    v_flex()
                        .pl(unit(12.))
                        .pr_3()
                        .flex_1()
                        .min_w_0()
                        .child(cells)
                        .when(narrow, |d| {
                            d.child(
                                div()
                                    .text_size(unit(11.))
                                    .truncate()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!("{} → {}", raw.source, raw.destination)),
                            )
                        }),
                );
        } else {
            let locale = self.locale();
            let method = r.method.as_deref().unwrap_or_default();
            let passthrough =
                method == "CONNECT" && r.inspection == Some(proxy::InspectionMode::TlsPassthrough);
            let status = r.status_class();
            let content = r.content_class();
            let content_glyph = ui::state_glyph(content.glyph).filter(|_| content.evidenced);
            let secure = r.protocol_label() == "HTTPS";
            let connect = matches!(method, "CONNECT" | "TUNNEL");
            let has_ssl = secure && !connect;
            let marked = self.ins.filters.favorites.contains(&r.id);
            let has_device = r.tunnel || r.device_hint.is_some() || r.device_name.is_some();
            let has_replay = r.replay_of.is_some();
            let meta = row_meta(r);
            let (duration, size) = meta_parts(r);
            let has_meta = duration.is_some() || size.is_some();
            let both_meta = duration.is_some() && size.is_some();
            let usable = self.row_usable_width(w, r.depth);
            let flags = RowFlags {
                ssl: has_ssl,
                content: content_glyph.is_some(),
                replay: has_replay,
                device: has_device,
                allowlist: passthrough,
                meta: has_meta,
                both_meta,
            };
            let fit = status.as_ref().map_or_else(
                || RowFit {
                    show_method: true,
                    meta: if has_meta {
                        if both_meta {
                            MetaFit::Full
                        } else {
                            MetaFit::Compact
                        }
                    } else {
                        MetaFit::None
                    },
                    show_ssl: has_ssl,
                    show_content: content_glyph.is_some(),
                    show_replay: has_replay,
                    show_device: has_device,
                    show_allowlist: passthrough,
                },
                |status| row_fit(usable, method, status, flags),
            );
            let mut extras = Vec::new();
            if r.graphql {
                extras.push(self.t("GraphQL", "GraphQL").to_owned());
            }
            if !r.tags.is_empty() {
                extras.push(format!("{}: {}", self.t("Tags", "标签"), r.tags.join(", ")));
            }
            let extras = extras.join(" · ");
            let mut tip = format!(
                "{method} {url}\n{} · {}",
                r.origin(locale),
                meta.as_deref().unwrap_or("—")
            );
            if !extras.is_empty() {
                tip.push('\n');
                tip.push_str(&extras);
            }
            if let Some(status) = &status {
                let _ = status;
                tip.push('\n');
                tip.push_str(&r.status_a11y(locale));
            }
            if passthrough {
                tip.push('\n');
                tip.push_str(self.t(
                    "TLS pass-through · not decrypted; no URL, request or response content",
                    "TLS 透传 · 未解密，没有 URL、请求或响应内容",
                ));
            }
            let muted = cx.theme().muted_foreground;
            row = row
                .relative()
                .items_center()
                .h(unit(session_height(w)))
                .pl(unit(row_indent(r.depth)))
                .pr(unit(ROW_INSET_RIGHT))
                .gap_1();
            if r.is_group() {
                let closed = r
                    .group_key()
                    .is_some_and(|key| self.ins.groups.is_folded(key));
                let host = r
                    .host
                    .as_deref()
                    .and_then(commands::ssl_proxying::normalize_host)
                    .filter(|_| r.depth == 0);
                let label = group_a11y(r, locale, closed);
                let display_title = group_display_title(r, grouped);
                let common_code = group_status_code(r);
                let failure_label = tunnel_failure_label(r, locale);
                let group_key = r.group_key().cloned();
                let title = if r.depth == 0
                    && matches!(r.group_key(), Some(GroupKey::Host(_)))
                    && let Some(candidates) = r.display_title.clone()
                {
                    let full_host = r.title.clone();
                    let title_id = format!("group-title-{}", r.id);
                    container_query(move |size, window, _cx| {
                        let rendered = host_title_for_width(&candidates, size.width, window);
                        let tooltip_host = full_host.clone();
                        let title = div()
                            .id(title_id.clone())
                            .size_full()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(unit(13.))
                            .child(rendered)
                            .tooltip(move |w, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(tooltip_host.clone())
                                    .build(w, cx)
                            });
                        #[cfg(test)]
                        let title = title.test_support();
                        title
                    })
                    .flex_1()
                    .min_w_0()
                    .into_any_element()
                } else {
                    div()
                        .truncate()
                        .when(r.depth == 0, |d| {
                            d.font_weight(FontWeight::SEMIBOLD).text_size(unit(13.))
                        })
                        .when(r.depth > 0, |d| {
                            d.font_family(cx.theme().mono_font_family.clone())
                        })
                        .flex_1()
                        .min_w_0()
                        .child(display_title)
                        .into_any_element()
                };
                row = row
                    .tab_stop(true)
                    .aria_expanded(!closed)
                    .aria_label(label)
                    .when(r.depth == 0 && !selected, |v| v.bg(cx.theme().sidebar))
                    .focus_visible(|v| v.border_1().border_color(cx.theme().ring))
                    .on_key_down(cx.listener(move |s, e: &KeyDownEvent, w, cx| {
                        let key = e.keystroke.key.as_str();
                        if matches!(key, "enter" | "space")
                            || (key == "left" && !closed)
                            || (key == "right" && closed)
                        {
                            if let Some(group_key) = group_key.clone() {
                                s.toggle_group(group_key, w, cx);
                            }
                            cx.stop_propagation();
                        }
                    }))
                    .child(icon(if closed {
                        Glyph::ChevronRight
                    } else {
                        Glyph::ChevronDown
                    }))
                    .when(r.depth > 0, |v| {
                        v.child(icon(Glyph::ListTree).text_color(muted))
                    })
                    .when_some(
                        r.bucket.as_ref().and_then(|bucket| bucket.status),
                        |v, status| {
                            v.when_some(ui::state_glyph(status.glyph), |v, glyph| {
                                v.child(icon(glyph).text_color(ui::state_color(status.tone, cx)))
                            })
                        },
                    )
                    .child(title)
                    .when_some(common_code, |v, code| {
                        let code = div()
                            .flex_shrink_0()
                            .text_size(unit(11.))
                            .text_color(muted)
                            .font_family(cx.theme().mono_font_family.clone())
                            .child(code.to_string());
                        #[cfg(test)]
                        let code = code
                            .id(format!("tunnel-status-code-{}", r.id))
                            .test_support();
                        v.child(code)
                    })
                    .when_some(failure_label, |v, label| {
                        let label = div()
                            .flex_shrink_0()
                            .text_size(unit(11.))
                            .text_color(muted)
                            .child(label);
                        #[cfg(test)]
                        let label = label
                            .id(format!("tunnel-failure-label-{}", r.id))
                            .test_support();
                        v.child(label)
                    })
                    .child({
                        let count = div()
                            .flex_shrink_0()
                            .text_size(unit(11.))
                            .text_color(muted)
                            .font_family(cx.theme().mono_font_family.clone())
                            .child(format!("×{}", r.count));
                        #[cfg(test)]
                        let count = count
                            .id(format!("tunnel-session-count-{}", r.id))
                            .test_support();
                        count
                    })
                    .when(r.added > 0, |v| {
                        v.child(
                            div()
                                .flex_shrink_0()
                                .text_size(unit(11.))
                                .text_color(cx.theme().info)
                                .child(format!("+{}", r.added)),
                        )
                    })
                    .when_some(host, |v, host| {
                        let state = self.listener_state(&host);
                        let pressed = super::status::listener_pressed(state);
                        let tip =
                            format!("{} · {host}", super::status::listener_label(state, locale));
                        let label = super::status::listener_a11y(state, &host, locale);
                        let glyph = if pressed {
                            Glyph::LockOpen
                        } else {
                            Glyph::Shield
                        };
                        let warning = matches!(
                            state,
                            ListenerState::RestartRequired | ListenerState::RemovedPendingRestart
                        );
                        let click_host = host.clone();
                        v.child(
                            Button::new(format!("listen-{host}"))
                                .xsmall()
                                .size_5()
                                .ghost()
                                .icon(icon(glyph).size_3())
                                .toggled(pressed)
                                .when(pressed, |b| {
                                    b.bg(cx.theme().secondary).text_color(cx.theme().foreground)
                                })
                                .when(warning, |b| b.text_color(cx.theme().warning))
                                .accessibility_label(label)
                                .tooltip(tip)
                                .tooltip_show_delay(Duration::from_millis(420))
                                .disabled(self.ssl_busy)
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    cx.stop_propagation();
                                    s.change_ssl_host(click_host.clone(), pressed, w, cx);
                                })),
                        )
                    });
            } else {
                let code = status
                    .as_ref()
                    .and_then(|status| status.code)
                    .map_or_else(|| "—".to_owned(), |code| code.to_string());
                let mut aria = format!("{method} {code} {url}");
                let description = r.status_description(locale);
                if !description.is_empty() {
                    aria.push_str(" · ");
                    aria.push_str(&description);
                }
                aria.push_str(" · ");
                aria.push_str(&r.origin(locale));
                if !extras.is_empty() {
                    aria.push_str(" · ");
                    aria.push_str(&extras);
                }
                if passthrough {
                    aria.push_str(" · ");
                    aria.push_str(self.t(
                        "TLS pass-through, not decrypted: no URL, request or response content",
                        "TLS 透传，未解密，没有 URL、请求或响应内容",
                    ));
                }
                if selected {
                    aria.push_str(" · ");
                    aria.push_str(self.t("selected", "已选中"));
                }
                row = row.aria_label(aria).tooltip(move |w, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(w, cx)
                });
                if let Some(status) = status {
                    if let Some(glyph) = ui::state_glyph(status.glyph) {
                        let icon_el = div()
                            .flex_shrink_0()
                            .child(icon(glyph).text_color(ui::state_color(status.tone, cx)));
                        #[cfg(test)]
                        let icon_el = icon_el.id(format!("row-status-{}", r.id)).test_support();
                        row = row.child(icon_el);
                    }
                    if fit.show_method {
                        let method_el = div()
                            .w(unit(method_width(method)))
                            .flex_shrink_0()
                            .text_size(unit(10.))
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_color(muted)
                            .truncate()
                            .child(method.to_owned());
                        #[cfg(test)]
                        let method_el = method_el.id(format!("row-method-{}", r.id)).test_support();
                        row = row.child(method_el);
                    }
                    let code_el = div()
                        .w(unit(24.))
                        .flex_shrink_0()
                        .text_size(unit(11.))
                        .font_family(cx.theme().mono_font_family.clone())
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(ui::state_color(status.tone, cx))
                        .truncate()
                        .child(
                            status
                                .code
                                .map_or_else(|| "—".into(), |code| code.to_string()),
                        );
                    #[cfg(test)]
                    let code_el = code_el.id(format!("row-code-{}", r.id)).test_support();
                    row = row.child(code_el);
                }
                let display = target_display(r, grouped);
                let mut target = h_flex()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .items_center()
                    .text_size(unit(13.))
                    .font_weight(if selected {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::MEDIUM
                    });
                if let Some(scheme) = &display.scheme {
                    target = target.child(
                        div()
                            .flex_shrink_0()
                            .text_color(muted)
                            .child(format!("{scheme}://")),
                    );
                }
                if !display.host_prefix.is_empty() {
                    target = target.child(
                        div()
                            .flex_shrink(3.)
                            .min_w_0()
                            .truncate()
                            .child(display.host_prefix.clone()),
                    );
                }
                if !display.host_suffix.is_empty() {
                    target = target.child(div().flex_shrink_0().child(display.host_suffix.clone()));
                }
                if !display.path_prefix.is_empty() {
                    target = target.child(
                        div()
                            .flex_shrink_1()
                            .min_w_0()
                            .truncate()
                            .child(display.path_prefix.clone()),
                    );
                }
                if !display.path_tail.is_empty() {
                    target = target.child(div().flex_shrink_0().child(display.path_tail.clone()));
                }
                #[cfg(test)]
                let target = target.id(format!("row-target-{}", r.id)).test_support();
                row = row.child(target);
                let mut tail = h_flex()
                    .flex_shrink_0()
                    .max_w(unit(ROW_TAIL_MAX))
                    .items_center()
                    .gap_1();
                if fit.show_ssl {
                    let glyph = if r.inspection == Some(proxy::InspectionMode::HttpsMitm) {
                        Glyph::LockOpen
                    } else {
                        Glyph::Lock
                    };
                    tail = tail.child(icon(glyph).size_3().text_color(muted));
                }
                if fit.show_content
                    && let Some(glyph) = content_glyph
                {
                    tail = tail.child(
                        icon(glyph)
                            .size_3()
                            .text_color(ui::state_color(content.tone, cx)),
                    );
                }
                if fit.show_replay {
                    tail = tail.child(icon(Glyph::RotateCw).size_3().text_color(muted));
                }
                if fit.show_device {
                    tail = tail.child(icon(Glyph::Smartphone).size_3().text_color(muted));
                }
                if fit.show_allowlist {
                    tail = tail.child(self.row_allowlist_button(r, cx));
                }
                tail = tail.child(
                    div()
                        .id(format!("star-slot-{}", r.id))
                        .flex_shrink_0()
                        .when(!marked, |v| {
                            v.opacity(0.)
                                .group_hover("proxy-row", |v| v.opacity(1.))
                                .in_focus(|v| v.opacity(1.))
                        })
                        .child(
                            self.favorite_button(format!("star-{}", r.id), r.id.clone(), cx)
                                .xsmall()
                                .size_5(),
                        ),
                );
                #[cfg(test)]
                let tail = tail.id(format!("row-tail-{}", r.id)).test_support();
                row = row.child(tail);
                if let Some(text) = meta_text(duration.as_deref(), size.as_deref(), fit.meta) {
                    let meta_el = div()
                        .flex_shrink_0()
                        .text_size(unit(11.))
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_color(muted)
                        .truncate()
                        .child(text);
                    #[cfg(test)]
                    let meta_el = meta_el.id(format!("row-meta-{}", r.id)).test_support();
                    row = row.child(meta_el);
                }
            }
        }
        #[cfg(test)]
        let row = row.test_support();
        let label = if r.capture.is_some() {
            self.t("Copy destination", "复制目标")
        } else if r.is_group() {
            self.t("Copy host", "复制主机")
        } else {
            self.t("Copy URL", "复制 URL")
        };
        let value = if r.is_group() {
            r.host.clone().unwrap_or_default()
        } else {
            url.to_owned()
        };
        let owner = cx.weak_entity();
        let mark = (r.is_entity() && r.record_type == "Proxy").then(|| {
            let title = if self.ins.filters.favorites.contains(&r.id) {
                self.t("Unfavorite", "取消收藏")
            } else {
                self.t("Favorite", "收藏")
            };
            (r.id.clone(), title)
        });
        let host = r.host.clone().filter(|h| !h.is_empty());
        let ssl = host
            .as_deref()
            .filter(|_| r.protocol_label() == "HTTPS")
            .and_then(commands::ssl_proxying::normalize_host)
            .map(|host| {
                let enabled = self.settings.ssl_proxying_hosts.contains(&host);
                (host, enabled)
            });
        let locale = self.locale();
        let sending = self.ins.sending;
        row.context_menu(move |m, _, _| {
            let value = value.clone();
            let Some((key, title)) = mark.clone() else {
                return m.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(value.clone()))
                }));
            };
            let command = |label: &'static str, action: RowAction| {
                let owner = owner.clone();
                let key = key.clone();
                PopupMenuItem::new(label).on_click(move |_, w, cx| {
                    if let Some(owner) = owner.upgrade() {
                        owner.update(cx, |s, cx| s.open_row_action(&key, action, w, cx))
                    }
                })
            };
            let mut m = m
                .item(command(label, RowAction::CopyUrl))
                .item(command(
                    locale.text("Copy cURL…", "复制 cURL…"),
                    RowAction::Curl,
                ))
                .item(command(locale.text("Replay…", "重放…"), RowAction::Replay).disabled(sending))
                .separator()
                .item(command(
                    locale.text("Edit tags", "编辑标签"),
                    RowAction::Tags,
                ))
                .item(command(
                    locale.text("Edit notes", "编辑备注"),
                    RowAction::Notes,
                ));
            let mark_owner = owner.clone();
            let mark_key = key.clone();
            m = m.item(PopupMenuItem::new(title).on_click(move |_, w, cx| {
                if let Some(owner) = mark_owner.upgrade() {
                    owner.update(cx, |s, cx| s.toggle_favorite(&mark_key, w, cx))
                }
            }));
            if let Some(host) = host.clone() {
                let owner = owner.clone();
                m = m.item(
                    PopupMenuItem::new(locale.text("Filter by host", "按主机筛选")).on_click(
                        move |_, w, cx| {
                            if let Some(owner) = owner.upgrade() {
                                owner.update(cx, |s, cx| {
                                    s.reveal_search(cx);
                                    s.query.update(cx, |q, cx| q.set_value(host.clone(), w, cx));
                                    s.refresh(w, cx);
                                });
                            }
                        },
                    ),
                );
            }
            if let Some((host, enabled)) = ssl.clone() {
                let owner = owner.clone();
                let key = key.clone();
                let label = if enabled {
                    locale.text("Remove SSL host", "移除 SSL 主机")
                } else {
                    locale.text("Add SSL host", "添加 SSL 主机")
                };
                m = m.item(PopupMenuItem::new(label).on_click(move |_, w, cx| {
                    if let Some(owner) = owner.upgrade() {
                        owner.update(cx, |s, cx| {
                            if s.ins
                                .rows
                                .iter()
                                .any(|row| row.is_entity() && row.id == key)
                            {
                                s.select_detail(key.clone(), w, cx);
                                s.change_ssl_host(host.clone(), enabled, w, cx);
                            }
                        });
                    }
                }));
            }
            let owner = owner.clone();
            m.separator().item(
                PopupMenuItem::new(locale.text("Export HAR…", "导出 HAR…")).on_click(
                    move |_, w, cx| {
                        if let Some(owner) = owner.upgrade() {
                            owner.update(cx, |s, cx| {
                                s.har_selection(false, Some(vec![key.clone()]), w, cx)
                            })
                        }
                    },
                ),
            )
        })
    }

    fn list_keys(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Cx) {
        let rows = &self.ins.rows;
        if rows.is_empty() || event.keystroke.modifiers.modified() {
            return;
        }
        let pos = self.ins.selected_ix;
        let last = rows.len() - 1;
        let (start, back) = match event.keystroke.key.as_str() {
            "up" => (pos.map_or(last, |i| i.saturating_sub(1)), true),
            "down" => (pos.map_or(0, |i| (i + 1).min(last)), false),
            "home" => (0, false),
            "end" => (last, true),
            "left" | "right" if self.route == Route::Proxy && self.ins.tree => {
                let Some(row) = self.ins.selected_row.clone().or_else(|| {
                    self.ins
                        .record
                        .as_deref()
                        .and_then(|r| hot_summary(r, false))
                }) else {
                    return;
                };
                let parents = self.ins.groups.ancestors(&row, &self.ins.filters.favorites);
                if !parents
                    .iter()
                    .any(|key| rows.iter().any(|row| row.group_key() == Some(key)))
                {
                    return;
                }
                let key = if event.keystroke.key == "right" {
                    parents
                        .into_iter()
                        .find(|key| self.ins.groups.is_folded(key))
                } else {
                    parents
                        .into_iter()
                        .take_while(|key| !self.ins.groups.is_folded(key))
                        .last()
                };
                let Some(key) = key else {
                    return;
                };
                self.ins.groups.toggle(key);
                self.ins.reveal_selection = true;
                self.refresh(w, cx);
                cx.stop_propagation();
                return;
            }
            "enter" if pos.is_some() => {
                self.ins.show_details = true;
                cx.notify();
                return;
            }
            _ => return,
        };
        let Some(ix) = (0..rows.len())
            .map_while(|n| {
                if back {
                    start.checked_sub(n)
                } else {
                    Some(start + n)
                }
            })
            .find(|&i| rows.get(i).is_some_and(|row| row.is_entity()))
        else {
            return;
        };
        let id = rows[ix].id.clone();
        if self.route == Route::Capture {
            self.ins.scroll.scroll_to_item(ix, ScrollStrategy::Nearest);
        }
        self.select(&id, w, cx);
        cx.stop_propagation();
    }

    fn sessions(&self, narrow: bool, cx: &mut Cx) -> AnyElement {
        if self.ins.rows.is_empty() {
            return Empty::new()
                .min_h_0()
                .p_3()
                .gap_2()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .when(self.route == Route::Capture || !narrow, |d| {
                    d.child(icon(Glyph::Inbox).size_5())
                })
                .child(
                    if self.query.read(cx).value().is_empty()
                        && (self.route == Route::Capture
                            || (!self.ins.filters.active() && !self.ins.filters.favorites_only))
                    {
                        if self.route == Route::Capture {
                            self.pages.capture.empty_hint(self, cx)
                        } else if self.transitioning() {
                            self.t("No sessions yet", "暂无会话")
                        } else if self.running.is_some() || self.status == "Running" {
                            self.t("Waiting for requests", "正在等待请求")
                        } else {
                            self.t(
                                "Start the proxy or import a HAR file",
                                "启动代理或导入 HAR 文件",
                            )
                        }
                    } else if self.route == Route::Proxy {
                        self.t("No matches · Adjust filters", "无匹配请求，请调整筛选条件")
                    } else {
                        self.t(
                            "No results · Adjust filters",
                            "暂无匹配流量，请调整筛选条件",
                        )
                    },
                )
                .into_any_element();
        }
        let list = div().id("traffic-list");
        #[cfg(test)]
        let list = list.test_support();
        let list = list
            .bg(cx.theme().colors.list)
            .flex_1()
            .min_h_0()
            .min_w_0()
            .track_focus(&self.list_focus)
            .focus_visible(|d| d.border_2().border_color(cx.theme().ring))
            .on_key_down(cx.listener(Self::list_keys))
            .child(
                uniform_list(
                    "sessions",
                    self.ins.rows.len(),
                    cx.processor(move |s, range: std::ops::Range<usize>, w, cx| {
                        let mut first = range.start;
                        if s.route == Route::Proxy && s.ins.tree {
                            let height = w.rem_size() * (session_height(w) / 16.);
                            let mut top = -s.ins.scroll.0.borrow().base_handle.offset().y;
                            if s.ins
                                .selected_ix
                                .is_some_and(|ix| height * (ix as f32) < top)
                            {
                                top += height;
                            }
                            first = ((top / height).floor() as isize).max(0) as usize;
                        }
                        range
                            .map(|ix| {
                                let grouped = s.route == Route::Proxy
                                    && s.ins.tree
                                    && ancestors_visible(&s.ins.rows, first, ix);
                                s.row(ix, narrow, grouped, w, cx)
                            })
                            .collect()
                    }),
                )
                .when_some(
                    self.ins.selected_ix.filter(|_| self.route == Route::Proxy),
                    |list, ix| {
                        list.with_decoration(PinnedSelection {
                            owner: cx.weak_entity(),
                            ix,
                        })
                    },
                )
                .track_scroll(&self.ins.scroll)
                .size_full(),
            );
        list.into_any_element()
    }

    fn search(&self, cx: &App) -> Input {
        crate::ui::field(&self.query, 31., cx)
            .id("traffic-query")
            .small()
            .h_8()
            .prefix(icon(Glyph::Search))
            .aria_label(self.t("Filter traffic", "筛选流量"))
            .cleanable(true)
            .bg(cx.theme().sidebar)
    }

    fn clear_button(&self, cx: &Cx) -> Button {
        icon_button(
            "clear",
            Glyph::Trash,
            self.t("Clear sessions and packets…", "清空会话与数据包…"),
        )
        .when(self.route == Route::Proxy, |b| {
            b.custom(
                ButtonCustomVariant::new(cx)
                    .foreground(cx.theme().muted_foreground)
                    .hover_foreground(cx.theme().danger)
                    .hover(cx.theme().muted)
                    .active(ui::palette(cx).danger_surface),
            )
        })
        .track_focus(&self.menu_focus.clear)
        .disabled(self.clear_unavailable())
        .on_click(cx.listener(|s, _, w, cx| {
            w.focus(&s.menu_focus.clear, cx);
            s.clear_sessions(w, cx)
        }))
    }

    fn toggle_details(&self, details: bool, cx: &Cx) -> Button {
        icon_button(
            "toggle-details",
            if details {
                Glyph::ArrowLeft
            } else {
                Glyph::ArrowRight
            },
            if details {
                self.t("Back to sessions", "返回会话")
            } else {
                self.t("View details", "查看详情")
            },
        )
        .disabled(self.ins.selected.is_empty())
        .on_click(cx.listener(move |s, _, w, cx| {
            if s.route == Route::Proxy && w.viewport_size().width > w.rem_size() * 45. {
                // Both panes are visible. Move keyboard access to the current
                // request without selecting it again or resetting its draft.
                w.focus(&s.menu_focus.request, cx);
                return;
            }
            s.ins.show_details = !details;
            cx.notify()
        }))
    }

    pub(crate) fn single_packet_pane(w: &Window) -> bool {
        let rem = w.rem_size();
        w.viewport_size().width < rem * 52. || w.viewport_size().height < rem * 26.
    }
    pub(crate) fn packet_detail_only(&self, w: &Window) -> bool {
        Self::single_packet_pane(w)
            && self.ins.show_details
            && !self.ins.selected.is_empty()
            && self
                .ins
                .record
                .as_ref()
                .is_some_and(|r| matches!(r.as_ref(), TrafficRecord::Capture(_)))
    }

    fn packets(&self, w: &Window, cx: &mut Cx) -> AnyElement {
        let rem = w.rem_size();
        let compact = Self::single_packet_pane(w);
        let narrow = w.viewport_size().width < rem * 46.;
        let details = self.packet_detail_only(w);
        let expanded = !compact && self.ins.packet_expanded;
        let headings = packet_grid(
            [
                self.t("No.", "序号"),
                self.t("Time (UTC)", "时间 UTC"),
                self.t("Source", "源"),
                self.t("Destination", "目标"),
                self.t("Protocol", "协议"),
                self.t("Bytes", "长度"),
                self.t("Captured", "已捕获"),
            ]
            .map(str::to_owned),
            narrow,
            true,
            cx,
        );
        let search = |cx: &Cx| {
            h_flex()
                .gap_1()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(self.search(cx).when(compact, |input| input.h_6())),
                )
                .child(self.clear_button(cx))
        };
        let top = v_flex()
            .size_full()
            .bg(cx.theme().background)
            .when(compact, |d| {
                d.child(
                    h_flex()
                        .h_8()
                        .px_2()
                        .flex_shrink_0()
                        .when(!details, |v| v.child(search(cx).flex_1()))
                        .child(self.toggle_details(details, cx)),
                )
            })
            .when(!details, |d| {
                d.child(
                    h_flex()
                        .h_7()
                        .flex_shrink_0()
                        .px_3()
                        .bg(cx.theme().sidebar)
                        .border_b_1()
                        .border_color(cx.theme().border)
                        .child(headings),
                )
                .child(self.sessions(narrow, cx))
            });
        if details {
            return self.details(w, cx, None);
        }
        let metrics = routes::capture::metrics(self, compact, cx);
        if compact {
            return v_flex()
                .size_full()
                .child(metrics)
                .child(top.flex_1().min_h_0())
                .into_any_element();
        }
        v_flex()
            .size_full()
            .child(
                h_flex()
                    .flex_shrink_0()
                    .pr_3()
                    .gap_2()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(metrics)
                    .child(search(cx).w(rems(17.))),
            )
            .child(
                div().flex_1().min_h_0().child(
                    gpui_kit::component::v_resizable("capture-workbench")
                        .child(
                            resizable_panel()
                                .visible(!expanded)
                                .size((w.viewport_size().height - rem * 9.5) * 0.58)
                                .size_range(rem * 6.0..Pixels::MAX)
                                .child(top),
                        )
                        .child(
                            resizable_panel()
                                .size_range(rem * 7.0..Pixels::MAX)
                                .child(self.details(w, cx, None)),
                        ),
                ),
            )
            .into_any_element()
    }

    pub(super) fn session_max_width(w: &Window) -> Pixels {
        let rem = w.rem_size();
        (w.viewport_size().width - rem * (3.375 + 22.)).max(rem * 19.)
    }

    pub(super) fn session_width(w: &Window) -> Pixels {
        let rem = w.rem_size();
        ((w.viewport_size().width - rem * 3.375) * 0.305)
            .round()
            .clamp(rem * (313. / 16.), rem * 24.5)
    }

    pub(super) fn session_preference(&self, w: &Window) -> Pixels {
        self.ins
            .sidebar_width
            .unwrap_or_else(|| Self::session_width(w))
            .clamp(w.rem_size() * 19., Self::session_max_width(w))
    }

    fn layout_switch(&self, w: &mut Window, cx: &mut Cx) -> Div {
        let mut tip = None;
        let group = h_flex()
            .id("session-layout")
            .bg(cx.theme().muted)
            .rounded(unit(7.))
            .p_0p5()
            .flex_shrink_0()
            .children(
                [
                    (
                        false,
                        "session-list",
                        Glyph::List,
                        self.t("List view", "列表视图"),
                    ),
                    (
                        true,
                        "session-tree",
                        Glyph::ListTree,
                        self.t("Tree view", "树状视图"),
                    ),
                ]
                .map(|(tree, id, glyph, label)| {
                    let selected = self.ins.tree == tree;
                    let focus = w
                        .use_keyed_state(id, cx, |_, cx| cx.focus_handle().tab_stop(true))
                        .read(cx)
                        .clone();
                    let help = format!("{label}  ⌘T");
                    if focus.is_focused(w) && w.last_input_was_keyboard() {
                        tip = Some(
                            gpui_kit::component::tooltip::Tooltip::new(help.clone()).build(w, cx),
                        );
                    }
                    Button::new(id)
                        .ghost()
                        .track_focus(&focus)
                        .toggled(selected)
                        .child(icon(glyph).size_4())
                        .h_7()
                        .w_8()
                        .p_0()
                        .rounded(cx.theme().radius)
                        .accessibility_label(label)
                        .tooltip(help)
                        .tooltip_show_delay(Duration::from_millis(420))
                        .selected(selected)
                        .when(selected, |b| {
                            b.bg(cx.theme().background)
                                .text_color(cx.theme().foreground)
                                .shadow_sm()
                        })
                        .on_click(cx.listener(move |s, _, w, cx| {
                            if tree != s.ins.tree {
                                s.dispatch(DesktopCommand::ToggleTree, w, cx);
                            }
                        }))
                }),
            );
        div()
            .relative()
            .flex_shrink_0()
            .child(group)
            .when_some(tip, |row, tip| {
                row.child(deferred(div().absolute().left_0().top_6().child(tip)))
            })
    }

    pub(crate) fn workbench(&self, w: &mut Window, cx: &mut Cx) -> AnyElement {
        self.workbench_with_details_focus(w, cx, None)
    }

    pub(crate) fn workbench_with_details_focus(
        &self,
        w: &mut Window,
        cx: &mut Cx,
        details_focus: Option<&FocusHandle>,
    ) -> AnyElement {
        if self.route == Route::Capture {
            return self.packets(w, cx);
        }
        if let Some(panel) = self.network_panel(w, cx) {
            return panel;
        }
        let rem = w.rem_size();
        let compact = w.viewport_size().width <= rem * 45.;
        let details = compact && self.ins.show_details && !self.ins.selected.is_empty();
        let short = w.viewport_size().height < rem * 26.;
        let (_, download, tunnel) = self.proxy_totals();
        let totals = format!(
            "{} · ↓ {download} B",
            if tunnel {
                self.t("Includes tunnel traffic", "含设备隧道")
            } else {
                self.t("Local proxy", "本机代理")
            }
        );
        let matched = self.ins.matched;
        let total = self.ins.total;
        let filtered = self.ins.filters.active()
            || self.ins.filters.favorites_only
            || !self.query.read(cx).value().is_empty();
        let label = self.t("Sessions", "会话");
        let chinese = self.chinese;
        let totals = if matched > DISPLAY_LIMIT {
            format!(
                "{} {matched} / {total} · {} {DISPLAY_LIMIT} · {totals}",
                self.t("Matched", "匹配"),
                self.t("Shown", "显示")
            )
        } else if filtered {
            format!("{matched}/{total} · {totals}")
        } else {
            format!("{matched} · {totals}")
        };
        let count = h_flex()
            .id("record-count")
            .role(Role::Status)
            .aria_label(totals.clone())
            .min_w_0()
            .gap_1p5()
            .tooltip(move |w, cx| {
                gpui_kit::component::tooltip::Tooltip::new(totals.clone()).build(w, cx)
            });
        #[cfg(test)]
        let count = count.test_support();
        let locale = self.locale();
        let tree = self.ins.tree;
        let paths = self.ins.groups.paths;
        let oldest = self.ins.filters.oldest_first;

        let owner = cx.weak_entity();

        let more = icon_button(
            "sessions-more",
            Glyph::Ellipsis,
            self.t("Session actions", "会话操作"),
        );
        let more = ui::dropdown(more, &self.menu_focus.sessions, move |menu, _, _| {
            let command = |label: &'static str, action: DesktopCommand| {
                let owner = owner.clone();
                PopupMenuItem::new(label).on_click(move |_, w, cx| {
                    if let Some(owner) = owner.upgrade() {
                        owner.update(cx, |s, cx| {
                            if s.route == Route::Proxy {
                                s.dispatch(action, w, cx)
                            }
                        });
                    }
                })
            };
            menu.item(
                command(
                    locale.text("Group by host", "按主机分组"),
                    DesktopCommand::ToggleTree,
                )
                .checked(tree),
            )
            .item(
                PopupMenuItem::new(locale.text("Group by path", "按路径分层"))
                    .checked(paths && tree)
                    .on_click({
                        let owner = owner.clone();
                        move |_, w, cx| {
                            if let Some(owner) = owner.upgrade() {
                                owner.update(cx, |s, cx| {
                                    if s.route != Route::Proxy {
                                        return;
                                    }
                                    s.ins.groups.paths = !(tree && paths);
                                    s.ins.tree = true;
                                    s.reveal_after_switch();
                                    s.refresh(w, cx);
                                    cx.notify();
                                });
                            }
                        }
                    }),
            )
            .item(
                PopupMenuItem::new(locale.text("Oldest first", "最早优先"))
                    .checked(oldest)
                    .on_click({
                        let owner = owner.clone();
                        move |_, w, cx| {
                            if let Some(owner) = owner.upgrade() {
                                owner.update(cx, |s, cx| {
                                    if s.route != Route::Proxy {
                                        return;
                                    }
                                    s.ins.filters.oldest_first = !oldest;
                                    s.ins.reveal_selection = true;
                                    s.refresh(w, cx);
                                    cx.notify();
                                });
                            }
                        }
                    }),
            )
            .separator()
            .item(command(
                locale.text("Import HAR…", "导入 HAR…"),
                DesktopCommand::ImportHar,
            ))
            .item(command(
                locale.text("Export HAR…", "导出 HAR…"),
                DesktopCommand::ExportHar,
            ))
        });
        let switch = self.layout_switch(w, cx);
        let query = self.query_picker(w, cx);
        let summary = self.filter_summary(cx);
        let sessions = self.sessions(short, cx);
        let actions = h_flex()
            .flex_shrink_0()
            .child(self.toggle_details(details, cx))
            .child(self.device_picker(cx))
            .child(
                icon_button(
                    "favorites-only",
                    Glyph::Star,
                    self.t("Show only starred sessions", "仅显示已收藏会话"),
                )
                .toggled(self.ins.filters.favorites_only)
                .when(self.ins.filters.favorites_only, |b| {
                    b.text_color(cx.theme().warning)
                        .bg(ui::palette(cx).warning_surface)
                })
                .on_click(cx.listener(|s, _, w, cx| {
                    s.ins.filters.favorites_only = !s.ins.filters.favorites_only;
                    s.ins.reconcile_favorite =
                        s.ins.filters.favorites_only && s.ins.selected.is_empty();
                    s.ins.scroll.scroll_to_item(0, ScrollStrategy::Top);
                    s.refresh(w, cx);
                    cx.notify();
                })),
            )
            .child(div().w_px().h_4().mx_1().bg(cx.theme().border))
            .child(self.clear_button(cx))
            .child(more);
        // Measure the actual panel each layout pass. The resize callback is
        // only delivered on release, and the window also includes the inspector.
        let left = container_query(move |size, _, cx| {
            let wide = size.width >= px(640.);
            let tight = size.width < rem * 26.;
            let digits = if filtered {
                format!("{matched} / {total}")
            } else {
                matched.to_string()
            };
            // Leave the input edge fixed as counts change. At the minimum
            // pane width a long ratio uses two baselines within the same row.
            let stacked = filtered
                && ((size.width < rem * 22. && digits.len() > 6)
                    || (digits.len() > 9 && (wide || size.width < rem * 28.)));
            let show_label = size.width >= rem * 26.
                || (size.width >= rem * 22. && (chinese || digits.len() <= 5));
            let count = count
                .when(wide, |v| v.w(unit(132.)).flex_shrink_0())
                .when(!wide, |v| v.flex_1())
                .when(show_label, |v| {
                    v.child(
                        div()
                            .flex_shrink_0()
                            .text_size(unit(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(cx.theme().foreground)
                            .child(label),
                    )
                })
                .child(
                    div()
                        .min_w_0()
                        .font_family(cx.theme().mono_font_family.clone())
                        .text_xs()
                        .line_height(unit(15.))
                        .when(!stacked, |d| d.truncate())
                        .child(if stacked {
                            format!("{matched} /\n{total}")
                        } else {
                            digits
                        }),
                );
            let first = h_flex()
                .gap(if tight { unit(4.) } else { unit(10.) })
                .child(switch)
                .child(count);
            let actions = actions.when(!tight, |v| v.gap_0p5());
            let controls = v_flex()
                .gap_2()
                .flex_shrink_0()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .px(if tight { unit(6.) } else { unit(12.) })
                .py(if short { unit(6.) } else { unit(8.) })
                .border_b_1()
                .border_color(cx.theme().border);
            let controls = if wide {
                controls.child(first.child(query.flex_1().min_w_0()).child(actions))
            } else {
                controls.child(first.child(actions)).child(query.w_full())
            };
            v_flex()
                .size_full()
                .bg(cx.theme().colors.list)
                .child(
                    controls
                        .children(summary)
                        .on_prepaint(Self::protect_toolbar),
                )
                .child(sessions)
        });
        if compact {
            if details {
                self.details(w, cx, details_focus)
            } else {
                left.into_any_element()
            }
        } else {
            let detail = self.details(w, cx, details_focus);
            // A Kit fixed panel remembers its first measurement. Reapply the
            // preferred width when the window or rem changes, but keep a drag
            // preference even if a smaller viewport temporarily clamps it.
            let preferred = self.session_preference(w);
            let split = w.use_keyed_state("session-split", cx, |_, _| {
                gpui_kit::component::ResizableState::default()
            });
            let last = w.use_keyed_state("session-preference", cx, |_, _| preferred);
            if *last.read(cx) != preferred && !split.read(cx).is_resizing() {
                split.update(cx, |state, _| state.clear());
                last.update(cx, |value, _| *value = preferred);
            }
            h_resizable("workbench")
                .with_state(&split)
                .on_resize(cx.listener(
                    |s, state: &Entity<gpui_kit::component::ResizableState>, _, cx| {
                        s.ins.sidebar_width = state.read(cx).sizes().first().copied();
                        cx.notify();
                    },
                ))
                .child(
                    resizable_panel()
                        .size(preferred)
                        .fixed()
                        // Re-clamp a fixed split after zoom or window resize. Leave
                        // room for both the navigation rail and the detail minimum.
                        .size_range(rem * 19.0..Self::session_max_width(w))
                        .child(left),
                )
                .child(
                    resizable_panel()
                        .size_range(rem * 22.0..Pixels::MAX)
                        .child(detail),
                )
                .into_any_element()
        }
    }
}

#[cfg(test)]
mod authority_tests {
    use super::authority_parts;
    #[test]
    fn middle_elision_retains_target_suffix_and_port() {
        for host in [
            "localhost:8080",
            "localhost:9080",
            "[::1]:8443",
            "北京.example.test:443",
            "a",
            "long-server.eu.example.test",
        ] {
            let (p, s) = authority_parts(host);
            assert_eq!(format!("{p}{s}"), host);
            if let Some((_, port)) = host.rsplit_once(':') {
                assert!(s.ends_with(port));
            }
        }
    }
}

#[cfg(test)]
mod layout_tests {
    use super::{
        HostTitleCandidates, MetaFit, Row, RowFlags, ancestors_visible, assign_target_context,
        group_a11y, group_display_title, group_status_code, meta_parts, meta_text, row_fit,
        row_meta, split_path_tail, target_display, tunnel_failure_label,
    };
    use crate::Locale;
    use crate::inspector::tree::{GroupKey, TunnelBucketInfo, TunnelKey, TunnelSource};
    use qianlier::model::status::{
        ConnectionStage, StatusClass, StatusEvidence, StatusKind, StatusTone, classify_status,
    };

    fn proxy_row(id: &str, method: &str, url: &str, host: &str, path: &str) -> Row {
        Row {
            id: id.into(),
            record_type: "Proxy".into(),
            method: Some(method.into()),
            url: Some(url.into()),
            host: Some(host.into()),
            path: Some(path.into()),
            title: host.into(),
            protocol: "HTTPS".into(),
            ..Default::default()
        }
    }

    fn group_row(id: &str, host: &str, depth: usize) -> Row {
        Row {
            id: format!("group-{id}"),
            record_type: "Group".into(),
            title: id.into(),
            host: Some(host.into()),
            depth,
            count: 1,
            ..Default::default()
        }
    }

    #[test]
    fn host_title_shortening_keeps_the_canonical_accessible_name() {
        let host = "shared-very-long-prefix-alpha.example.test";
        let row = Row {
            id: format!("group-{host}"),
            record_type: "Group".into(),
            group: Some(GroupKey::Host(host.into())),
            title: host.into(),
            display_title: Some(HostTitleCandidates {
                literal: vec![host.into(), "…alpha.example.test".into()],
            }),
            host: Some(host.into()),
            depth: 0,
            count: 2,
            ..Default::default()
        };

        assert_eq!(group_display_title(&row, false), host);
        assert!(group_a11y(&row, Locale::En, false).contains(host));
        assert!(group_a11y(&row, Locale::ZhCn, false).contains(host));
    }

    #[test]
    fn target_shortening_keeps_domain_tail_port_and_path_tail() {
        let mut row = proxy_row(
            "r",
            "GET",
            "https://api.example.test:8443/a/b/users",
            "api.example.test",
            "/a/b/users",
        );
        row.depth = 3;
        let shortened = target_display(&row, true);
        assert_eq!(
            format!("{}{}", shortened.host_prefix, shortened.host_suffix),
            "api.example.test:8443"
        );
        assert!(shortened.host_suffix.ends_with("test:8443"));
        assert!(shortened.host_suffix.chars().count() <= 9);
        assert_eq!(shortened.path_prefix, "");
        assert_eq!(shortened.path_tail, "/users");
        assert_eq!(shortened.scheme, None);

        let mut bare = proxy_row(
            "bare",
            "GET",
            "https://api.example.test/users",
            "api.example.test",
            "/users",
        );
        bare.depth = 3;
        let bare = target_display(&bare, true);
        assert_eq!(bare.host_prefix, "api.");
        assert_eq!(bare.host_suffix, "example.test");
        assert_eq!(bare.path_tail, "/users");

        let full = target_display(&row, false);
        assert_eq!(full.path_prefix, "/a/b");
        assert_eq!(full.path_tail, "/users");

        let long = proxy_row(
            "long",
            "GET",
            "https://verylonglabel.verylonglabel.verylonglabel.test:8443/x",
            "verylonglabel.verylonglabel.verylonglabel.test",
            "/x",
        );
        let display = target_display(&long, false);
        let authority = format!("{}{}", display.host_prefix, display.host_suffix);
        assert_eq!(
            authority,
            "verylonglabel.verylonglabel.verylonglabel.test:8443"
        );
        assert!(display.host_suffix.ends_with(":8443"));
        assert!(display.host_suffix.chars().count() <= 9);
    }

    #[test]
    fn connect_rows_use_host_port_and_no_path_suffix() {
        let mut row = proxy_row(
            "connect",
            "CONNECT",
            "https://api.example.test:8443",
            "api.example.test",
            "",
        );
        row.depth = 3;
        row.target_context.mixed_scheme = false;
        let display = target_display(&row, true);
        assert_eq!(
            format!("{}{}", display.host_prefix, display.host_suffix),
            "api.example.test:8443"
        );
        assert!(display.path_prefix.is_empty() && display.path_tail.is_empty());
    }

    #[test]
    fn mixed_port_scheme_and_same_name_leaf_restore_context() {
        let mut rows = vec![
            proxy_row(
                "a",
                "GET",
                "https://api.test/a/users",
                "api.test",
                "/a/users",
            ),
            proxy_row(
                "b",
                "GET",
                "https://api.test:8443/b/users",
                "api.test",
                "/b/users",
            ),
        ];
        assign_target_context(&mut rows);
        assert!(rows.iter().all(|row| row.target_context.mixed_port));
        assert!(rows.iter().all(|row| row.target_context.ambiguous_leaf));
        assert!(!rows.iter().any(|row| row.target_context.mixed_scheme));
        let first = target_display(&rows[0], true);
        assert_eq!(
            format!("{}{}", first.host_prefix, first.host_suffix),
            "api.test:443"
        );
        assert_eq!(first.path_prefix, "/a");
        assert_eq!(first.path_tail, "/users");
        let second = target_display(&rows[1], true);
        assert_eq!(
            format!("{}{}", second.host_prefix, second.host_suffix),
            "api.test:8443"
        );
        assert_eq!(second.path_prefix, "/b");

        let mut mixed_scheme = vec![
            proxy_row("http", "GET", "http://same.test/a/x", "same.test", "/a/x"),
            proxy_row("https", "GET", "https://same.test/a/x", "same.test", "/a/x"),
        ];
        assign_target_context(&mut mixed_scheme);
        assert!(
            mixed_scheme
                .iter()
                .all(|row| row.target_context.mixed_scheme)
        );
        for row in &mut mixed_scheme {
            row.depth = 3;
        }
        let http = target_display(&mixed_scheme[0], true);
        assert_eq!(http.scheme.as_deref(), Some("http"));
        assert_eq!(http.path_prefix, "/a");
        let https = target_display(&mixed_scheme[1], true);
        assert_eq!(https.scheme.as_deref(), Some("https"));
    }

    #[test]
    fn unique_leaf_shortens_only_when_ancestors_are_visible() {
        let mut rows = vec![
            proxy_row(
                "leaf",
                "GET",
                "https://one.test/a/b/users",
                "one.test",
                "/a/b/users",
            ),
            proxy_row(
                "sibling",
                "GET",
                "https://one.test/a/b/orders",
                "one.test",
                "/a/b/orders",
            ),
        ];
        assign_target_context(&mut rows);
        assert!(!rows[0].target_context.mixed_port);
        assert!(!rows[0].target_context.mixed_scheme);
        assert!(!rows[0].target_context.ambiguous_leaf);
        rows[0].depth = 3;
        let shortened = target_display(&rows[0], true);
        assert_eq!(shortened.path_prefix, "");
        assert_eq!(shortened.path_tail, "/users");
        let restored = target_display(&rows[0], false);
        assert_eq!(restored.path_prefix, "/a/b");
        assert_eq!(restored.path_tail, "/users");
    }

    #[test]
    fn ancestors_visible_requires_every_group_row_on_screen() {
        let rows = vec![
            group_row("one.test", "one.test", 0),
            group_row("one.test/a", "one.test", 1),
            proxy_row(
                "leaf",
                "GET",
                "https://one.test/a/b/users",
                "one.test",
                "/a/b/users",
            ),
        ];
        assert!(ancestors_visible(&rows, 0, 2));
        assert!(!ancestors_visible(&rows, 1, 2));
        assert!(!ancestors_visible(&rows, 2, 2));
        let mut rows = rows;
        rows[2].depth = 2;
        assert!(ancestors_visible(&rows, 0, 2));
        assert!(!ancestors_visible(&rows, 1, 2));
        assert!(!ancestors_visible(&rows, 2, 2));
    }

    #[test]
    fn path_tail_split_and_metadata_formatting() {
        assert_eq!(split_path_tail("/a/b/c", 16), ("/a/b", "/c"));
        assert_eq!(split_path_tail("/users", 16), ("", "/users"));
        assert_eq!(split_path_tail("/", 16), ("", "/"));
        assert_eq!(split_path_tail("/a/", 16), ("/a", "/"));
        let (prefix, tail) = split_path_tail("/a/0123456789abcdefghij", 16);
        assert_eq!(format!("{prefix}{tail}"), "/a/0123456789abcdefghij");
        assert_eq!(tail.chars().count(), 16);
        assert!(tail.ends_with("cdefghij"));

        let mut row = proxy_row("m", "GET", "https://a.test/", "a.test", "/");
        row.duration_ms = Some(12);
        row.response_size = Some(2048);
        assert_eq!(row_meta(&row).as_deref(), Some("12 ms · 2.0 KB"));
        row.response_size = Some(42);
        assert_eq!(row_meta(&row).as_deref(), Some("12 ms · 42 B"));
        let (duration, size) = meta_parts(&row);
        assert_eq!(
            meta_text(duration.as_deref(), size.as_deref(), MetaFit::Full).as_deref(),
            Some("12 ms · 42 B")
        );
        assert_eq!(
            meta_text(duration.as_deref(), size.as_deref(), MetaFit::Compact).as_deref(),
            Some("12 ms")
        );
        assert_eq!(meta_text(None, None, MetaFit::Full), None);
    }

    #[test]
    fn narrow_rows_drop_metadata_then_secondary_icons_before_primary() {
        let status = classify_status(StatusEvidence {
            status_code: Some(200),
            ..Default::default()
        });
        let flags = RowFlags {
            ssl: true,
            content: true,
            replay: true,
            device: true,
            allowlist: false,
            meta: true,
            both_meta: true,
        };
        let full = row_fit(290., "GET", &status, flags);
        assert!(full.show_method);
        assert_eq!(
            full.meta,
            MetaFit::None,
            "duration/size drops first at 19rem"
        );
        assert!(full.show_ssl && full.show_content && full.show_replay && full.show_device);

        let compact_meta = row_fit(
            299.,
            "GET",
            &status,
            RowFlags {
                ssl: true,
                meta: true,
                both_meta: true,
                ..Default::default()
            },
        );
        assert_eq!(compact_meta.meta, MetaFit::Compact);
        let wide = row_fit(
            342.,
            "GET",
            &status,
            RowFlags {
                ssl: true,
                meta: true,
                both_meta: true,
                ..Default::default()
            },
        );
        assert_eq!(wide.meta, MetaFit::Full);

        let deep = row_fit(218., "GET", &status, flags);
        assert!(deep.show_ssl);
        assert!(!deep.show_device);
        assert_eq!(deep.meta, MetaFit::None);

        let ssl_only = RowFlags {
            ssl: true,
            ..Default::default()
        };
        let ordinary = row_fit(180., "OPTIONS", &status, ssl_only);
        assert!(
            !ordinary.show_method,
            "ordinary 2xx may use compact cluster"
        );

        let abnormal = classify_status(StatusEvidence {
            status_code: Some(404),
            ..Default::default()
        });
        let kept = row_fit(180., "OPTIONS", &abnormal, ssl_only);
        assert!(kept.show_method, "abnormal rows keep the method");
    }

    #[test]
    fn group_accessible_name_reads_level_count_expanded_and_added() {
        let mut row = group_row("one.test/a", "one.test", 2);
        row.count = 3;
        row.added = 2;
        let zh = group_a11y(&row, Locale::ZhCn, false);
        assert_eq!(
            zh,
            "路径组第 2 层 · one.test/a · 3 条会话 · 已展开 · 新增 2"
        );
        let en = group_a11y(&row, Locale::En, true);
        assert_eq!(
            en,
            "Path group level 2 · one.test/a · 3 sessions · collapsed · 2 new"
        );
        let host = group_row("one.test", "one.test", 0);
        assert!(
            group_a11y(&host, Locale::ZhCn, true)
                .starts_with("主机组 · one.test · 1 条会话 · 已折叠")
        );
    }

    #[test]
    fn tunnel_group_keeps_parent_context_and_only_exposes_a_common_code() {
        let status = classify_status(StatusEvidence {
            stage: ConnectionStage::ConnectClientTlsFailed,
            status_code: Some(525),
            ..Default::default()
        });
        let mut row = Row {
            id: "group-tunnel".into(),
            record_type: "Group".into(),
            group: Some(GroupKey::Tunnel(TunnelKey {
                host: "shared-error.test".into(),
                port: 443,
                state: StatusKind::ConnectClientTlsFailed,
                source: TunnelSource::Local,
                device: None,
                app: None,
                favorite: false,
            })),
            title: "shared-error.test:443".into(),
            host: Some("shared-error.test".into()),
            depth: 1,
            count: 41,
            added: 2,
            bucket: Some(TunnelBucketInfo {
                state: StatusKind::ConnectClientTlsFailed,
                status: Some(status),
                response_code: Some(525),
                earliest_start: 1,
                latest_start: 41,
                unknown_source: true,
            }),
            ..Default::default()
        };

        assert_eq!(group_display_title(&row, true), ":443");
        assert_eq!(
            group_display_title(&row, false),
            "shared-error.test:443",
            "the full host returns when its parent has scrolled away"
        );
        row.title = "very.long.service-region.example.test:9443".into();
        assert_eq!(
            group_display_title(&row, false),
            "very.long.service-region.example.test:9443",
            "a long host and non-default port return when the parent has scrolled away"
        );
        row.title = "shared-error.test:443".into();
        assert_eq!(group_status_code(&row), Some(525));
        let label = group_a11y(&row, Locale::En, true);
        assert!(label.starts_with("CONNECT tunnel group"));
        assert!(label.contains("shared-error.test:443"));
        assert!(label.contains("525"));
        assert!(label.contains("2 new"));
        assert!(!label.contains("client-tls"));
        assert_eq!(
            tunnel_failure_label(&row, Locale::En),
            Some("Local TLS failed")
        );
        assert_eq!(
            tunnel_failure_label(&row, Locale::ZhCn),
            Some("本地 TLS 失败")
        );

        let bucket = row.bucket.as_mut().expect("test bucket");
        bucket.status = Some(StatusClass {
            code: None,
            ..status
        });
        bucket.response_code = None;
        assert_eq!(group_status_code(&row), None);
        assert!(!group_a11y(&row, Locale::En, true).contains("525"));
    }

    #[test]
    fn dial_failure_label_is_localized_and_confined_to_dial_buckets() {
        let mut row = group_row("dial.test:443", "dial.test", 1);
        row.bucket = Some(TunnelBucketInfo {
            state: StatusKind::ConnectDialFailed,
            status: None,
            response_code: None,
            earliest_start: 1,
            latest_start: 2,
            unknown_source: true,
        });
        assert_eq!(tunnel_failure_label(&row, Locale::En), Some("Dial failed"));
        assert_eq!(
            tunnel_failure_label(&row, Locale::ZhCn),
            Some("上游拨号失败")
        );

        row.bucket.as_mut().expect("dial bucket").state = StatusKind::ConnectClientTlsFailed;
        assert_eq!(
            tunnel_failure_label(&row, Locale::En),
            Some("Local TLS failed")
        );
        row.bucket.as_mut().expect("dial bucket").state = StatusKind::ConnectFailed;
        assert_eq!(tunnel_failure_label(&row, Locale::ZhCn), None);
        row.bucket.as_mut().expect("dial bucket").state = StatusKind::ConnectAccepted;
        assert_eq!(tunnel_failure_label(&row, Locale::En), None);
        row.bucket = None;
        assert_eq!(tunnel_failure_label(&row, Locale::ZhCn), None);
    }

    #[test]
    fn native_connect_states_use_distinct_shapes_without_color() {
        let tls = classify_status(StatusEvidence {
            stage: ConnectionStage::ConnectClientTlsFailed,
            status_code: Some(525),
            ..Default::default()
        });
        let dial = classify_status(StatusEvidence {
            stage: ConnectionStage::ConnectDialFailed,
            status_code: Some(200),
            ..Default::default()
        });
        let accepted = classify_status(StatusEvidence {
            stage: ConnectionStage::ConnectAccepted,
            status_code: Some(200),
            ..Default::default()
        });
        let decrypted = classify_status(StatusEvidence {
            stage: ConnectionStage::ConnectDecrypted,
            status_code: Some(200),
            ..Default::default()
        });
        let passthrough = classify_status(StatusEvidence {
            stage: ConnectionStage::ConnectPassthrough,
            status_code: Some(200),
            ..Default::default()
        });
        let glyphs = [tls, dial, accepted, decrypted, passthrough].map(|status| status.glyph);
        for (index, glyph) in glyphs.iter().enumerate() {
            assert!(
                glyphs[index + 1..].iter().all(|other| other != glyph),
                "{glyphs:?}"
            );
        }
        assert_eq!(tls.code, Some(525));
        assert_eq!(dial.code, Some(200));
        assert_eq!(tls.tone, StatusTone::Danger);
        assert_eq!(dial.tone, StatusTone::Danger);
    }
}
