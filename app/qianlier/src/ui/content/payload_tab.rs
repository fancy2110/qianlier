use std::rc::Rc;

use crate::model::traffic::TrafficRecord;
use gpui::*;
use gpui::{div, px, App, AppContext, ClickEvent, Context, Entity, FocusHandle, Focusable};
use gpui_component::{
    button::{Button, ButtonVariants as _},
    h_flex, v_flex, ActiveTheme as _,
};

use super::content_viewer::{
    render_formatted_content, ContentType, ContentViewer, FormattedContent,
};

#[derive(Debug, Clone, PartialEq)]
enum ViewerMode {
    Auto,
    Raw,
    Hex,
}

pub struct PayloadPanel {
    focus_handle: FocusHandle,
    record: Option<Rc<TrafficRecord>>,
    request_viewer: Option<ContentViewer>,
    response_viewer: Option<ContentViewer>,
    response_viewer_mode: ViewerMode,
    request_webview: Option<Entity<gpui_component::webview::WebView>>,
    response_webview: Option<Entity<gpui_component::webview::WebView>>,
}

impl PayloadPanel {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            record: None,
            request_viewer: None,
            response_viewer: None,
            response_viewer_mode: ViewerMode::Auto,
            request_webview: None,
            response_webview: None,
        }
    }

    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }

    pub fn set_record(&mut self, record: Rc<TrafficRecord>) {
        self.record = Some(record);
        self.rebuild_viewers();
    }

    fn rebuild_viewers(&mut self) {
        self.request_viewer = None;
        self.response_viewer = None;
        self.request_webview = None;
        self.response_webview = None;
        if let Some(record) = &self.record {
            if let Some(r) = record.as_proxy() {
                if let Some(body) = &r.request.body {
                    self.request_viewer = Some(ContentViewer::new(
                        &body_to_bytes(&body.content),
                        r.request.content_type.as_deref(),
                    ));
                }
                if let Some(resp) = &r.response {
                    if let Some(body) = &resp.body {
                        self.response_viewer = Some(ContentViewer::new(
                            &body_to_bytes(&body.content),
                            resp.content_type.as_deref(),
                        ));
                    }
                }
            }
        }
    }

    fn set_viewer_mode(&mut self, mode: ViewerMode, cx: &mut Context<Self>) {
        self.response_viewer_mode = mode;
        cx.notify();
    }

    fn render_mode_buttons(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.response_viewer_mode.clone();
        h_flex()
            .gap_1()
            .children(["Auto", "Raw", "Hex"].iter().map(move |label| {
                let mode = match *label {
                    "Auto" => ViewerMode::Auto,
                    "Raw" => ViewerMode::Raw,
                    _ => ViewerMode::Hex,
                };
                let is_active = current == mode;
                let mut btn = Button::new(SharedString::from(format!("mode-btn-{}", label)));
                btn = btn.ghost().compact();
                if is_active {
                    btn = btn.primary();
                }
                btn.on_click(cx.listener({
                    let mode = mode.clone();
                    move |this, _: &ClickEvent, _window, cx| {
                        this.set_viewer_mode(mode.clone(), cx);
                    }
                }))
                .child(SharedString::from(*label))
            }))
    }

    fn render_content_area(
        &self,
        viewer: &Option<ContentViewer>,
        mode: &ViewerMode,
        _fallback: &str,
        el_id: &'static str,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        match viewer {
            Some(viewer) => {
                let formatted = match mode {
                    ViewerMode::Auto => viewer.formatted().clone(),
                    ViewerMode::Raw => {
                        if let FormattedContent::Json { original, .. } = viewer.formatted() {
                            FormattedContent::Text {
                                content: original.clone(),
                            }
                        } else {
                            viewer.formatted().clone()
                        }
                    }
                    ViewerMode::Hex => {
                        let raw = raw_bytes_from_formatted(viewer.formatted());
                        FormattedContent::Hex {
                            dump: hex_dump(&raw),
                            size: viewer.size(),
                        }
                    }
                };
                render_formatted_content(formatted, ElementId::Name(SharedString::from(el_id)), cx)
            }
            None => render_formatted_content(
                FormattedContent::Empty,
                ElementId::Name(SharedString::from(el_id)),
                cx,
            ),
        }
    }

    fn ensure_html_webview(
        &mut self,
        html: &str,
        is_response: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<gpui_component::webview::WebView> {
        let slot = if is_response {
            &mut self.response_webview
        } else {
            &mut self.request_webview
        };
        if let Some(existing) = slot {
            return existing.clone();
        }
        let wry_webview = gpui_component::wry::WebViewBuilder::new()
            .with_html(html)
            .with_javascript_disabled()
            .with_navigation_handler(|_url| false)
            .build_as_child(window)
            .expect("failed to build wry WebView");
        let entity = cx.new(|webview_cx| {
            gpui_component::webview::WebView::new(wry_webview, window, webview_cx)
        });
        *slot = Some(entity.clone());
        entity
    }

    fn type_label(viewer: &Option<ContentViewer>) -> SharedString {
        match viewer {
            Some(v) => {
                let ct = match v.auto_detected() {
                    super::content_viewer::ContentType::Json => "JSON",
                    super::content_viewer::ContentType::Html => "HTML",
                    super::content_viewer::ContentType::Xml => "XML",
                    super::content_viewer::ContentType::Text => "Text",
                    super::content_viewer::ContentType::Javascript => "JavaScript",
                    super::content_viewer::ContentType::Css => "CSS",
                    super::content_viewer::ContentType::Image(t) => match t {
                        super::content_viewer::ImageType::Png => "PNG Image",
                        super::content_viewer::ImageType::Jpeg => "JPEG Image",
                        super::content_viewer::ImageType::Gif => "GIF Image",
                        super::content_viewer::ImageType::Svg => "SVG Image",
                        super::content_viewer::ImageType::Webp => "WebP Image",
                        super::content_viewer::ImageType::Ico => "ICO Image",
                    },
                    super::content_viewer::ContentType::Pdf => "PDF",
                    super::content_viewer::ContentType::Binary => "Binary",
                };
                format!("{} ({} bytes)", ct, v.size()).into()
            }
            None => "Empty".into(),
        }
    }
}

