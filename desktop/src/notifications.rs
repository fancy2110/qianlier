//! Session-only notification history. Kit Root owns presentation and dismissal.
//! Only fixed copy, listener diagnostics and reviewed failure reasons enter history.
use super::*;
use gpui_kit::ScrollHandle;
use gpui_kit::component::{
    FocusableExt,
    badge::Badge,
    live_region::LiveRegion,
    notification::{Notification, NotificationType},
    popover::Popover,
    scroll::ScrollableElement,
};
#[cfg(test)]
use gpui_kit::test::TestSupportExt;
use std::cell::Cell;
use std::net::{IpAddr, SocketAddr};
use std::time::Instant;
mod clear;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Fault {
    Start,
    Stop,
    Probe,
    SystemRead,
    Enable,
    Restore,
    Network,
    Interfaces,
    Capture,
    Vpn,
    Devices,
    Gateway,
    DeviceSave,
    Certificate,
    Clear,
    Event,
}

impl Fault {
    fn system_proxy(self) -> bool {
        matches!(
            self,
            Self::Stop
                | Self::Probe
                | Self::SystemRead
                | Self::Enable
                | Self::Restore
                | Self::Network
        )
    }
}

/// Identity of one aggregated TLS client-rejection notice. Ephemeral ports,
/// DNS spelling and localized copy are excluded so one incident stays one entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ProxyNoticeKey {
    host: String,
    reason: String,
    client: Option<String>,
}

impl ProxyNoticeKey {
    pub(super) fn new(host: &str, client: &str, reason: &str) -> Self {
        Self {
            host: canonical_host(host),
            reason: canonical_reason(reason),
            client: canonical_client(client),
        }
    }

    pub(super) fn detail(&self, chinese: bool) -> String {
        let host = if self.host.is_empty() {
            if chinese {
                "未知主机"
            } else {
                "Unknown host"
            }
        } else {
            self.host.as_str()
        };
        match &self.client {
            Some(client) => format!("{host} · {client} · {}", self.reason),
            None if chinese => format!("{host} · 该主机汇总 · {}", self.reason),
            None => format!("{host} · All clients on this host · {}", self.reason),
        }
    }
}

fn canonical_host(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if let Some(host) = proxy::mitm_policy::normalize_host(trimmed) {
        return host;
    }
    // Fall back to a conservative canonical form so malformed or unexpected
    // values still group by host instead of by a port or spelling variant.
    let mut host = trimmed;
    if let Some(rest) = host.strip_prefix('[') {
        if let Some((addr, _)) = rest.split_once(']') {
            host = addr;
        }
    } else if let Some((name, port)) = host.rsplit_once(':')
        && !name.contains(':')
        && !port.is_empty()
        && port.bytes().all(|byte| byte.is_ascii_digit())
    {
        host = name;
    }
    host.trim_end_matches('.').to_ascii_lowercase()
}

/// Reviewed TLS client-rejection reasons that may enter notification detail.
/// Mirrors `proxy::notice::TlsFailureReason::is_certificate_rejection`,
/// including the `CertificateExpired`, `CertificateRevoked` and
/// `UnsupportedCertificate` reasons added by the handshake classifier.
pub(super) const REVIEWED_TLS_REASONS: &[&str] = &[
    "UnknownCA",
    "UnknownIssuer",
    "CertificateUnknown",
    "BadCertificate",
    "UnknownCertificate",
    "SelfSignedCertificate",
    "CertificateExpired",
    "CertificateRevoked",
    "UnsupportedCertificate",
];

/// Normalize a TLS failure reason to a reviewed classifier, or `None` when the
/// value is not on the whitelist (unknown, localized or free-form text).
pub(super) fn reviewed_tls_reason(raw: &str) -> Option<&'static str> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    match lower.as_str() {
        "unknownca" | "unknown_ca" | "unknown ca" => Some("UnknownCA"),
        "unknownissuer" | "unknown_issuer" | "unknown issuer" => Some("UnknownIssuer"),
        "certificateunknown" | "certificate_unknown" | "certificate unknown" => {
            Some("CertificateUnknown")
        }
        "badcertificate" | "bad_certificate" | "bad certificate" => Some("BadCertificate"),
        "unknowncertificate" | "unknown_certificate" | "unknown certificate" => {
            Some("UnknownCertificate")
        }
        "selfsignedcertificate"
        | "self_signed_certificate"
        | "self signed certificate"
        | "self signed"
        | "self-signed"
        | "self-signed certificate" => Some("SelfSignedCertificate"),
        "certificateexpired" | "certificate_expired" | "certificate expired" => {
            Some("CertificateExpired")
        }
        "certificaterevoked" | "certificate_revoked" | "certificate revoked" => {
            Some("CertificateRevoked")
        }
        "unsupportedcertificate" | "unsupported_certificate" | "unsupported certificate" => {
            Some("UnsupportedCertificate")
        }
        _ => REVIEWED_TLS_REASONS
            .iter()
            .copied()
            .find(|reason| *reason == trimmed),
    }
}

fn canonical_reason(raw: &str) -> String {
    reviewed_tls_reason(raw).unwrap_or("Unknown").to_owned()
}

