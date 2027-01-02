use gpui_kit::{
    component::{
        ActiveTheme, Selectable, Sizable, Theme, ThemeMode,
        button::*,
        h_flex,
        input::{Input, InputState},
        v_flex,
    },
    *,
};

mod host;
mod notifications;
mod preferences;
use notifications::{
    Fault, Issue, Notifications, ProxyNoticeKey, reviewed_tls_reason, safe_reason,
};
mod proxy_error;
use proxy_error::ProxyFailure;
mod ui;
use gpui_kit::component::scroll::ScrollableElement;
mod routes;
pub use host::{DesktopCommand, Locale, Route, WorkspaceEvent};
const ROUTES: [(Route, &str, &str); 7] = [
    (Route::Proxy, "Proxy", "Proxy 代理"),
    (Route::Capture, "Capture", "Capture 抓包"),
    (Route::Breakpoints, "Breakpoints", "断点"),
    (Route::Rewrite, "Rewrite", "重写规则"),
    (Route::Scripts, "Scripts", "脚本"),
    (Route::Devices, "Devices", "设备隧道"),
    (Route::Settings, "Settings", "设置"),
];

/// Build the view inside a host-owned GPUI Kit Root. The host initializes Kit,
/// retains the runtime, and calls Backend::shutdown before exit.
pub fn mount(
    backend: Arc<Backend>,
    runtime: tokio::runtime::Handle,
    settings: DaoSettings,
    window: &mut Window,
    cx: &mut App,
) -> Entity<Workspace> {
    ui::install(cx);
    cx.new(|cx| Workspace::new(backend, runtime, settings, window, cx))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RunAction {
    Start,
    Stop,
}

pub struct Workspace {
    backend: Arc<Backend>,
    runtime: tokio::runtime::Handle,
    settings: DaoSettings,
    status: String,
    running: Option<events::Running>,
    dropped: u64,
    notifications: Notifications,
    proxy_pending: Option<RunAction>,
    toggle_finished: Arc<tokio::sync::Notify>,
    ssl_busy: bool,
    /// Hosts decrypted by the running proxy policy. `None` while the proxy is
    /// stopped or when runtime policy is unknown; never derived from rows.
    runtime_ssl_hosts: Option<std::collections::HashSet<String>>,
    ins: inspector::Inspector,
    pending: events::Pending,
    restart_required: bool,
    subscriptions: Vec<Task<()>>,
    find: Entity<InputState>,
    find_button: FocusHandle,
    _inspector_keys: Subscription,
    notes: Entity<TextareaState>,
    tags: Entity<InputState>,
    route: Route,
    pages: routes::Pages,
    chinese: bool,
    appearance_path: Option<std::path::PathBuf>,
    favorites_path: Option<std::path::PathBuf>,
    list_focus: FocusHandle,
    menu_focus: ui::MenuFocus,
    query: Entity<InputState>,
    scope_name: Entity<InputState>,
    #[cfg(test)]
    window_activation_observer_hits: usize,
    #[cfg(test)]
    window_reactivation_branch_hits: usize,
    #[cfg(test)]
    system_refresh_entry_hits: usize,
    #[cfg(test)]
    previous_response_test_gate: Option<std::sync::Arc<PreviousResponseTestGate>>,
    #[cfg(test)]
    last_inspected_text: Option<(String, String)>,
}

#[cfg(test)]
#[derive(Default)]
pub(crate) struct PreviousResponseTestGate {
    pub(crate) started: std::sync::atomic::AtomicBool,
    pub(crate) release: tokio::sync::Notify,
    pub(crate) completion_read_started: std::sync::atomic::AtomicBool,
    pub(crate) completion_read_generation: std::sync::atomic::AtomicU64,
    pub(crate) completion_read_release: tokio::sync::Notify,
    pub(crate) callback_ran: std::sync::atomic::AtomicBool,
    pub(crate) callback_completed: std::sync::atomic::AtomicBool,
}

#[cfg(test)]
struct PreviousResponseCompletion(std::sync::Arc<PreviousResponseTestGate>);

#[cfg(test)]
impl Drop for PreviousResponseCompletion {
    fn drop(&mut self) {
        self.0
            .callback_completed
            .store(true, std::sync::atomic::Ordering::SeqCst);
    }
}
impl Workspace {
    fn new(
        backend: Arc<Backend>,
        runtime: tokio::runtime::Handle,
        settings: DaoSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let query =
            cx.new(|cx| InputState::new(window, cx).placeholder("主机、路径、状态或 #标签"));
        cx.subscribe_in(&query, window, |s, _, e, w, cx| {
            if matches!(e, InputEvent::Change) {
                s.close_recent(cx);
                s.refresh(w, cx)
            }
        })
        .detach();
        let mut s = Self {
            backend,
            settings,
            runtime,
            status: "Idle".into(),
            running: None,
            dropped: 0,
            notifications: Notifications::default(),
            proxy_pending: None,
            toggle_finished: Default::default(),
            ssl_busy: false,
            runtime_ssl_hosts: None,
            ins: inspector::Inspector::proxy(),
            pending: events::Pending::new(window, cx),
            restart_required: false,
            subscriptions: vec![],
            find_button: cx.focus_handle().tab_stop(true),
            _inspector_keys: Self::inspector_keys(window, cx),
            find: cx.new(|cx| InputState::new(window, cx).placeholder("搜索正文…")),
            notes: cx.new(|cx| TextareaState::new(window, cx)),
            tags: cx.new(|cx| InputState::new(window, cx).placeholder("tag, tag")),
            route: Route::Proxy,
            pages: Default::default(),
            chinese: true,
            appearance_path: None,
            favorites_path: None,
            list_focus: cx.focus_handle().tab_stop(true),
            menu_focus: ui::MenuFocus::new(cx),
            query,
            scope_name: cx.new(|cx| InputState::new(window, cx)),
            #[cfg(test)]
            window_activation_observer_hits: 0,
            #[cfg(test)]
            window_reactivation_branch_hits: 0,
            #[cfg(test)]
            system_refresh_entry_hits: 0,
            #[cfg(test)]
            previous_response_test_gate: None,
            #[cfg(test)]
            last_inspected_text: None,
        };
        cx.subscribe_in(&s.notes, window, |s, _, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                s.track_notes_change(cx);
                cx.notify();
            }
        })
        .detach();
        cx.subscribe_in(&s.tags, window, |s, _, event, _, cx| {
            if matches!(event, InputEvent::Change) {
                s.track_tags_change(cx);
                cx.notify();
            }
        })
        .detach();
        cx.subscribe_in(&s.find, window, Self::find_event).detach();
        // A host edit can precede the first visit to Settings or Rules.
        cx.subscribe_self(|s, event: &WorkspaceEvent, cx| {
            match event {
                WorkspaceEvent::SettingsSaved { restart_required } => {
                    s.restart_required = *restart_required
                }
                WorkspaceEvent::ServiceChanged(status) => {
                    s.ins.ssl_feedback = None;
                    s.runtime_ssl_hosts =
                        if s.running.is_some_and(|running| running.ports.is_some()) {
                            Some(s.settings.ssl_proxying_hosts.iter().cloned().collect())
                        } else {
                            None
                        };
                    if status == "Idle" || status.starts_with("Failed") {
                        s.restart_required = false;
                    }
                }
                _ => return,
            }
            cx.notify();
        })
        .detach();
        s.refresh(window, cx);
        s.listen(window, cx);
        s.events(window, cx);
        cx.observe_window_activation(window, |s, w, cx| {
            #[cfg(test)]
            {
                s.window_activation_observer_hits += 1;
            }
            s.notification_activation(w, cx);
            if w.is_window_active() && !s.system_writing() {
                #[cfg(test)]
                {
                    s.window_reactivation_branch_hits += 1;
                }
                s.refresh_system(true, w, cx);
            }
        })
        .detach();
        s.refresh_devices(cx);
        s.refresh_system(true, window, cx);
        s
    }
    fn t(&self, en: &'static str, zh: &'static str) -> &'static str {
        self.locale().text(en, zh)
    }
}
impl Workspace {
    fn service_label(&self) -> String {
        let mut label = match self.running {
            Some(events::Running {
                ports: Some((http, https)),
                ..
            }) => format!(
                "{} · HTTP {http} / HTTPS {https}",
                self.t("Running", "运行中")
            ),
            Some(active) => format!("{} · {}", self.t("Running", "运行中"), active.mode.label()),
            None => match self.status.as_str() {
                "Idle" => self.t("Idle", "已停止").into(),
                "Starting" => self.t("Starting…", "正在启动…").into(),
                "Stopping" => self.t("Stopping…", "正在停止…").into(),
                failure if failure.starts_with("Failed") => self.t("Failed", "启动失败").into(),
                other => other.to_owned(),
            },
        };
        if self.restart_required
            && self.running.is_some()
            && !matches!(self.route, Route::Breakpoints | Route::Rewrite)
        {
            label.push_str(self.t(" · Restart required", " · 需重启"));
        }
        label
    }
}
impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::base::ElementExt as _;
        let nav = (!self.replaying()).then(|| self.rail(window, cx));
        let bar = self.title(window, cx);
        // Each route owns scrolling within the actual remaining viewport.
        let decisions = self.decisions(window, cx);
        let details_focus = window
            .use_keyed_state(
                format!("ssl-tls-error-details-{}", self.ins.selected_id()),
                cx,
                |_, cx| cx.focus_handle().tab_stop(true),
            )
            .read(cx)
            .clone();
        let content = (!self.hit_fills_view(window)).then(|| {
            if let Some(editor) = self.active_replay() {
                editor.into_any_element()
            } else {
                self.content(window, cx, &details_focus)
            }
        });
        let footer = self.footer(window, cx);
        v_flex()
            .on_action(
                cx.listener(|s, _: &TogglePacketDetail, w, cx| s.toggle_packet_detail(w, cx)),
            )
            .size_full()
            .text_size(ui::unit(13.))
            .line_height(ui::unit(20.))
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(bar)
            .children(self.clear_reminder(cx))
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .children(nav)
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .min_h_0()
                            .overflow_hidden()
                            .children(decisions)
                            .when_some(content, |v, body| {
                                v.child(div().flex_1().min_h_0().min_w_0().child(body))
                            }),
                    ),
            )
            .child(footer)
            .children(self.inspector_dialog(window, cx))
            .on_prepaint(self.measure_notifications(cx))
    }
}
actions!(qianlier, [TogglePacketDetail]);
#[cfg(test)]
mod backend_isolation_tests;
mod body;
mod events;
mod inspector;
use gpui_kit::component::{
    Disableable, WindowExt, h_resizable,
    input::{InputEvent, Textarea, TextareaState},
    menu::{ContextMenuExt, PopupMenuItem},
    resizable_panel,
};
use gpui_kit::prelude::FluentBuilder;
use qianlier::{
    Backend, commands,
    model::traffic::{TrafficListRecord, TrafficRecord},
    settings::DaoSettings,
};
use serde_json::Value;
use std::{sync::Arc, time::Duration};

