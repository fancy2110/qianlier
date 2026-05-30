use gpui::{
    div, px, App, AppContext as _, Context, Entity, FocusHandle, Focusable, FontWeight,
    IntoElement, ParentElement, Render, SharedString, Styled, Subscription, Window,
};
use gpui_component::{h_flex, ActiveTheme as _};
use proxy::metrics;
use settings::DaoSettings;

use crate::{
    model::traffic::TrafficStore,
    service::{Service, ServiceStatus},
};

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
        let service = Service::global(cx);
        let service_status = service.status().clone();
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

        let status_color = match service_status {
            ServiceStatus::Running => cx.theme().success,
            ServiceStatus::Starting | ServiceStatus::Stopping => cx.theme().warning,
            ServiceStatus::Failed(_) => cx.theme().danger,
            ServiceStatus::Idle => cx.theme().muted_foreground,
        };

        let status_text = match service_status {
            ServiceStatus::Running => "Running",
            ServiceStatus::Starting => "Starting",
            ServiceStatus::Stopping => "Stopping",
            ServiceStatus::Failed(_) => "Error",
            ServiceStatus::Idle => "Idle",
        };

        let dropped = service.dropped_events_count();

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
                            .child(SharedString::from(status_text.to_owned())),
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
            .child(
                h_flex().gap_2().items_center()
                    .children(if dropped > 0 { Some(
                        div()
                            .text_xs()
                            .text_color(cx.theme().warning)
                            .child(SharedString::from(format!("⚠ {} dropped", dropped)))
                    ) } else { None })
                    .children(if let Some(ref err) = service.last_error {
                        Some(
                            div()
                                .text_xs()
                                .text_color(cx.theme().danger)
                                .truncate()
                                .child(SharedString::from(err.clone()))
                        )
                    } else { None })
            )
    }
}
