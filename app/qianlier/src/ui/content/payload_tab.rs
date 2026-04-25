use std::rc::Rc;

use gpui::*;
use gpui::{
    App, AppContext, Context, Entity, FocusHandle, Focusable, IntoElement, ParentElement, Render,
    Styled, Window,
};
use gpui_component::{v_flex, h_flex, ActiveTheme as _};

use crate::model::Session;

pub struct PayloadPanel {
    focus_handle: FocusHandle,
    session: Option<Rc<Session>>,
}

impl PayloadPanel {
    fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            session: None,
        }
    }

    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }

    pub fn set_session(&mut self, session: Rc<Session>) {
        self.session = Some(session);
    }

    fn render_request_body(&self, cx: &Context<Self>) -> impl IntoElement {
        let record = match &self.session {
            Some(s) => match s.as_ref() {
                Session::Traffic(r) => r,
                _ => return div().child("No request data available"),
            },
            None => return div().child("No session selected"),
        };

        let body_text = record
            .request
            .body
            .as_ref()
            .map(|b| body_str(&b.content))
            .unwrap_or_else(|| "—".to_string());

        let content_type = record
            .request
            .content_type
            .as_deref()
            .unwrap_or("unknown");

        v_flex().gap_2().child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(format!("Content-Type: {}", content_type)),
        ).child(
            div()
                .text_sm()
                .font_family("monospace")
                .p_2()
                .bg(cx.theme().secondary)
                .rounded(cx.theme().radius)
                .child(format_body(&body_text, content_type)),
        )
    }

    fn render_response_body(&self, cx: &Context<Self>) -> impl IntoElement {
        let record = match &self.session {
            Some(s) => match s.as_ref() {
                Session::Traffic(r) => r,
                _ => return div().child("No response data available"),
            },
            None => return div().child("No session selected"),
        };

        let response = match &record.response {
            Some(r) => r,
            None => return div().child("No response available"),
        };

        let body_text = response
            .body
            .as_ref()
            .map(|b| body_str(&b.content))
            .unwrap_or_else(|| "—".to_string());

        let content_type = response
            .content_type
            .as_deref()
            .unwrap_or("unknown");

        let status = format!("{} {}", response.status_code, response.status_text);

        v_flex().gap_2().child(
            h_flex().gap_3().items_center().child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::BOLD)
                    .child("Response"),
            ).child(
                div()
                    .text_xs()
                    .px_2()
                    .py(px(2.))
                    .rounded(cx.theme().radius)
                    .bg(if response.status_code < 400 { cx.theme().info } else { cx.theme().danger })
                    .text_color(cx.theme().background)
                    .child(status),
            ).child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(format!("Type: {}", content_type)),
            ),
        ).child(
            div()
                .text_sm()
                .font_family("monospace")
                .p_2()
                .bg(cx.theme().secondary)
                .rounded(cx.theme().radius)
                .child(format_body(&body_text, content_type)),
        )
    }
}

fn body_str(content: &proxy::BodyContent) -> String {
    match content {
        proxy::BodyContent::Text(t) => t.clone(),
        proxy::BodyContent::Base64(b) => format!("[Base64: {} bytes]", b.len()),
        proxy::BodyContent::Binary(b) => format!("[Binary: {} bytes]", b.len()),
        proxy::BodyContent::Empty => "[Empty]".to_string(),
    }
}

fn format_body(text: &str, content_type: &str) -> String {
    if content_type.contains("json") {
        match serde_json::from_str::<serde_json::Value>(text) {
            Ok(v) => serde_json::to_string_pretty(&v).unwrap_or_else(|_| text.to_string()),
            Err(_) => text.to_string(),
        }
    } else if content_type.contains("html") {
        format!("[HTML {} bytes]\n\n{}", text.len(), text)
    } else if content_type.contains("javascript") || content_type.contains("css") {
        text.to_string()
    } else {
        text.to_string()
    }
}

impl Focusable for PayloadPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for PayloadPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex()
            .id("payload_content")
            .p_4()
            .size_full()
            .gap_4()
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::BOLD)
                    .child("Request Body"),
            )
            .child(self.render_request_body(cx))
            .child(
                div().h(px(1.)).w_full().bg(cx.theme().border),
            )
            .child(self.render_response_body(cx))
    }
}