fn button(id: &'static str, label: &'static str) -> Button {
    Button::new(id).small().ghost().label(label)
}
type Cx<'a> = Context<'a, Workspace>;
type Job<T> = Result<T, String>;

impl Workspace {
    fn run<T: Send + 'static>(
        &self,
        w: &Window,
        cx: &Cx,
        task: impl Future<Output = Job<T>> + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Cx) + 'static,
    ) {
        self.run_named(self.t("Operation failed", "操作失败"), w, cx, task, done)
    }
    fn run_named<T: Send + 'static>(
        &self,
        failure: &'static str,
        w: &Window,
        cx: &Cx,
        task: impl Future<Output = Job<T>> + Send + 'static,
        done: impl FnOnce(&mut Self, T, &mut Window, &mut Cx) + 'static,
    ) {
        let handle = self.runtime.spawn(task);
        cx.spawn_in(w, async move |this, cx| {
            let result = handle.await.map_err(|e| e.to_string()).and_then(|r| r);
            if let Err(e) = this.update_in(cx, |s, w, cx| {
                match result {
                    Ok(v) => done(s, v, w, cx),
                    Err(error) => s.failure(failure, error, w, cx),
                }
                cx.notify();
            }) {
                eprintln!("Window closed: {e}")
            }
        })
        .detach();
    }
    fn proxy_feedback(&self, message: impl Into<String>, w: &mut Window, cx: &mut Cx) {
        if self.route == Route::Proxy {
            w.push_notification(
                gpui_kit::component::notification::Notification::info(message.into()),
                cx,
            );
        }
    }

    fn listen(&mut self, w: &mut Window, cx: &mut Cx) {
        let mut rev = self.backend.revision.clone();
        self.subscriptions
            .push(cx.spawn_in(w, async move |this, cx| {
                while rev.changed().await.is_ok() {
                    cx.background_executor()
                        .timer(Duration::from_millis(200))
                        .await;
                    rev.borrow_and_update();
                    if this.update_in(cx, |s, w, cx| s.refresh(w, cx)).is_err() {
                        break;
                    }
                }
            }));
    }
    fn navigate(&mut self, ix: Route, w: &mut Window, cx: &mut Cx) {
        if matches!(ix, Route::Proxy | Route::Capture) && self.route != ix {
            let requested = if ix == Route::Proxy {
                qianlier::settings::NetworkMode::Proxy
            } else {
                qianlier::settings::NetworkMode::Capture
            };
            if self.transitioning()
                || (self.status == "Running"
                    && requested != self.running.map_or(self.settings.network_mode, |r| r.mode))
            {
                self.alert(
                    self.t(
                        "Stop the active service before switching modes.",
                        "请先停止正在运行的服务再切换模式。",
                    ),
                    w,
                    cx,
                );
                return;
            }
        }
        if self.notifications.open {
            self.show_notifications(false, w, cx);
        }
        if self.route != ix {
            let leaving = self.route;
            if leaving == Route::Proxy && !self.stash_annotation_drafts(cx) {
                return;
            }
            if matches!(leaving, Route::Proxy | Route::Capture) {
                let focus = if self.query.focus_handle(cx).is_focused(w) {
                    inspector::RouteFocus::Query
                } else if self.notes.focus_handle(cx).is_focused(w) {
                    inspector::RouteFocus::Notes
                } else if self.tags.focus_handle(cx).is_focused(w) {
                    inspector::RouteFocus::Tags
                } else if self.list_focus.is_focused(w) {
                    inspector::RouteFocus::List
                } else {
                    inspector::RouteFocus::Route
                };
                let focus = if w.has_focused_input(cx)
                    && !(self.query.focus_handle(cx).is_focused(w)
                        && matches!(ix, Route::Proxy | Route::Capture))
                {
                    inspector::RouteFocus::Route
                } else {
                    focus
                };
                self.ins.save_route_context(
                    leaving,
                    self.query.read(cx).value().to_string(),
                    focus,
                );
            }
            // An unmounted search input cannot forward Tab to the new route.
            if w.has_focused_input(cx)
                && !(self.query.focus_handle(cx).is_focused(w)
                    && matches!(ix, Route::Proxy | Route::Capture))
            {
                w.focus(&self.menu_focus.active_route, cx);
            }
            self.dismiss_pickers();
            self.ins.reset();
            if matches!(ix, Route::Proxy | Route::Capture) {
                let dataset = self.ins.dataset();
                let query = self.ins.activate_route_context(ix, dataset);
                self.query.update(cx, |input, cx| {
                    let value = query.unwrap_or_default();
                    if input.value().as_ref() != value {
                        input.set_value(value, w, cx);
                    }
                });
            }
        }
        self.route = ix;
        self.sync_query_hint(w, cx);
        self.enter(w, cx);
        cx.emit(WorkspaceEvent::Navigated(ix));
        self.refresh(w, cx);
        cx.notify()
    }
    fn sync_query_hint(&self, w: &mut Window, cx: &mut Cx) {
        let hint = if self.route == Route::Capture {
            self.t("Protocol / Source / Destination", "协议 / 源 / 目标")
        } else if self.has_plan() {
            self.t("Search results", "在结果中搜索")
        } else {
            self.t("Host, path, status or #tag", "主机、路径、状态或 #标签")
        };
        self.find.update(cx, |q, cx| {
            q.set_placeholder(self.t("Search body…", "搜索正文…"), w, cx)
        });
        self.query
            .update(cx, |q, cx| q.set_placeholder(hint, w, cx));
    }
    fn transitioning(&self) -> bool {
        matches!(self.status.as_str(), "Starting" | "Stopping")
    }
    /// Global proxy start/stop. Starting always selects proxy mode; stopping
    /// ends whichever service is running, including capture.
    pub fn can_toggle_proxy(&self) -> bool {
        !self.transitioning()
            && self.proxy_pending.is_none()
            && !self.pages.capture.is_starting()
            && !self.system_writing()
            && !self.stop_blocked()
    }
    /// Capture toolbar control. Starting requires a valid capture interface.
    pub fn can_toggle(&self, cx: &App) -> bool {
        self.can_toggle_proxy()
            && (self.status == "Running"
                || self.route != Route::Capture
                || self.pages.capture.can_start(cx))
    }
    pub(crate) fn toggle_proxy(&mut self, w: &mut Window, cx: &mut Cx) {
        if !self.can_toggle_proxy() {
            return;
        }
        let stop = self.status == "Running";
        self.run_proxy_action(stop, w, cx);
    }
    pub(crate) fn toggle_capture(&mut self, w: &mut Window, cx: &mut Cx) {
        if !self.can_toggle(cx) {
            return;
        }
        if self.status == "Running" {
            self.run_proxy_action(true, w, cx);
        } else {
            routes::capture::start(self, w, cx);
        }
    }
    fn run_proxy_action(&mut self, stop: bool, w: &mut Window, cx: &mut Cx) {
        let b = self.backend.clone();
        self.proxy_pending = Some(if stop {
            RunAction::Stop
        } else {
            RunAction::Start
        });
        let port = self.running.and_then(|r| r.ports).map(|p| p.0);
        cx.notify();
        self.run(
            w,
            cx,
            async move {
                let result = if stop {
                    commands::proxy::stop_proxy(&b.state)
                        .await
                        .map_err(|message| ProxyFailure::Stop { port, message })
                } else {
                    commands::proxy::start_proxy(&b.state)
                        .await
                        .map_err(ProxyFailure::Start)
                };
                Ok((result, commands::settings::get_settings(&b.state).await))
            },
            move |s, (result, settings), w, cx| {
                s.toggle_finished.notify_one();
                match result {
                    Ok(()) => {
                        s.resolve(if stop { Fault::Stop } else { Fault::Start }, w, cx);
                        if stop && port.is_some() {
                            s.resolve(Fault::Restore, w, cx);
                        }
                    }
                    Err(error) => s.proxy_failure(error, w, cx),
                }
                match settings {
                    Ok(settings) => s.settings = settings,
                    Err(error) => {
                        s.failure(s.t("Couldn’t read settings", "无法读取设置"), error, w, cx);
                    }
                }
                s.refresh(w, cx);
            },
        );
    }
}

#[cfg(test)]
mod ui_tests;