fn canonical_client(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(addr) = trimmed.parse::<SocketAddr>() {
        return Some(canonical_ip(addr.ip()));
    }
    trimmed.parse::<IpAddr>().ok().map(canonical_ip)
}

fn canonical_ip(ip: IpAddr) -> String {
    match ip {
        IpAddr::V6(v6) => v6
            .to_ipv4_mapped()
            .map(IpAddr::V4)
            .unwrap_or(IpAddr::V6(v6))
            .to_string(),
        IpAddr::V4(v4) => v4.to_string(),
    }
}

#[derive(PartialEq)]
pub(super) struct Issue {
    fault: Fault,
    clear: Option<clear::ClearNotice>,
    load: Option<u64>,
    replay: Option<(u64, u64)>,
    summary: [String; 2],
    detail: String,
    recovery: [&'static str; 2],
    notice: Option<ProxyNoticeKey>,
}

impl Issue {
    pub(super) fn load_generation(&self) -> Option<u64> {
        self.load
    }

    pub(super) fn new(fault: Fault, summary: impl Into<String>) -> Self {
        let summary = summary.into();
        Self::localized(fault, summary.clone(), summary)
    }

    pub(super) fn localized(fault: Fault, en: impl Into<String>, zh: impl Into<String>) -> Self {
        Self {
            fault,
            clear: None,
            load: None,
            replay: None,
            summary: [en.into(), zh.into()],
            detail: String::new(),
            recovery: ["", ""],
            notice: None,
        }
    }

    pub(super) fn proxy_notice(mut self, key: ProxyNoticeKey) -> Self {
        self.notice = Some(key);
        self
    }

    fn detail_text(&self, chinese: bool) -> String {
        match &self.notice {
            Some(key) => key.detail(chinese),
            None => self.detail.clone(),
        }
    }

    pub(super) fn for_load(mut self, generation: u64) -> Self {
        self.load = Some(generation);
        self
    }
    pub(super) fn for_replay(mut self, dataset: u64, chain: u64) -> Self {
        self.replay = Some((dataset, chain));
        self
    }

    pub(super) fn guidance(mut self, en: &'static str, zh: &'static str) -> Self {
        self.recovery = [en, zh];
        self
    }

    fn title(&self, chinese: bool, count: usize) -> String {
        let mut title = self.summary[usize::from(chinese)].clone();
        if count > 1 {
            title.push_str(&format!(" ×{count}"));
        }
        title
    }

    pub(super) fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = detail.into();
        self
    }

    pub(super) fn help(mut self, text: &'static str) -> Self {
        self.recovery = [text, text];
        self
    }
}

struct Entry {
    id: usize,
    fold: Option<FocusHandle>,
    report_focus: Option<FocusHandle>,
    issue: Issue,
    clear_history: clear::ClearHistory,
    local: bool,
    unread: bool,
    recovered: bool,
    count: usize,
    window_start: Option<Instant>,
    last_at: Option<Instant>,
}

/// First alert of a repeated proxy notice opens a short aggregation window.
/// Later events only refresh its count and last-seen time.
const PROXY_NOTICE_WINDOW: Duration = Duration::from_secs(60);

impl Entry {
    fn fold_card(&mut self, bell: &FocusHandle, w: &mut Window, cx: &mut App) -> bool {
        let Some(handle) = self.fold.take() else {
            return false;
        };
        if handle.is_focused(w) {
            w.focus(bell, cx);
        }
        true
    }
}

#[derive(Default)]
pub(super) struct Notifications {
    background: bool,
    toolbar: Cell<Pixels>,
    body_tools: Cell<bool>,
    top: Cell<Option<Pixels>>,
    entries: Vec<Entry>,
    next_id: usize,
    copied_clear: Option<usize>,
    pub(super) open: bool,
    pub(super) focus_on_open: Option<FocusHandle>,
    pub(super) history_scroll: ScrollHandle,
}

struct ErrorCard;

impl Workspace {
    /// The host supplies only fixed, localized text, never a path or OS payload.
    pub fn host_error(&mut self, message: &'static str, w: &mut Window, cx: &mut Context<Self>) {
        self.alert(message, w, cx);
    }

    pub(super) fn alert(&mut self, message: &'static str, w: &mut Window, cx: &mut Cx) {
        self.publish(Issue::new(Fault::Event, message), w, cx);
    }

    pub(super) fn failure(
        &mut self,
        title: &'static str,
        error: String,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        let issue = Issue::new(Fault::Event, title).detail(safe_reason(&error));
        cx.emit(WorkspaceEvent::Notice(error));
        self.publish(issue, w, cx);
    }

    pub(super) fn resolve(&mut self, fault: Fault, w: &mut Window, cx: &mut Cx) {
        if fault == Fault::Clear {
            // Only a typed commit can settle a clear, scoped to its dataset.
            return;
        }
        if fault == Fault::Event {
            self.reset_proxy_notice_windows();
        }
        if let Some(entry) = self
            .notifications
            .entries
            .iter_mut()
            .find(|e| e.issue.fault == fault && !e.recovered)
        {
            entry.recovered = true;
            entry.unread = false;
            if entry.fold_card(&self.menu_focus.notifications, w, cx) {
                w.remove_notification1::<ErrorCard>(entry.id, cx);
            }
            cx.notify();
        }
    }

