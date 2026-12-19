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
use gpui_kit::component::scroll::ScrollableElement;
mod routes;
pub use host::{DesktopCommand, Locale, Route, WorkspaceEvent};
const ROUTES: [(Route, &str, &str); 7] = [
    (Route::Proxy, "Proxy", "代理"),
    (Route::Capture, "Capture", "抓包"),
    (Route::Breakpoints, "Breakpoints", "断点"),
    (Route::Rewrite, "Rewrite", "重写"),
    (Route::Scripts, "Scripts", "脚本"),
    (Route::Devices, "Devices", "设备"),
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
    cx.new(|cx| Workspace::new(backend, runtime, settings, window, cx))
}
pub struct Workspace {
    backend: Arc<Backend>,
    runtime: tokio::runtime::Handle,
    settings: DaoSettings,
    status: String,
    running: Option<events::Running>,
    dropped: u64,
    ins: inspector::Inspector,
    pending: events::Pending,
    restart_required: bool,
    subscriptions: Vec<Task<()>>,
    find: Entity<InputState>,
    notes: Entity<TextareaState>,
    tags: Entity<InputState>,
    route: Route,
    pages: routes::Pages,
    chinese: bool,
    appearance_path: Option<std::path::PathBuf>,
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
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("URL / Host"));
        cx.subscribe_in(&query, window, |s, _, e, w, cx| {
            if matches!(e, InputEvent::Change) {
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
            ins: Default::default(),
            pending: events::Pending::new(window, cx),
            restart_required: false,
            subscriptions: vec![],
            find: cx.new(|cx| InputState::new(window, cx)),
            notes: cx.new(|cx| TextareaState::new(window, cx)),
            tags: cx.new(|cx| InputState::new(window, cx).placeholder("tag, tag")),
            route: Route::Proxy,
            pages: Default::default(),
            chinese: true,
            appearance_path: None,
            query,
            scope_name: cx.new(|cx| InputState::new(window, cx)),
        };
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
                other => other.to_owned(),
            },
        };
        if self.restart_required && self.running.is_some() {
            label.push_str(self.t(" · Restart required", " · 需重启"));
        }
        label
    }
}
impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let compact = window.viewport_size().width < window.rem_size() * 52.;
        let mut nav = if compact {
            h_flex().flex_wrap().px_1()
        } else {
            v_flex().w_32().p_2()
        }
        .bg(cx.theme().sidebar)
        .flex_shrink_0()
        .gap_1();
        for (ix, en, zh) in ROUTES {
            nav = nav.child(
                Button::new(en)
                    .ghost()
                    .small()
                    .when(compact, |b| b.xsmall())
                    .selected(self.route == ix)
                    .label(self.t(en, zh))
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.navigate(ix, w, cx);
                        cx.notify()
                    })),
            );
        }
        let bar = h_flex()
            .gap_2()
            .px_2()
            .py_1()
            .flex_shrink_0()
            .border_b_1()
            .border_color(cx.theme().border)
            .child("Qianlier")
            .child(div().flex_1())
            .child(
                Button::new("locale")
                    .small()
                    .ghost()
                    .label(self.t("中文", "English"))
                    .on_click(cx.listener(|this, _, w, cx| {
                        this.chinese = !this.chinese;
                        this.save_appearance(w, cx);
                        this.sync_query_hint(w, cx);
                        cx.emit(WorkspaceEvent::LocaleChanged(this.locale()));
                        cx.notify()
                    })),
            )
            .child(
                Button::new("theme")
                    .small()
                    .ghost()
                    .label(self.t("Theme", "主题"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        Theme::change(
                            if cx.theme().is_dark() {
                                ThemeMode::Light
                            } else {
                                ThemeMode::Dark
                            },
                            Some(window),
                            cx,
                        );
                        this.save_appearance(window, cx);
                    })),
            );
        // Keep navigation, decisions and status fixed. Wide route editors
        // own a scrollable viewport when their controls no longer fit.
        let decisions = self.decisions(cx);
        let page = self.content(window, cx);
        let content = if self.route == Route::Proxy
            || (!compact
                && window.viewport_size().height >= window.rem_size() * 33.
                && decisions.is_none())
        {
            page
        } else {
            div()
                .id(SharedString::from(format!("viewport-{:?}", self.route)))
                .size_full()
                .child(
                    div()
                        .size_full()
                        .min_w(rems(46.))
                        .min_h(rems(27.))
                        .flex_shrink_0()
                        .child(page),
                )
                .overflow_scrollbar()
                .into_any_element()
        };
        let status = self.service_label();
        let drops = format!("{} {}", self.t("Dropped", "丢弃记录"), self.dropped);
        let footer = h_flex()
            .id("service-status")
            .role(Role::Status)
            .aria_label(format!("{status} · {drops}"))
            .border_t_1()
            .border_color(cx.theme().border)
            .px_3()
            .h_7()
            .flex_shrink_0()
            .gap_2()
            .text_xs()
            .child(div().flex_1().min_w_0().truncate().child(status))
            .child(
                div()
                    .flex_shrink_0()
                    .when(self.dropped > 0, |d| d.text_color(cx.theme().warning))
                    .child(drops),
            );
        #[cfg(test)]
        let footer = gpui_kit::test::TestSupportExt::test_support(footer);
        v_flex()
            .size_full()
            .text_sm()
            .bg(cx.theme().background)
            .text_color(cx.theme().foreground)
            .child(bar)
            .children(decisions)
            .child(
                h_flex()
                    .when(compact, |d| d.flex_col())
                    .flex_1()
                    .min_h_0()
                    .items_stretch()
                    .child(
                        div()
                            .id("sidebar")
                            .flex_shrink_0()
                            .when(!compact, |d| d.overflow_y_scroll())
                            .child(nav),
                    )
                    .child(div().flex_1().min_w_0().min_h_0().child(content)),
            )
            .child(footer)
    }
}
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
    fn command(&self, w: &Window, cx: &Cx, task: impl Future<Output = Job<()>> + Send + 'static) {
        let b = self.backend.clone();
        self.run(
            w,
            cx,
            async move {
                task.await?;
                commands::settings::get_settings(&b.state).await
            },
            |s, settings, w, cx| {
                s.settings = settings;
                s.refresh(w, cx);
                w.push_notification(s.t("Done", "操作完成"), cx);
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
            self.ins.reset();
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
        } else {
            "URL / Host"
        };
        self.query
            .update(cx, |q, cx| q.set_placeholder(hint, w, cx));
    }
    fn transitioning(&self) -> bool {
        matches!(self.status.as_str(), "Starting" | "Stopping")
    }
    fn can_toggle(&self, cx: &App) -> bool {
        !self.transitioning()
            && (self.status == "Running"
                || self.route != Route::Capture
                || self.pages.capture.can_start(cx))
    }
    fn toggle(&self, w: &mut Window, cx: &mut Cx) {
        if !self.can_toggle(cx) {
            return;
        }
        let b = self.backend.clone();
        if self.status == "Running" {
            self.command(
                w,
                cx,
                async move { commands::proxy::stop_proxy(&b.state).await },
            )
        } else if self.route == Route::Capture {
            routes::capture::start(self, w, cx)
        } else {
            self.command(w, cx, async move {
                commands::proxy::start_proxy(&b.state).await
            })
        }
    }
}

#[cfg(test)]
mod ui_tests;
