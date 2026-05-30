use std::rc::Rc;

use gpui::{
    self, div, prelude::FluentBuilder as _, px, App, AppContext, Context, Entity, FocusHandle,
    Focusable, FontWeight, Hsla, IntoElement, ParentElement, Render, SharedString, Styled, Window,
};
use gpui_component::{h_flex, v_flex, ActiveTheme as _};

use crate::model::traffic::TrafficRecord;

pub(super) struct SslPanel {
    focus_handle: FocusHandle,
    record: Option<Rc<TrafficRecord>>,
}

impl SslPanel {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            record: None,
        }
    }
    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }
    pub fn set_record(&mut self, record: Rc<TrafficRecord>) {
        self.record = Some(record);
    }
}

impl Focusable for SslPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

fn label(text: &str, cx: &Context<SslPanel>) -> impl IntoElement {
    let t = SharedString::from(text.to_owned());
    div()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(cx.theme().muted_foreground)
        .w(px(120.))
        .child(t)
}

fn row(label_text: &str, content: impl IntoElement, cx: &Context<SslPanel>) -> impl IntoElement {
    h_flex()
        .gap_2()
        .items_center()
        .child(label(label_text, cx))
        .child(content)
}

fn section_header(title: &str, cx: &Context<SslPanel>) -> impl IntoElement {
    let t = SharedString::from(title.to_owned());
    div()
        .text_sm()
        .font_weight(FontWeight::BOLD)
        .text_color(cx.theme().foreground)
        .child(t)
}

impl Render for SslPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let record = self.record.as_ref().and_then(|r| r.as_proxy());

        let tls_enabled = record.map(|r| r.metadata.tls_enabled).unwrap_or(false);
        let tls_version = record
            .and_then(|r| r.metadata.tls_version.clone())
            .unwrap_or_else(|| "—".to_string());
        let cipher_suite = record
            .and_then(|r| r.metadata.cipher_suite.clone())
            .unwrap_or_else(|| "—".to_string());
        let server_addr = record
            .map(|r| r.metadata.server_addr.clone())
            .unwrap_or_else(|| "—".to_string());
        let client_addr = record
            .map(|r| r.metadata.client_addr.clone())
            .unwrap_or_else(|| "—".to_string());
        let http_version = record
            .map(|r| r.metadata.http_version.clone())
            .unwrap_or_else(|| "—".to_string());

        let status_color = if tls_enabled {
            cx.theme().success
        } else {
            cx.theme().muted_foreground
        };
        let status_badge = if tls_enabled {
            "TLS Encrypted"
        } else {
            "No TLS / Plain HTTP"
        };
        let status_desc = if tls_enabled {
            "Connection is encrypted using TLS. Data exchanged between client and server is protected."
        } else {
            "Connection is not encrypted. Data is transmitted in plain text and may be intercepted."
        };

        let cert_desc = if tls_enabled {
            format!("TLS {} • {}", tls_version, cipher_suite)
        } else {
            "Certificate details are available when TLS is enabled and the HTTPS MITM proxy captures the handshake.".to_string()
        };

        v_flex()
            .p_4()
            .size_full()
            .gap_6()
            .child(section_header("Connection Security", cx))
            .child(
                h_flex()
                    .items_center()
                    .gap_3()
                    .px_4()
                    .py_3()
                    .rounded(cx.theme().radius)
                    .bg(cx.theme().secondary)
                    .child(div().w(px(8.)).h(px(8.)).rounded_full().bg(status_color))
                    .child(
                        v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(status_color)
                                    .child(SharedString::from(status_badge)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(SharedString::from(status_desc)),
                            ),
                    ),
            )
            .child(section_header("TLS Details", cx))
            .child(
                v_flex()
                    .gap_3()
                    .child(row(
                        "TLS Version",
                        div()
                            .text_sm()
                            .child(SharedString::from(tls_version.clone())),
                        cx,
                    ))
                    .child(row(
                        "Cipher Suite",
                        div()
                            .text_sm()
                            .font_family("monospace")
                            .child(SharedString::from(cipher_suite.clone())),
                        cx,
                    ))
                    .child(row(
                        "HTTP Version",
                        div()
                            .text_sm()
                            .child(SharedString::from(http_version.clone())),
                        cx,
                    ))
                    .child(row(
                        "Server Address",
                        div()
                            .text_xs()
                            .font_family("monospace")
                            .child(SharedString::from(server_addr.clone())),
                        cx,
                    ))
                    .child(row(
                        "Client Address",
                        div()
                            .text_xs()
                            .font_family("monospace")
                            .child(SharedString::from(client_addr.clone())),
                        cx,
                    )),
            )
            .child(section_header("Certificate", cx))
            .child(
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .p_4()
                    .rounded(cx.theme().radius)
                    .bg(cx.theme().secondary)
                    .child(SharedString::from(cert_desc)),
            )
    }
}