    /// Explicit recovery, service restart or window expiry starts a new
    /// aggregation window on the next notice for the same key.
    pub(super) fn reset_proxy_notice_windows(&mut self) {
        for entry in &mut self.notifications.entries {
            if entry.issue.notice.is_some() {
                entry.window_start = None;
            }
        }
    }

    // A repeated poll of the same fault is not a new incident. In particular,
    // it cannot reopen a dismissed card or reset the user's read state.
    pub(super) fn observe_fault(&mut self, issue: Issue, w: &mut Window, cx: &mut Cx) {
        if !self
            .notifications
            .entries
            .iter()
            .any(|e| !e.recovered && e.issue == issue)
        {
            self.publish(issue, w, cx);
        }
    }

    // Measure the actual wrapped toolbars, including resizable panes. Keep
    // these bounds window-local, without mutating Kit's shared theme.
    pub(crate) fn protect_toolbar(bounds: Bounds<Pixels>, w: &mut Window, cx: &mut App) {
        if bounds.right() > Self::card_left(w, cx)
            && let Some(root) = w.root::<gpui_kit::base::Root>().flatten()
            && let Ok(view) = root.read(cx).view().clone().downcast::<Self>()
        {
            let toolbar = &view.read(cx).notifications.toolbar;
            // ElementExt measures the padding box. Include the bottom hairline.
            toolbar.set(toolbar.get().max(bounds.bottom() + px(1.)));
        }
    }

    pub(crate) fn protect_body_tools(bounds: Bounds<Pixels>, w: &mut Window, cx: &mut App) {
        Self::protect_toolbar(bounds, w, cx);
        if bounds.right() > Self::card_left(w, cx)
            && let Some(root) = w.root::<gpui_kit::base::Root>().flatten()
            && let Ok(view) = root.read(cx).view().clone().downcast::<Self>()
        {
            view.read(cx).notifications.body_tools.set(true);
        }
    }

    fn card_left(w: &Window, cx: &App) -> Pixels {
        let stack = &cx.theme().notification;
        w.viewport_size().width - stack.width - stack.margins.right - w.rem_size() * 0.5
    }

    pub(super) fn measure_notifications(
        &self,
        cx: &Cx,
    ) -> impl FnOnce(Bounds<Pixels>, &mut Window, &mut App) + use<> {
        self.notifications.toolbar.set(px(0.));
        self.notifications.body_tools.set(false);
        let owner = cx.weak_entity();
        move |_, w, cx| {
            let Some(view) = owner.upgrade() else { return };
            let input = w.focused_input(cx);
            let otp = input.as_ref().is_some_and(|state| state.as_otp().is_some());
            let input = input.and_then(|state| {
                state
                    .as_input()
                    .map(|e| e.read(cx).input_bounds())
                    .or_else(|| state.as_textarea().map(|e| e.read(cx).input_bounds()))
                    .or_else(|| state.as_editor().map(|e| e.read(cx).input_bounds()))
            });
            let dialog = w.has_active_dialog(cx);
            let state = &view.read(cx).notifications;
            let rem = w.rem_size();
            let viewport = w.viewport_size();
            let left = Self::card_left(w, cx);
            // Kit 1.1 top-right cards enter and exit 96 pt above their resting
            // position. Reserve the sweep as well as a visible 8 pt gap.
            let travel = if state.body_tools.get() {
                px(96.)
            } else {
                Pixels::ZERO
            };
            let gap = px(8.);
            let top = cx
                .theme()
                .notification
                .margins
                .top
                .max(state.toolbar.get() + gap + travel);
            // Reserve three lines of localized copy plus padding and stack peek.
            let height = rem * 7.;
            let focused = input.is_some_and(|bounds| {
                bounds.right() > left
                    && bounds.top() < top + height + gap
                    && bounds.bottom() + gap + travel > top
            });
            let fits = !otp
                && !focused
                && !dialog
                && (!view.read(cx).inspector_modal() || view.read(cx).replaying())
                && !view.read(cx).system_confirming()
                && left > rem * 4.
                && top + height + rem * 2.5 <= viewport.height;
            let next = fits.then_some(top);
            let changed = state.top.replace(next) != next;
            let count = state.entries.iter().filter(|e| e.fold.is_some()).count();
            let limit = Self::card_limit(w);
            if count > 0 && (changed || count > limit) {
                w.defer(cx, move |w, cx| {
                    view.update(cx, |s, cx| {
                        s.limit_cards(if fits { limit } else { 0 }, w, cx)
                    });
                    w.refresh();
                });
            }
        }
    }

    fn card_limit(w: &Window) -> usize {
        if w.viewport_size().width <= w.rem_size() * 55. {
            1
        } else {
            3
        }
    }

    pub(super) fn fold_notifications(&mut self, w: &mut Window, cx: &mut Cx) {
        self.limit_cards(0, w, cx);
        cx.notify();
    }

    fn limit_cards(&mut self, keep: usize, w: &mut Window, cx: &mut Cx) {
        for entry in self
            .notifications
            .entries
            .iter_mut()
            .rev()
            .filter(|e| e.fold.is_some())
            .skip(keep)
        {
            entry.fold_card(&self.menu_focus.notifications, w, cx);
            w.remove_notification1::<ErrorCard>(entry.id, cx);
        }
    }

