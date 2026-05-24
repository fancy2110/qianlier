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

pub(super) struct ResponseTab {
    focus_handle: FocusHandle,
    viewer: Option<ContentViewer>,
    mode: ViewerMode,
    webview: Option<Entity<gpui_component::webview::WebView>>,
}

impl ResponseTab {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            viewer: None,
            mode: ViewerMode::Auto,
            webview: None,
        }
    }

    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }

    pub fn set_record(&mut self, record: Rc<TrafficRecord>) {
        self.viewer = None;
        self.webview = None;
        if let Some(r) = record.as_proxy() {
            if let Some(resp) = &r.response {
                if let Some(body) = &resp.body {
                    self.viewer = Some(ContentViewer::new(
                        &body_to_bytes(&body.content),
                        resp.content_type.as_deref(),
                    ));
                }
            }
        }
    }

    fn set_viewer_mode(&mut self, mode: ViewerMode, cx: &mut Context<Self>) {
        self.mode = mode;
        cx.notify();
    }

    fn render_mode_buttons(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let current = self.mode.clone();
        h_flex()
            .gap_1()
            .children(["Auto", "Raw", "Hex"].iter().map(move |label| {
                let mode = match *label {
                    "Auto" => ViewerMode::Auto,
                    "Raw" => ViewerMode::Raw,
                    _ => ViewerMode::Hex,
                };
                let is_active = current == mode;
                let mut btn = Button::new(SharedString::from(format!("resp-mode-btn-{}", label)));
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
                render_formatted_content(
                    formatted,
                    ElementId::Name(SharedString::from("response_content")),
                    cx,
                )
            }
            None => render_formatted_content(
                FormattedContent::Empty,
                ElementId::Name(SharedString::from("response_content")),
                cx,
            ),
        }
    }

    fn ensure_html_webview(
        &mut self,
        html: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Entity<gpui_component::webview::WebView> {
        if let Some(existing) = &self.webview {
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
        self.webview = Some(entity.clone());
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

impl Focusable for ResponseTab {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for ResponseTab {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let label = Self::type_label(&self.viewer);
        let mode = self.mode.clone();

        let html = match &self.viewer {
            Some(v)
                if matches!(v.auto_detected(), ContentType::Html)
                    && mode == ViewerMode::Auto =>
            {
                match v.formatted() {
                    FormattedContent::Html { raw, .. } => Some(raw.clone()),
                    _ => None,
                }
            }
            _ => None,
        };

        let wv: Option<AnyView> = match html {
            Some(html) => Some(self.ensure_html_webview(&html, _window, cx).into()),
            None => None,
        };

        v_flex()
            .id("response_tab_content")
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
                            .child(format!("Response Body: {}", label)),
                    )
                    .child(self.render_mode_buttons(cx)),
            )
            .child(if let Some(wv) = wv {
                div().flex_1().min_h(px(100.)).child(wv)
            } else {
                div()
                    .flex_1()
                    .min_h(px(100.))
                    .child(self.render_content_area(&self.viewer, &mode, cx))
            })
    }
}
