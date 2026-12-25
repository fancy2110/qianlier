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
mod preferences;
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

#[derive(Clone, Copy, PartialEq, Eq)]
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
    feedback: Option<String>,
    feedback_timer: Option<Task<()>>,
    proxy_pending: Option<RunAction>,
    proxy_error: Option<ProxyFailure>,
    proxy_error_open: bool,
    toggle_finished: Arc<tokio::sync::Notify>,
    ssl_busy: bool,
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
            feedback: None,
            feedback_timer: None,
            proxy_pending: None,
            proxy_error: None,
            proxy_error_open: false,
            toggle_finished: Default::default(),
            ssl_busy: false,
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
        };
        cx.subscribe_in(&s.find, window, Self::find_event).detach();
        // A host edit can precede the first visit to Settings or Rules.
        cx.subscribe_self(|s, event: &WorkspaceEvent, cx| {
            match event {
                WorkspaceEvent::SettingsSaved { restart_required } => {
                    s.restart_required = *restart_required
                }
                WorkspaceEvent::ServiceChanged(status) => {
                    s.ins.ssl_feedback = None;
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
            if w.is_window_active() && !s.system_writing() {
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
                failure
                    if failure.starts_with("Failed")
                        && (self.proxy_error.is_some()
                            || self.proxy_pending == Some(RunAction::Start)) =>
                {
                    self.t("Failed", "启动失败").into()
                }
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
        let nav = self.rail(window, cx);
        let bar = self.title(window, cx);
        // Each route owns scrolling within the actual remaining viewport.
        let decisions = self.decisions(window, cx);
        let content = (!self.hit_fills_view(window)).then(|| self.content(window, cx));
        let footer = self.footer(window, cx);
        v_flex()
            .on_action(
                cx.listener(|s, _: &TogglePacketDetail, w, cx| s.toggle_packet_detail(w, cx)),
            )
            .size_full()
            .text_size(ui::unit(13.))
            .line_height(ui::unit(19.))
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(bar)
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(nav)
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
    }
}
actions!(qianlier, [TogglePacketDetail]);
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
        let handle = self.runtime.spawn(task);
        cx.spawn_in(w, async move |this, cx| {
            let result = handle.await.map_err(|e| e.to_string()).and_then(|r| r);
            if let Err(e) = this.update_in(cx, |s, w, cx| {
                match result {
                    Ok(v) => done(s, v, w, cx),
                    Err(e) => {
                        cx.emit(WorkspaceEvent::Notice(e.clone()));
                        w.push_notification(e, cx);
                    }
                }
                cx.notify();
            }) {
                eprintln!("Window closed: {e}")
            }
        })
        .detach();
    }
    fn proxy_feedback(&mut self, message: impl Into<String>, cx: &mut Cx) {
        if self.route != Route::Proxy {
            return;
        }
        self.feedback = Some(message.into());
        self.feedback_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(2)).await;
            if let Err(error) = this.update(cx, |s, cx| {
                s.feedback = None;
                cx.notify();
            }) {
                eprintln!("Feedback window closed: {error}");
            }
        }));
        cx.notify();
    }

    fn command(&self, w: &Window, cx: &Cx, task: impl Future<Output = Job<()>> + Send + 'static) {
        let quiet = self.route == Route::Proxy;
        let b = self.backend.clone();
        self.run(
            w,
            cx,
            async move {
                task.await?;
                commands::settings::get_settings(&b.state).await
            },
            move |s, settings, w, cx| {
                s.settings = settings;
                s.refresh(w, cx);
                if !quiet {
                    w.push_notification(s.t("Done", "操作完成"), cx);
                }
            },
        );
    }
    fn confirm(
        &self,
        question: &str,
        w: &mut Window,
        cx: &mut Cx,
        task: impl Future<Output = Job<()>> + Send + 'static,
    ) {
        let response = w.prompt(
            PromptLevel::Warning,
            question,
            None,
            &[self.t("Cancel", "取消"), self.t("Continue", "继续")],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            if response.await == Ok(1)
                && let Err(e) = this.update_in(cx, |s, w, cx| s.command(w, cx, task))
            {
                eprintln!("{e}")
            }
        })
        .detach();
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
                w.push_notification(
                    self.t(
                        "Stop the active service before switching modes.",
                        "请先停止正在运行的服务再切换模式。",
                    ),
                    cx,
                );
                return;
            }
        }
        if self.route != ix {
            self.dismiss_pickers();
            self.ins.reset();
            self.feedback = None;
            self.feedback_timer = None;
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
    pub fn can_toggle(&self, cx: &App) -> bool {
        !self.transitioning()
            && self.proxy_pending.is_none()
            && !self.pages.capture.is_starting()
            && !self.system_writing()
            && !self.stop_blocked()
            && (self.status == "Running"
                || self.route != Route::Capture
                || self.pages.capture.can_start(cx))
    }
    fn toggle(&mut self, w: &mut Window, cx: &mut Cx) {
        if !self.can_toggle(cx) {
            return;
        }
        let stop = self.status == "Running";
        if !stop && self.route == Route::Capture {
            routes::capture::start(self, w, cx);
        } else {
            let b = self.backend.clone();
            let proxy = self.route == Route::Proxy;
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
                            if !stop || port.is_some() {
                                s.proxy_error = None;
                                s.proxy_error_open = false;
                            }
                            if !proxy && settings.is_ok() {
                                w.push_notification(s.t("Done", "操作完成"), cx);
                            }
                        }
                        Err(error) => {
                            cx.emit(WorkspaceEvent::Notice(error.message().to_owned()));
                            if stop {
                                s.system_failure(w, cx);
                            }
                            s.proxy_error = Some(error);
                        }
                    }
                    match settings {
                        Ok(settings) => s.settings = settings,
                        Err(error) => {
                            cx.emit(WorkspaceEvent::Notice(error.clone()));
                            w.push_notification(error, cx);
                        }
                    }
                    s.refresh(w, cx);
                },
            );
        }
    }
}

#[cfg(test)]
mod ui_tests;