    pub(super) fn publish(&mut self, issue: Issue, w: &mut Window, cx: &mut Cx) {
        self.record_issue(issue, false, w, cx);
    }

    pub(super) fn resolve_replay(&mut self, dataset: u64, chain: u64, w: &mut Window, cx: &mut Cx) {
        for entry in &mut self.notifications.entries {
            if entry.issue.replay == Some((dataset, chain)) {
                entry.recovered = true;
                entry.unread = false;
                if entry.fold_card(&self.menu_focus.notifications, w, cx) {
                    w.remove_notification1::<ErrorCard>(entry.id, cx);
                }
            }
        }
    }

    pub(super) fn notification_activation(&mut self, w: &mut Window, cx: &mut Cx) {
        self.notifications.background = !w.is_window_active();
        if !self.notifications.background {
            for entry in &mut self.notifications.entries {
                if entry.local && entry.fold_card(&self.menu_focus.notifications, w, cx) {
                    w.remove_notification1::<ErrorCard>(entry.id, cx);
                }
            }
        }
    }
    // A local failure still has one history entry and one live announcement.
    // Do not fold unrelated recovery warnings when recording it.
    pub(super) fn record_issue(&mut self, issue: Issue, inline: bool, w: &mut Window, cx: &mut Cx) {
        let local = inline;
        let inline = local && !self.notifications.background;
        let show = !inline
            && !self.notifications.open
            && self.notifications.top.get().is_some()
            && (!self.inspector_modal() || self.replaying())
            && !self.system_confirming()
            && !w.has_active_dialog(cx);
        if !show && !inline {
            self.limit_cards(0, w, cx);
        }
        let state = &mut self.notifications;
        let same = state.entries.iter().position(|e| {
            if let Some(clear) = issue.clear {
                return !e.recovered && e.issue.clear.is_some_and(|old| old.groups_with(clear));
            }
            e.issue == issue || (issue.fault != Fault::Event && e.issue.fault == issue.fault)
        });
        let mut clear_history = clear::ClearHistory::default();
        let (id, count, previous_focus, previous_report_focus) = if let Some(ix) = same {
            let old = state.entries.remove(ix);
            if let (Some(previous), Some(next)) = (old.issue.clear, issue.clear) {
                clear_history = old.clear_history;
                clear_history.merge(previous, next);
            }
            (
                old.id,
                if (old.issue == issue || issue.clear.is_some()) && !old.recovered {
                    old.count.saturating_add(1)
                } else {
                    1
                },
                old.fold,
                old.report_focus,
            )
        } else {
            // At most 14 other faults + 8 clear stages with/without a copy
            // stay pinned. Both insertion paths have room to evict an event
            // or settled fault at 32, independent of the number of files.
            if state.entries.len() >= 32
                && let Some(ix) = state
                    .entries
                    .iter()
                    .position(|e| e.recovered || e.issue.fault == Fault::Event)
            {
                let mut old = state.entries.remove(ix);
                if old.fold_card(&self.menu_focus.notifications, w, cx) {
                    w.remove_notification1::<ErrorCard>(old.id, cx);
                }
            }
            state.next_id += 1;
            (state.next_id, 1, None, None)
        };
        if inline && previous_focus.is_some() {
            w.remove_notification1::<ErrorCard>(id, cx);
        }
        let fold = show.then(|| previous_focus.unwrap_or_else(|| cx.focus_handle().tab_stop(true)));
        let report_focus = issue
            .load
            .map(|_| previous_report_focus.unwrap_or_else(|| cx.focus_handle().tab_stop(true)));
        state.entries.push(Entry {
            id,
            issue,
            clear_history,
            local,
            unread: !state.open,
            count,
            recovered: false,
            fold,
            report_focus,
            window_start: None,
            last_at: None,
        });
        self.limit_cards(Self::card_limit(w), w, cx);
        if let Some(entry) = self.notifications.entries.last()
            && let Some(focus) = &entry.fold
        {
            Self::push_card(
                entry,
                focus.clone(),
                self.menu_focus.notifications.clone(),
                w,
                cx,
            );
        }
        cx.notify();
    }

