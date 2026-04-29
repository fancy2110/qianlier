use gpui::{
    div, px, App, AppContext as _, Context, Entity, FocusHandle, Focusable, IntoElement,
    ParentElement, Render, Styled, Subscription, Window,
};
use gpui_component::{h_flex, ActiveTheme as _};
use settings::DaoSettings;

use crate::{
    model::session_store::SessionStore,
    service::{proxy::ProxyService, Service, NETWORK_MODE_PROXY},
};

pub const STATUS_BAR_HEIGHT: gpui::Pixels = px(28.);

pub struct StatusBar {
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl StatusBar {
    pub(crate) fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store_sub = cx.observe_global::<SessionStore>(|_this: &mut StatusBar, cx| {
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
        let session_count = SessionStore::global(cx).len();
        let is_running = ProxyService::global(cx).is_running() || Service::global(cx).is_active;
        let mode = DaoSettings::global(cx).network_mode.clone();

        let count_str = if session_count == 0 {
            "No sessions".to_string()
        } else if session_count == 1 {
            "1 session".to_string()
        } else {
            format!("{} sessions", session_count)
        };

        let (mode_label, status_text) = match mode.as_str() {
            NETWORK_MODE_PROXY => {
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
                            .text_color(cx.theme().foreground)
                            .child(count_str),
                    ),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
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
