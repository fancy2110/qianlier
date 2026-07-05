use gpui::{
    div, px, ClickEvent, Context, EventEmitter, FocusHandle, FontWeight, IntoElement,
    ParentElement, Render, SharedString, Styled, Subscription, Window,
};
use gpui_component::{
    button::{Button, ButtonVariants as _},
    h_flex, ActiveTheme as _, Sizable,
};
use settings::DaoSettings;

use crate::{
    model::traffic::TrafficStore,
    service::{NetworkMode, Service, ServiceStatus},
    ui::feedback,
};

#[derive(Debug, Clone)]
pub enum ToolBarEvent {
    Start,
    Stop,
    ModeChanged(NetworkMode),
}

pub struct ToolBar {
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ToolBarEvent> for ToolBar {}

impl ToolBar {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let dao_sub = cx.observe_global::<DaoSettings>(|_: &mut ToolBar, cx| {
            cx.notify();
        });
        let store_sub = cx.observe_global::<TrafficStore>(|_: &mut ToolBar, cx| {
            cx.notify();
        });

        Self {
            focus_handle: cx.focus_handle(),
            _subscriptions: vec![dao_sub, store_sub],
        }
    }

    fn on_start(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        Service::connect(cx);
        let status = Service::global(cx).status().clone();
        match status {
            ServiceStatus::Running => {
                TrafficStore::global_mut(cx).running = true;
                feedback::success(window, cx, "Capture started");
            }
            ServiceStatus::Failed(msg) => {
                feedback::error(window, cx, SharedString::from(format!("Start failed: {}", msg)));
            }
            _ => {}
        }
        cx.emit(ToolBarEvent::Start);
        cx.notify();
    }

    fn on_stop(&mut self, _: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        Service::disconnect(cx);
        TrafficStore::global_mut(cx).running = false;
        feedback::success(window, cx, "Capture stopped");
        cx.emit(ToolBarEvent::Stop);
        cx.notify();
    }

    fn on_mode_select(&mut self, mode: NetworkMode, cx: &mut Context<Self>) {
        DaoSettings::global_mut(cx).network_mode = mode;
        TrafficStore::global_mut(cx).set_mode(mode);
        cx.emit(ToolBarEvent::ModeChanged(mode));
        cx.notify();
    }
}

impl Render for ToolBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let store = TrafficStore::global(cx);
        let running = store.running;
        let mode = store.mode;

        h_flex()
            .h(px(46.))
            .items_center()
            .gap_2()
            .px_3()
            .border_b_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().background)
            .child(self.render_mode_pills(mode, cx))
            .child(div().flex_1())
            // ── Merged Start/Stop button ──
            .child({
                let btn = Button::new("toolbar-start-stop").small();
                if running {
                    btn.warning()
                        .child("⏸ Pause")
                        .on_click(cx.listener(Self::on_stop))
                        .into_any_element()
                } else {
                    btn.success()
                        .child("▶ Start")
                        .on_click(cx.listener(Self::on_start))
                        .into_any_element()
                }
            })
    }
}

impl ToolBar {
    fn render_mode_pills(&self, current_mode: NetworkMode, cx: &Context<Self>) -> impl IntoElement {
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
                let is_active = current_mode == mode;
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
                    let id = SharedString::from(format!("mode-pill-{}", mode.label().to_lowercase()));
                    Button::new(id)
                        .small()
                        .child(label)
                        .on_click(
                            cx.listener(move |this, _: &ClickEvent, _: &mut Window, cx| {
                                this.on_mode_select(mode, cx);
                            }),
                        )
                        .into_any_element()
                }
            }))
    }
}