    /// Record one classified TLS client-rejection notice. Returns true only
    /// when a new aggregation window opened, which is when the host is alerted.
    /// Within a window later events update the count and last-seen time without
    /// re-pushing a card, stealing focus or resetting read/dismissal state.
    pub(super) fn record_proxy_notice(
        &mut self,
        issue: Issue,
        w: &mut Window,
        cx: &mut Cx,
    ) -> bool {
        let now = Instant::now();
        let show = !self.notifications.open
            && self.notifications.top.get().is_some()
            && (!self.inspector_modal() || self.replaying())
            && !self.system_confirming()
            && !w.has_active_dialog(cx);
        if !show {
            self.limit_cards(0, w, cx);
        }
        let state = &mut self.notifications;
        let same = state.entries.iter().position(|e| e.issue == issue);
        if let Some(ix) = same {
            let within_window = state.entries[ix]
                .window_start
                .is_some_and(|start| now.saturating_duration_since(start) < PROXY_NOTICE_WINDOW)
                && !state.entries[ix].recovered;
            if within_window {
                let entry = &mut state.entries[ix];
                entry.count = entry.count.saturating_add(1);
                entry.last_at = Some(now);
                cx.notify();
                return false;
            }
        }
        let (id, previous_focus, previous_report_focus) = if let Some(ix) = same {
            let old = state.entries.remove(ix);
            (old.id, old.fold, old.report_focus)
        } else {
            // Keep the same 32-entry bound as other notification history.
            if state.entries.len() >= 32
                && let Some(ix) = state
                    .entries
                    .iter()
                    .position(|e| e.recovered || e.issue.fault == Fault::Event)
            {
                let mut old = state.entries.remove(ix);
                if old.fold_card(&self.menu_focus.notifications, w, cx) {
                    w.remove_notification1::<ErrorCard>(old.id, cx);
                }
            }
            state.next_id += 1;
            (state.next_id, None, None)
        };
        let fold = show.then(|| previous_focus.unwrap_or_else(|| cx.focus_handle().tab_stop(true)));
        state.entries.push(Entry {
            id,
            issue,
            clear_history: Default::default(),
            local: false,
            unread: !state.open,
            count: 1,
            recovered: false,
            fold,
            report_focus: previous_report_focus,
            window_start: Some(now),
            last_at: Some(now),
        });
        self.limit_cards(Self::card_limit(w), w, cx);
        if let Some(entry) = self.notifications.entries.last()
            && let Some(focus) = &entry.fold
        {
            Self::push_card(
                entry,
                focus.clone(),
                self.menu_focus.notifications.clone(),
                w,
                cx,
            );
        }
        cx.notify();
        true
    }

