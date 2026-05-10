use gpui::{
    div, px, App, AppContext as _, Context, Entity, FocusHandle, Focusable, FontWeight,
    IntoElement, ParentElement, Render, SharedString, Styled, Subscription, Window,
};
use gpui_component::{h_flex, ActiveTheme as _};
use proxy::metrics;
use settings::DaoSettings;

use crate::{
    model::traffic::TrafficStore,
    service::{NetworkMode, Service},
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
        let is_running = Service::global(cx).is_running() || Service::global(cx).is_active;
        let mode = DaoSettings::global(cx).network_mode;
        let settings = DaoSettings::global(cx);
        let http_port = settings.http_port.unwrap_or(8080);
        let throttle_on = settings.throttle_enabled;
        let bp_on = settings.breakpoints_enabled;
        let ssl_on = settings.ssl_proxying_enabled;

        let count_str = if record_count == 0 {
            "No records".to_string()
        } else if record_count == 1 {
            "1 record".to_string()
        } else {
            format!("{} records", record_count)
        };

        let (mode_label, status_text) = match mode {
            NetworkMode::Proxy => {
                if is_running {
                    ("Proxy", "Proxy Active")
                } else {
                    ("Proxy", "Proxy Idle")
                }
            }
            _ => {
                if is_running {
                    ("Pcap", "Pcap Recording")
                } else {
                    ("Pcap", "Pcap Idle")
                }
            }
        };

        let proxy_addr = format!("127.0.0.1:{}", http_port);
        let active_conns = metrics::active_connections();
        let conn_str = if active_conns == 1 {
            "1 conn".to_string()
        } else {
            format!("{} conns", active_conns)
        };
        let up = metrics::bytes_uploaded();
        let down = metrics::bytes_downloaded();
        let up_str = metrics::format_bytes(up);
        let down_str = metrics::format_bytes(down);
        let traffic_str = if up > 0 || down > 0 {
            format!("↑ {} ↓ {}", up_str, down_str)
        } else {
            "No traffic".to_string()
        };

        let mut badges = vec![];
        if throttle_on {
            badges.push(("🐢", "Throttle", cx.theme().warning));
        }
        if bp_on {
            badges.push(("⏸", "BP", cx.theme().warning));
        }
        if ssl_on {
            badges.push(("🔒", "SSL", cx.theme().success));
        }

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
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(mode_label),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("·"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(cx.theme().foreground)
                            .child(conn_str),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("·"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(cx.theme().info)
                            .child(SharedString::from(traffic_str)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("·"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(cx.theme().foreground)
                            .child(count_str),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("·"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_family("monospace")
                            .text_color(cx.theme().info)
                            .child(SharedString::from(proxy_addr.clone())),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .children(badges.iter().map(|(icon, _label, color)| {
                        div()
                            .text_xs()
                            .text_color(*color)
                            .child(SharedString::from(*icon))
                    }))
                    .child(div().w(px(8.)).h(px(8.)).rounded_full().bg(if is_running {
                        cx.theme().info
                    } else {
                        cx.theme().muted_foreground
                    }))
                    .child(
                        div()
                            .text_xs()
                            .text_color(if is_running {
                                cx.theme().info
                            } else {
                                cx.theme().muted_foreground
                            })
                            .child(status_text),
                    ),
            )
    }
}
