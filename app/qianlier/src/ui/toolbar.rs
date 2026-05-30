use gpui::{
    div, px, ClickEvent, Context, EventEmitter, FocusHandle, FontWeight,
    InteractiveElement, IntoElement, KeyDownEvent, ParentElement, Render, SharedString, Styled,
    Subscription, Window,
};
use gpui_component::{button::Button, h_flex, ActiveTheme as _, Sizable, ThemeMode};
use settings::DaoSettings;

use crate::{
    model::traffic::TrafficStore,
    service::{NetworkMode, Service, ServiceStatus},
};

#[derive(Debug, Clone)]
pub enum ToolBarEvent {
    Start,
    Stop,
    Clear,
    ModeChanged(NetworkMode),
    SearchChanged(String),
}

pub struct ToolBar {
    focus_handle: FocusHandle,
    is_running: bool,
    current_mode: NetworkMode,
    search_text: String,
    search_focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ToolBarEvent> for ToolBar {}

impl ToolBar {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let dao_sub = cx.observe_global::<DaoSettings>(|this: &mut ToolBar, cx| {
            this.current_mode = DaoSettings::global(cx).network_mode;
            cx.notify();
        });
        let service_sub = cx.observe_global::<Service>(|this: &mut ToolBar, cx| {
            this.is_running = matches!(Service::global(cx).status(), ServiceStatus::Running);
            cx.notify();
        });

        Self {
            focus_handle: cx.focus_handle(),
            is_running: matches!(Service::global(cx).status(), ServiceStatus::Running),
            current_mode: DaoSettings::global(cx).network_mode,
            search_text: String::new(),
            search_focus_handle: cx.focus_handle(),
            _subscriptions: vec![dao_sub, service_sub],
        }
    }

    pub fn set_running(&mut self, running: bool, cx: &mut Context<Self>) {
        self.is_running = running;
        cx.notify();
    }

    fn on_start(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        Service::connect(cx);
        self.is_running = matches!(Service::global(cx).status(), ServiceStatus::Running);
        cx.emit(ToolBarEvent::Start);
        cx.notify();
    }

    fn on_stop(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        Service::disconnect(cx);
        self.is_running = matches!(Service::global(cx).status(), ServiceStatus::Running);
        cx.emit(ToolBarEvent::Stop);
        cx.notify();
    }

    fn on_clear(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        TrafficStore::global_mut(cx).clear();
        cx.emit(ToolBarEvent::Clear);
        cx.notify();
    }

    fn on_mode_select(&mut self, mode: NetworkMode, cx: &mut Context<Self>) {
        DaoSettings::global_mut(cx).network_mode = mode;
        self.current_mode = mode;
        cx.emit(ToolBarEvent::ModeChanged(mode));
        cx.notify();
    }

    fn on_search_key_down(
        &mut self,
        event: &KeyDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event.keystroke.key.as_str() {
            "backspace" => {
                self.search_text.pop();
                cx.emit(ToolBarEvent::SearchChanged(self.search_text.clone()));
                cx.notify();
            }
            "escape" => {
                if !self.search_text.is_empty() {
                    self.search_text.clear();
                    cx.emit(ToolBarEvent::SearchChanged(self.search_text.clone()));
                    cx.notify();
                }
            }
            _ => {
                if let Some(ref ch) = event.keystroke.key_char {
                    if !ch.is_empty() {
                        self.search_text.push_str(ch);
                        cx.emit(ToolBarEvent::SearchChanged(self.search_text.clone()));
                        cx.notify();
                    }
                }
            }
        }
    }

    fn on_clear_search(&mut self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.search_text.clear();
        cx.emit(ToolBarEvent::SearchChanged(self.search_text.clone()));
        cx.notify();
    }
}