    fn push_card(
        entry: &Entry,
        focus: FocusHandle,
        bell: FocusHandle,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        let id = entry.id;

        let owner = cx.weak_entity();
        let view = owner.clone();
        let close = owner.clone();
        let titles = [
            entry.issue.title(false, entry.count),
            entry.issue.title(true, entry.count),
        ];
        w.push_notification(
            Notification::new()
                .with_type(NotificationType::Error)
                .content(move |note, w, cx| {
                    let Some(view) = view.upgrade() else {
                        return div().into_any_element();
                    };
                    let workspace = view.read(cx);
                    // Kit retains an exiting card for the slide animation.
                    // Release its hitbox immediately when the toolbar takes its place.
                    if !workspace
                        .notifications
                        .entries
                        .iter()
                        .any(|e| e.id == id && e.fold.is_some())
                    {
                        note.style().display = Some(Display::None);
                        return div().into_any_element();
                    }
                    let Some(top) = workspace.notifications.top.get() else {
                        note.style().display = Some(Display::None);
                        return div().into_any_element();
                    };
                    note.style().margin.top =
                        Some((top - cx.theme().notification.margins.top).into());
                    let chinese = workspace.chinese;
                    let key_target = bell.clone();
                    let click_target = bell.clone();
                    let label = if chinese {
                        "收起通知"
                    } else {
                        "Dismiss notification"
                    };
                    let title = workspace
                        .notifications
                        .entries
                        .iter()
                        .find(|e| e.id == id)
                        .map(|e| e.issue.title(chinese, e.count))
                        .unwrap_or_else(|| titles[usize::from(chinese)].clone());
                    // Kit's default close affordance is hover-only. Keep a real
                    // tab stop in the content, scoped to this card's lifetime.
                    h_flex()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_sm()
                                .line_height(rems(1.25))
                                .child(title),
                        )
                        .child(
                            ui::icon_button(("notification-fold", id), ui::Glyph::X, label)
                                .track_focus(&focus)
                                .focus_ring(false)
                                .when(focus.is_focused(w), |b| {
                                    b.border_2().border_color(cx.theme().ring)
                                })
                                .on_click(cx.listener(move |note, _, w, cx| {
                                    cx.stop_propagation();
                                    if w.last_input_was_keyboard() {
                                        w.focus(&click_target, cx);
                                    }
                                    note.dismiss(w, cx);
                                })),
                        )
                        .on_key_down(cx.listener(move |note, event: &KeyDownEvent, w, cx| {
                            if event.keystroke.key == "escape" {
                                cx.stop_propagation();
                                w.focus(&key_target, cx);
                                note.dismiss(w, cx);
                            }
                        }))
                        .into_any_element()
                })
                .closable(false)
                .py_2()
                .placement(Anchor::TopRight)
                .id1::<ErrorCard>(id)
                .autohide(false)
                .on_close(move |_, cx| {
                    if let Some(owner) = close.upgrade() {
                        owner.update(cx, |s, cx| {
                            if let Some(entry) =
                                s.notifications.entries.iter_mut().find(|e| e.id == id)
                            {
                                entry.fold = None;
                                cx.notify();
                            }
                        });
                    }
                })
                .on_click(move |_, w, cx| {
                    // Kit still leases this Notification during on_click.
                    // Close the stack after the callback releases the card.
                    let owner = owner.clone();
                    w.defer(cx, move |w, cx| {
                        if let Some(owner) = owner.upgrade() {
                            owner.update(cx, |s, cx| s.show_notifications(true, w, cx));
                        }
                    });
                }),
            cx,
        );
    }

    pub(super) fn show_notifications(&mut self, open: bool, w: &mut Window, cx: &mut Cx) {
        if open {
            if (self.inspector_modal() && !self.replaying())
                || w.has_active_dialog(cx)
                || self.system_confirming()
            {
                return;
            }
            self.dismiss_pickers();
            self.notifications.focus_on_open = None;
            for entry in &mut self.notifications.entries {
                entry.unread = false;
            }
            self.limit_cards(0, w, cx);
        } else if w.last_input_was_keyboard() {
            w.focus(&self.menu_focus.notifications, cx);
            self.notifications.focus_on_open = None;
        } else {
            self.notifications.focus_on_open = None;
        }
        self.notifications.open = open;
        cx.notify();
    }

    pub(super) fn bell(&self, w: &Window, cx: &Cx) -> impl IntoElement + use<> {
        let state = &self.notifications;
        let count = state.entries.iter().filter(|e| e.unread).count();
        let title = self.t("Notifications", "通知");
        let mut label = if count == 0 {
            title.to_string()
        } else {
            self.locale()
                .text(
                    &format!("Notifications · {count} unread"),
                    &format!("通知 · {count} 条未读"),
                )
                .to_owned()
        };
        let active = state.entries.iter().rev().find(|e| {
            !e.recovered && e.issue.fault != Fault::Event && !e.issue.clear.is_some_and(|c| c.muted)
        });
        if let Some(entry) = active.or_else(|| state.entries.iter().rev().find(|e| e.unread)) {
            if active.is_some() {
                label.push_str(self.t(" · Active", " · 未恢复"));
            }
            label.push_str(" · ");
            label.push_str(&entry.issue.title(self.chinese, entry.count));
        }
        let announcement = state
            .entries
            .last()
            .filter(|e| e.unread || (e.issue.clear.is_some_and(|c| !c.muted) && !e.recovered))
            .map(|e| e.issue.title(self.chinese, e.count))
            .unwrap_or_default();
        let trigger = ui::icon_button("notifications", ui::Glyph::Bell, label)
            .track_focus(&self.menu_focus.notifications)
            .capture_key_down(cx.listener(|s, event: &KeyDownEvent, w, cx| {
                if event.keystroke.key == "escape"
                    && s.notifications.open
                    && w.focused(cx).as_ref() == Some(&s.menu_focus.notifications)
                    && !w.has_active_dialog(cx)
                {
                    s.show_notifications(false, w, cx);
                    cx.stop_propagation();
                }
            }))
            .when(active.is_some(), |b| {
                b.text_color(cx.theme().danger)
                    .bg(ui::palette(cx).danger_surface)
            })
            .aria_expanded(state.open);
        let focus_on_open = state
            .focus_on_open
            .as_ref()
            .unwrap_or(&self.menu_focus.notifications);
        let panel = Popover::new("notification-center")
            .anchor(Anchor::TopRight)
            .offset(w.rem_size() * 0.75)
            .trigger(trigger)
            .track_focus(focus_on_open)
            .open(state.open)
            .on_open_change(cx.listener(|s, open, w, cx| s.show_notifications(*open, w, cx)))
            .when(state.open, |popover| {
                // The same diagnostics and restore controls serve all live system faults.
                let system = state
                    .entries
                    .iter()
                    .rev()
                    .find(|e| !e.recovered && e.issue.fault.system_proxy());
                let rows = state.entries.iter().rev().map(|e| {
                    let actions = !e.issue.fault.system_proxy()
                        || system.is_some_and(|latest| latest.id == e.id);
                    self.notification_row(e, actions, cx)
                });
                let heading = div().id("notification-history-heading");
                #[cfg(test)]
                let heading = heading.test_support();
                let notification_rows = v_flex().id("notification-content");
                let notification_scroll = notification_rows
                    .track_scroll(&state.history_scroll)
                    .max_h((w.viewport_size().height - w.rem_size() * 7.).min(w.rem_size() * 28.))
                    .overflow_y_scroll()
                    .vertical_scrollbar(&state.history_scroll)
                    .when(state.entries.is_empty(), |v| {
                        v.child(
                            div()
                                .p_4()
                                .text_sm()
                                .text_color(cx.theme().muted_foreground)
                                .child(self.t("No notifications", "暂无通知")),
                        )
                    })
                    .children(rows);
                popover
                    .p_0()
                    .w((w.rem_size() * 24.).min(w.viewport_size().width - w.rem_size() * 2.))
                    .child(
                        h_flex()
                            .px_3()
                            .py_2()
                            .justify_between()
                            .child(
                                heading
                                    .role(Role::Heading)
                                    .aria_label(title)
                                    .track_focus(&self.menu_focus.notification_heading)
                                    .focus_visible(|d| d.border_1().border_color(cx.theme().ring))
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title),
                            )
                            .child(
                                ui::icon_button(
                                    "notifications-close",
                                    ui::Glyph::X,
                                    self.t("Close", "关闭"),
                                )
                                .small()
                                .size_6()
                                .on_click(
                                    cx.listener(|s, _, w, cx| s.show_notifications(false, w, cx)),
                                ),
                            ),
                    )
                    .child(notification_scroll)
            });
        div()
            .relative()
            .child(
                Badge::new()
                    .count(count)
                    .color(cx.theme().danger)
                    .child(panel),
            )
            .child(
                LiveRegion::new("error-announcement", announcement)
                    .absolute()
                    .size_0()
                    .overflow_hidden(),
            )
    }

    fn notification_row(&self, entry: &Entry, actions: bool, cx: &Cx) -> Div {
        let issue = &entry.issue;
        let summary = issue.title(self.chinese, entry.count);
        let report = issue
            .load
            .filter(|_| actions)
            .zip(entry.report_focus.as_ref());
        let expired = report.is_some_and(|(generation, _)| !self.has_load_report(generation));
        let heading = div().id(("notification-title", entry.id));
        #[cfg(test)]
        let heading = heading.test_support();
        let detail = issue.detail_text(self.chinese);
        let recovery = issue.recovery[usize::from(self.chinese)];
        let (symbol, tint, status) = if entry.recovered {
            (
                ui::Glyph::Check,
                cx.theme().success,
                if issue.clear.is_some() {
                    self.t("Cleared later", "后续已清空")
                } else {
                    self.t("Resolved", "已恢复")
                },
            )
        } else if issue.fault != Fault::Event {
            (
                ui::Glyph::CircleAlert,
                cx.theme().danger,
                if issue.clear.is_some_and(|c| c.muted) {
                    self.t("Muted · pending", "已静音，待处理")
                } else if issue.clear.is_some() {
                    self.t("Pending", "待处理")
                } else {
                    self.t("Active", "未恢复")
                },
            )
        } else {
            (ui::Glyph::CircleAlert, cx.theme().danger, "")
        };
        v_flex()
            .flex_shrink_0()
            .border_t_1()
            .border_color(cx.theme().border)
            .p_3()
            .gap_1()
            .text_xs()
            .child(
                h_flex()
                    .gap_2()
                    .items_start()
                    .child(ui::icon(symbol).mt_0p5().text_color(tint))
                    .child(
                        heading
                            .when_some(
                                entry.report_focus.as_ref().filter(|_| expired),
                                |h, focus| {
                                    h.role(Role::Heading)
                                        .aria_label(summary.clone())
                                        .track_focus(focus)
                                        .focus_visible(|d| {
                                            d.border_1().border_color(cx.theme().ring)
                                        })
                                },
                            )
                            .flex_1()
                            .min_w_0()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(summary),
                    )
                    .when(!status.is_empty(), |row| {
                        row.child(div().text_color(tint).child(status))
                    }),
            )
            .when_some(issue.clear, |v, clear| {
                v.child(self.clear_details(entry, clear, cx))
            })
            .when_some(report, |v, (generation, return_focus)| {
                let entry_id = entry.id;
                v.when(expired, |v| {
                    let message = self.t(
                        "This report has expired. Run the load test again for a new report.",
                        "报告已过期。需要新报告时，请重新运行压测。",
                    );
                    let note = div()
                        .id(("load-report-expired", entry_id))
                        .role(Role::Status)
                        .aria_label(message);
                    #[cfg(test)]
                    let message = gpui_kit::base::TestTextExt::test_text(message, message);
                    v.child(note.child(message))
                })
                .child(
                    Button::new(("load-report", entry_id))
                        .small()
                        .outline()
                        .label(self.t("View report", "查看报告"))
                        .disabled(expired)
                        .when(!expired, |button| {
                            let focus = return_focus.clone();
                            button.track_focus(return_focus).on_click(cx.listener(
                                move |s, _, w, cx| {
                                    s.focus_load_report(generation, entry_id, focus.clone(), w, cx)
                                },
                            ))
                        }),
                )
            })
            .when(!detail.is_empty(), |v| v.child(div().child(detail)))
            .when(!entry.recovered, |v| {
                v.when(!recovery.is_empty(), |v| {
                    v.child(
                        div()
                            .text_color(cx.theme().muted_foreground)
                            .child(recovery),
                    )
                })
                .when(actions, |v| v.children(self.recovery(issue.fault, cx)))
            })
    }
}