fn body_to_bytes(content: &proxy::BodyContent) -> Vec<u8> {
    match content {
        proxy::BodyContent::Text(t) => t.as_bytes().to_vec(),
        proxy::BodyContent::Base64(s) => {
            use base64::{engine::general_purpose::STANDARD, Engine};
            STANDARD.decode(s).unwrap_or_default()
        }
        proxy::BodyContent::Binary(b) => b.clone(),
        proxy::BodyContent::Empty => vec![],
    }
}

fn raw_bytes_from_formatted(formatted: &FormattedContent) -> Vec<u8> {
    match formatted {
        FormattedContent::Json { original, .. } => original.as_bytes().to_vec(),
        FormattedContent::Html { raw, .. } => raw.as_bytes().to_vec(),
        FormattedContent::Text { content } => content.as_bytes().to_vec(),
        FormattedContent::Xml { formatted: f } => f.as_bytes().to_vec(),
        FormattedContent::Javascript { content } => content.as_bytes().to_vec(),
        FormattedContent::Css { content } => content.as_bytes().to_vec(),
        _ => vec![],
    }
}

fn hex_dump(bytes: &[u8]) -> String {
    let mut result = String::new();
    let len = bytes.len();
    let limit = len.min(4096);
    for i in (0..limit).step_by(16) {
        let end = (i + 16).min(limit);
        let chunk = &bytes[i..end];
        result.push_str(&format!("{:08x}  ", i));
        for j in 0..16 {
            if i + j < end {
                result.push_str(&format!("{:02x} ", chunk[j]));
            } else {
                result.push_str("   ");
            }
            if j == 7 {
                result.push(' ');
            }
        }
        result.push_str(" |");
        for &byte in chunk {
            result.push(if byte.is_ascii_graphic() || byte == b' ' {
                byte as char
            } else {
                '.'
            });
        }
        result.push_str("|\n");
    }
    if limit < len {
        result.push_str(&format!("\n... and {} more bytes", len - limit));
    }
    result
}

impl Focusable for PayloadPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for PayloadPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let request_label = Self::type_label(&self.request_viewer);
        let response_label = Self::type_label(&self.response_viewer);
        let resp_mode = self.response_viewer_mode.clone();

        let request_html = match &self.request_viewer {
            Some(v) if matches!(v.auto_detected(), ContentType::Html) => match v.formatted() {
                FormattedContent::Html { raw, .. } => Some(raw.clone()),
                _ => None,
            },
            _ => None,
        };

        let response_html = match &self.response_viewer {
            Some(v)
                if matches!(v.auto_detected(), ContentType::Html)
                    && resp_mode == ViewerMode::Auto =>
            {
                match v.formatted() {
                    FormattedContent::Html { raw, .. } => Some(raw.clone()),
                    _ => None,
                }
            }
            _ => None,
        };

        let req_wv: Option<AnyView> = match request_html {
            Some(html) => Some(self.ensure_html_webview(&html, false, _window, cx).into()),
            None => None,
        };

        let resp_wv: Option<AnyView> = match response_html {
            Some(html) => Some(self.ensure_html_webview(&html, true, _window, cx).into()),
            None => None,
        };

        v_flex()
            .id("payload_content")
            .size_full()
            .gap_0()
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .px_4()
                    .py_2()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!("Request: {}", request_label)),
                    ),
            )
            .child(if let Some(wv) = req_wv {
                div().flex_1().min_h(px(100.)).child(wv)
            } else {
                div()
                    .flex_1()
                    .min_h(px(100.))
                    .child(self.render_content_area(
                        &self.request_viewer,
                        &ViewerMode::Auto,
                        "No request data",
                        "request_content",
                        cx,
                    ))
            })
            .child(div().h(px(1.)).w_full().bg(cx.theme().border))
            .child(
                h_flex()
                    .justify_between()
                    .items_center()
                    .px_4()
                    .py_2()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!("Response: {}", response_label)),
                    )
                    .child(self.render_mode_buttons(cx)),
            )
            .child(if let Some(wv) = resp_wv {
                div().flex_1().min_h(px(100.)).child(wv)
            } else {
                div()
                    .flex_1()
                    .min_h(px(100.))
                    .child(self.render_content_area(
                        &self.response_viewer,
                        &resp_mode,
                        "No response data",
                        "response_content",
                        cx,
                    ))
            })
    }
}
