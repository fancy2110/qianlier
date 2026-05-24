use gpui::{
    div, px, App, AppContext as _, Context, Entity, FocusHandle, Focusable, FontWeight,
    IntoElement, ParentElement, Render, SharedString, Styled, Subscription, Window,
};
use gpui_component::{h_flex, ActiveTheme as _};
use proxy::metrics;
use settings::DaoSettings;

use crate::{model::traffic::TrafficStore, service::Service};

pub const STATUS_BAR_HEIGHT: gpui::Pixels = px(28.);

pub struct StatusBar {
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl StatusBar {
    pub(crate) fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store_sub = cx.observe_global::<TrafficStore>(|_this: &mut StatusBar, cx| {
            cx.notify();
        });

        let dao_sub = cx.observe_global::<DaoSettings>(|_this: &mut StatusBar, cx| {
            cx.notify();
        });

        Self {
            focus_handle: cx.focus_handle(),
            _subscriptions: vec![store_sub, dao_sub],
        }
    }

    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }
}

impl Focusable for StatusBar {
    fn focus_handle(&self, _: &gpui::App) -> gpui::FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for StatusBar {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let record_count = TrafficStore::global(cx).len();
        let is_running = Service::global(cx).is_running() || Service::global(cx).is_active;
        let settings = DaoSettings::global(cx);
        let http_port = settings.http_port.unwrap_or(8080);

        let count_str = if record_count == 0 {
            "0 requests".to_string()
        } else if record_count == 1 {
            "1 request".to_string()
        } else {
            format!("{} requests", record_count)
        };

        let up = metrics::bytes_uploaded();
        let down = metrics::bytes_downloaded();
        let up_str = metrics::format_bytes(up);
        let down_str = metrics::format_bytes(down);
        let traffic_str = format!("↑ {} ↓ {}", up_str, down_str);

        let status_color = if is_running {
            cx.theme().success
        } else {
            cx.theme().muted_foreground
        };

        h_flex()
            .w_full()
            .h(STATUS_BAR_HEIGHT)
            .bg(cx.theme().sidebar_accent)
            .px_2()
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(div().w(px(8.)).h(px(8.)).rounded_full().bg(status_color))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(status_color)
                            .child(if is_running { "Running" } else { "Idle" }),
                    )
                    .child(div().text_xs().text_color(cx.theme().border).child("|"))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().info)
                            .child(SharedString::from(format!("Proxy :{}", http_port))),
                    )
                    .child(div().text_xs().text_color(cx.theme().border).child("|"))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().foreground)
                            .child(count_str),
                    )
                    .child(div().text_xs().text_color(cx.theme().border).child("|"))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().info)
                            .child(SharedString::from(traffic_str)),
                    ),
            )
    }
}