// Raw command failures can contain traffic, a path, a service name, or user input.
// Retain fixed diagnoses and OS error codes only. The originating event still
// carries the command's original result for the host.
pub(super) fn safe_reason(error: &str) -> String {
    if let Some((_, tail)) = error.rsplit_once("(os error ")
        && let Some((code, _)) = tail.split_once(')')
        && let Ok(code) = code.parse::<i32>()
        && (1..=255).contains(&code)
    {
        return std::io::Error::from_raw_os_error(code).to_string();
    }
    for reason in [
        "Unsupported Content-Encoding. Use Hex.",
        "不支持此内容编码，请查看 Hex。",
        "More than three content encodings. Use Hex.",
        "内容编码超过三层，请查看 Hex。",
        "Decompression failed. Check the captured bytes in Hex.",
        "解压失败，请在 Hex 中检查采集字节。",
        "Preview exceeds 2 MiB. Use Hex.",
        "预览超过 2 MiB，请查看 Hex。",
        "Invalid or unsupported charset. Use Hex.",
        "字符集不支持或字节无效，请查看 Hex。",
        "Binary body or invalid text. Use Hex.",
        "二进制正文或文本编码无效，请查看 Hex。",
        "Rollback failed",
        "macOS denied access to network settings; check application permissions or managed network policy",
        "networksetup failed; check macOS permissions or managed network policy",
        "System proxy changes are unavailable in the sandboxed App Store build; use the Developer ID build or configure the macOS network proxy manually",
        "Proxy ports must be greater than zero",
        "HTTP and HTTPS proxy ports must be different",
        "max_clients must be greater than zero",
        "max_concurrent_streams must be greater than zero",
        "Proxy idle timeouts must be greater than zero",
        "max_body_capture_size must be greater than zero",
        "Storage retention and max records must be greater than zero",
        "Keep up to 64 scripts.",
        "Script changed. Reopen it.",
        "Changed elsewhere. Reload and edit again.",
        "已在别处修改，请重新载入后再编辑。",
        "HTTP and HTTPS need different ports.",
        "HTTP 和 HTTPS 端口必须不同。",
        "Permission denied",
        "Operation not permitted",
        "Address already in use",
        "No space left on device",
        "No such file or directory",
        "File exists",
        "Is a directory",
        "Read-only file system",
        "Connection refused",
        "Connection reset",
        "Invalid data",
        "Invalid argument",
        "timed out",
        "Binary data. Use Copy hex.",
        "Session expired",
        "No response",
        "No body",
        "Invalid replay request",
        "Certificate changed. Check trust again.",
        "证书已变化，请重新验证信任状态。",
        "Cannot read the recovery snapshot. Check system settings before retrying.",
        "System proxy changed outside Qianlier; refusing to overwrite the newer configuration",
        "System proxy changed outside Qianlier. Recovery snapshot retained",
        "System proxy changed outside Qianlier before enable",
        "Restore verification failed. Recovery snapshot retained",
        "Network service is unavailable or disabled",
        "Restore the currently managed system proxy before selecting another service",
        "Authenticated system proxies cannot be safely replaced because credentials are not readable",
        "This network service already has PAC, SOCKS or automatic proxy discovery enabled; disable it manually before Qianlier manages HTTP/HTTPS proxy",
        "An external HTTP or HTTPS proxy is already enabled on this service",
        "The running proxy port changed. Refresh and retry.",
        "Proxy state changed. Refresh before enabling.",
        "代理状态已变化，请刷新后再启用。",
        "Could not verify the managed service. Check system settings.",
        "无法确认接管状态，请检查系统设置。",
    ] {
        if error.contains(reason) {
            return reason.to_owned();
        }
    }
    String::new()
}