impl Render for ToolBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let service_status = Service::global(cx).status().clone();
        self.is_running = matches!(service_status, ServiceStatus::Running);
        let (dot_color, status_suffix) = match service_status {
            ServiceStatus::Running => (cx.theme().success, ""),
            ServiceStatus::Starting => (cx.theme().warning, "Starting"),
            ServiceStatus::Stopping => (cx.theme().warning, "Stopping"),
            ServiceStatus::Failed(_) => (cx.theme().danger, "Failed"),
            ServiceStatus::Idle => (cx.theme().muted_foreground, "Idle"),
        };
        let port = DaoSettings::global(cx).http_port.unwrap_or(8080);
        let mode_label = match self.current_mode {
            NetworkMode::Proxy => "Proxy HTTP/HTTPS",
            NetworkMode::Pcap => "PCAP Capture",
            NetworkMode::Vpn => "VPN Tunnel",
        };
        let has_search = !self.search_text.is_empty();
        let search_focus = self.search_focus_handle.clone();

        h_flex()
            .h(px(44.))
            .items_center()
            .gap_2()
            .px_3()
            .py_1()
            .border_b_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().background)
            .child(
                {
                    let mut status_group = h_flex()
                        .items_center()
                        .gap_2()
                        .px_2()
                        .py(px(4.))
                        .rounded(cx.theme().radius)
                        .bg(cx.theme().secondary)
                        .child(div().size(px(7.)).rounded_full().bg(dot_color))
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .child(SharedString::from(mode_label)),
                        );
                    if !status_suffix.is_empty() {
                        status_group = status_group.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(SharedString::from(status_suffix)),
                        );
                    }
                    status_group.child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(SharedString::from(format!(":{}", port))),
                    )
                },
            )
            .child(
                Button::new("toolbar-start")
                    .small()
                    .child(if self.is_running { "Restart" } else { "Start" })
                    .on_click(cx.listener(Self::on_start))
                    .into_any_element(),
            )
            .child(
                Button::new("toolbar-stop")
                    .small()
                    .child("Pause")
                    .on_click(cx.listener(Self::on_stop))
                    .into_any_element(),
            )
            .child(
                Button::new("toolbar-clear")
                    .small()
                    .child("Clear")
                    .on_click(cx.listener(Self::on_clear)),
            )
            .child(div().w(px(8.)))
            .child(self.render_mode_pills(cx))
            .child(div().flex_1())
            .child(
                Button::new("theme-toggle")
                    .small()
                    .child(if cx.theme().is_dark() { "☀" } else { "🌙" })
                    .on_click(cx.listener(|_this, _: &ClickEvent, _window: &mut Window, cx| {
                        let mode = if cx.theme().is_dark() {
                            ThemeMode::Light
                        } else {
                            ThemeMode::Dark
                        };
                        gpui_component::Theme::change(mode, None, cx);
                    })),
            )
            .child(
                h_flex()
                    .w(px(220.))
                    .h(px(28.))
                    .px_2()
                    .items_center()
                    .gap_1()
                    .bg(cx.theme().muted)
                    .border_1()
                    .border_color(cx.theme().border)
                    .rounded(cx.theme().radius)
                    .track_focus(&search_focus)
                    .on_key_down(cx.listener(Self::on_search_key_down))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("🔍"),
                    )
                    .child(if has_search {
                        div()
                            .flex_1()
                            .text_xs()
                            .text_color(cx.theme().foreground)
                            .child(SharedString::from(self.search_text.clone()))
                            .into_any_element()
                    } else {
                        div()
                            .flex_1()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Search...")
                            .into_any_element()
                    })
                    .child(if has_search {
                        Button::new("search-clear")
                            .small()
                            .child("✕")
                            .on_click(cx.listener(Self::on_clear_search))
                            .into_any_element()
                    } else {
                        div().into_any_element()
                    }),
            )
    }
}

impl ToolBar {
    fn render_mode_pills(&self, cx: &Context<Self>) -> impl IntoElement {
        let modes = [
            (NetworkMode::Proxy, "Proxy"),
            (NetworkMode::Pcap, "PCAP"),
            (NetworkMode::Vpn, "VPN"),
        ];
        h_flex()
            .gap_0()
            .bg(cx.theme().muted)
            .rounded(cx.theme().radius)
            .border_1()
            .border_color(cx.theme().border)
            .children(modes.iter().map(|&(mode, label)| {
                let is_active = self.current_mode == mode;
                if is_active {
                    div()
                        .px_2()
                        .py(px(3.))
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .rounded(cx.theme().radius)
                        .bg(cx.theme().background)
                        .text_color(cx.theme().foreground)
                        .cursor_pointer()
                        .child(SharedString::from(label))
                        .into_any_element()
                } else {
                    Button::new("mode-pill")
                        .small()
                        .child(label)
                        .on_click(cx.listener(move |this, _: &ClickEvent, _: &mut Window, cx| {
                            this.on_mode_select(mode, cx);
                        }))
                        .into_any_element()
                }
            }))
    }
}
