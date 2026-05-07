use std::rc::Rc;

use crate::model::traffic::TrafficRecord;
use gpui::{
    self, div, prelude::FluentBuilder as _, px, App, AppContext, Context, Entity, FocusHandle,
    Focusable, FontWeight, Hsla, IntoElement, ParentElement, Render, SharedString, Styled, Window,
};
use gpui_component::{h_flex, v_flex, ActiveTheme as _};

pub(super) struct OverviewPanel {
    focus_handle: FocusHandle,
    record: Option<Rc<TrafficRecord>>,
}

impl OverviewPanel {
    fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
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

impl Focusable for OverviewPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for OverviewPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let record = self.record.as_ref().and_then(|r| r.as_proxy());

        let method = record.map(|r| r.request.method.clone()).unwrap_or_default();
        let path = record
            .map(|r| SharedString::from(r.request.path.clone()))
            .unwrap_or_default();
        let host = record
            .and_then(|r| r.request.host.clone())
            .unwrap_or_default();
        let protocol = record
            .map(|r| SharedString::from(r.metadata.http_version.clone()))
            .unwrap_or_default();
        let code = record.and_then(|r| r.response.as_ref().map(|rsp| rsp.status_code));
        let st = record
            .and_then(|r| {
                r.response
                    .as_ref()
                    .map(|rsp| SharedString::from(rsp.status_text.clone()))
            })
            .unwrap_or_default();
        let dur = SharedString::from(
            record
                .and_then(|r| r.timing.total_duration_ms)
                .map(|d| format!("{}ms", d))
                .unwrap_or_else(|| "—".to_string()),
        );
        let tls = SharedString::from(
            record
                .map(|r| {
                    if r.metadata.tls_enabled {
                        r.metadata
                            .tls_version
                            .clone()
                            .unwrap_or_else(|| "TLS".into())
                    } else {
                        "No".into()
                    }
                })
                .unwrap_or_else(|| "No".into()),
        );
        let client = record
            .map(|r| SharedString::from(r.metadata.client_addr.clone()))
            .unwrap_or_default();
        let server_addr = record
            .map(|r| SharedString::from(r.metadata.server_addr.clone()))
            .unwrap_or_default();
        let notes = SharedString::from(
            record
                .and_then(|r| r.metadata.notes.clone())
                .unwrap_or_else(|| "—".to_string()),
        );

        let has_failure = code.map(|c| c >= 400).unwrap_or(false);
        let connection_ok = self.record.is_some();

        let sc = code.unwrap_or(0);
        let status_str = SharedString::from(if sc > 0 {
            format!("{} {}", sc, st)
        } else {
            "—".to_string()
        });

        let mut items: Vec<gpui::AnyElement> = Vec::new();

        items.push(
            row(
                "Method",
                div()
                    .px_2()
                    .text_sm()
                    .font_weight(FontWeight::BOLD)
                    .text_color(method_color(&method, cx))
                    .child(SharedString::from(method)),
                cx,
            )
            .into_any_element(),
        );
        items.push(
            row(
                "Status",
                div()
                    .px_2()
                    .text_sm()
                    .font_weight(FontWeight::BOLD)
                    .text_color(status_color(sc, cx))
                    .child(status_str),
                cx,
            )
            .into_any_element(),
        );
        items.push(
            row(
                "Version",
                div()
                    .text_sm()
                    .text_color(cx.theme().foreground)
                    .child(protocol),
                cx,
            )
            .into_any_element(),
        );
        items.push(
            row("Host", div().text_sm().child(SharedString::from(host)), cx).into_any_element(),
        );
        items.push(row("Duration", div().text_sm().child(dur), cx).into_any_element());
        items.push(
            row(
                "Path",
                div().text_xs().font_family("monospace").child(path),
                cx,
            )
            .into_any_element(),
        );
        items.push(row("TLS", div().text_sm().child(tls), cx).into_any_element());
        items.push(row("Client", div().text_sm().child(client), cx).into_any_element());

        if record.is_some() {
            let failure = SharedString::from(if sc >= 400 {
                format!("HTTP {} {}", sc, st)
            } else {
                "—".to_string()
            });
            items.push(row("Failure", div().text_sm().child(failure), cx).into_any_element());
            items.push(
                row("Remote Addr", div().text_sm().child(server_addr), cx).into_any_element(),
            );
            items.push(row("Notes", div().text_sm().child(notes), cx).into_any_element());
        }

        v_flex()
            .p_4()
            .size_full()
            .gap_4()
            .child(render_connection_bar(connection_ok, has_failure, cx))
            .child(v_flex().gap_3().children(items))
    }
}

fn method_color(method: &str, cx: &Context<OverviewPanel>) -> Hsla {
    match method.to_uppercase().as_str() {
        "GET" => cx.theme().info,
        "POST" => cx.theme().success,
        "DELETE" => cx.theme().danger,
        "PUT" | "PATCH" => cx.theme().warning,
        "CONNECT" => cx.theme().danger_active,
        _ => cx.theme().muted_foreground,
    }
}

fn status_color(code: u16, cx: &Context<OverviewPanel>) -> Hsla {
    match code {
        200..=299 => cx.theme().success,
        300..=399 => cx.theme().info,
        400..=499 => cx.theme().warning,
        _ => cx.theme().danger,
    }
}

fn render_connection_bar(
    ok: bool,
    has_failure: bool,
    cx: &Context<OverviewPanel>,
) -> impl IntoElement {
    let (label, bg, fg) = if has_failure {
        (
            "Connection Failed",
            cx.theme().danger,
            cx.theme().danger_foreground,
        )
    } else if ok {
        (
            "Connection Established",
            cx.theme().success,
            cx.theme().success,
        )
    } else {
        (
            "No Connection",
            cx.theme().muted_foreground,
            cx.theme().muted_foreground,
        )
    };
    h_flex()
        .items_center()
        .gap_2()
        .px_3()
        .py_2()
        .rounded(cx.theme().radius)
        .bg(bg)
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(fg)
                .child(SharedString::from(label)),
        )
}

fn label(text: &str, cx: &Context<OverviewPanel>) -> impl IntoElement {
    let t = SharedString::from(text.to_owned());
    div()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(cx.theme().muted_foreground)
        .w(px(100.))
        .child(t)
}

fn row(
    label_text: &str,
    content: impl IntoElement,
    cx: &Context<OverviewPanel>,
) -> impl IntoElement {
    h_flex()
        .gap_2()
        .items_center()
        .child(label(label_text, cx))
        .child(content)
}