impl Notifications {
    pub(super) fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    #[cfg(test)]
    pub(super) fn load_report_entry_id_for_test(&self, generation: u64) -> Option<usize> {
        self.entries
            .iter()
            .rev()
            .find(|entry| entry.issue.load_generation() == Some(generation))
            .map(|entry| entry.id)
    }

    pub(super) fn load_report_entry_index(&self, id: usize, generation: u64) -> Option<usize> {
        self.entries
            .iter()
            .rev()
            .position(|entry| entry.id == id && entry.issue.load_generation() == Some(generation))
    }

    pub(super) fn has_load_report_entry(&self, id: usize, generation: u64) -> bool {
        self.load_report_entry_index(id, generation).is_some()
    }
}

#[cfg(test)]
impl Notifications {
    pub(crate) fn event_count(&self) -> usize {
        self.entries
            .iter()
            .filter(|entry| entry.issue.fault == Fault::Event)
            .map(|entry| entry.count)
            .sum()
    }

    pub(crate) fn entry_len(&self) -> usize {
        self.entries.len()
    }

    pub(crate) fn notice_entries(&self) -> Vec<(String, String, Option<String>, usize)> {
        self.entries
            .iter()
            .filter_map(|entry| {
                entry.issue.notice.as_ref().map(|key| {
                    (
                        key.host.clone(),
                        key.reason.clone(),
                        key.client.clone(),
                        entry.count,
                    )
                })
            })
            .collect()
    }

    /// (count, window_start, last_at, unread, card_open)
    pub(crate) fn notice_state(
        &self,
        host: &str,
        reason: &str,
        client: Option<&str>,
    ) -> Option<(usize, Instant, Instant, bool, bool)> {
        self.entries.iter().find_map(|entry| {
            let key = entry.issue.notice.as_ref()?;
            if key.host != host || key.reason != reason || key.client.as_deref() != client {
                return None;
            }
            Some((
                entry.count,
                entry.window_start?,
                entry.last_at?,
                entry.unread,
                entry.fold.is_some(),
            ))
        })
    }

    pub(crate) fn notice_id(
        &self,
        host: &str,
        reason: &str,
        client: Option<&str>,
    ) -> Option<usize> {
        self.entries.iter().find_map(|entry| {
            let key = entry.issue.notice.as_ref()?;
            (key.host == host && key.reason == reason && key.client.as_deref() == client)
                .then_some(entry.id)
        })
    }

    pub(crate) fn expire_proxy_notices(&mut self) {
        let expired = Instant::now()
            .checked_sub(PROXY_NOTICE_WINDOW + Duration::from_millis(1))
            .unwrap_or_else(Instant::now);
        for entry in &mut self.entries {
            if entry.issue.notice.is_some() {
                entry.window_start = Some(expired);
            }
        }
    }
}
