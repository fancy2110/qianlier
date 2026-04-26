use base64::{Engine, engine::general_purpose::STANDARD};
use gpui::*;
use gpui::{Context, ElementId, IntoElement, div, img, px};
use gpui_component::{ActiveTheme as _, v_flex};

// ── Content Type Detection ──

#[derive(Debug, Clone, PartialEq)]
pub enum ContentType {
    Json,
    Html,
    Xml,
    Text,
    Javascript,
    Css,
    Image(ImageType),
    Pdf,
    Binary,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ImageType {
    Png,
    Jpeg,
    Gif,
    Svg,
    Webp,
    Ico,
}

// ── Formatted Content ──

#[derive(Debug, Clone)]
pub enum FormattedContent {
    Json {
        formatted: String,
        original: String,
    },
    Html {
        escaped: String,
        size: usize,
    },
    Text {
        content: String,
    },
    Xml {
        formatted: String,
    },
    Javascript {
        content: String,
    },
    Css {
        content: String,
    },
    Image {
        source: SharedUri,
        image_type: ImageType,
        size: usize,
    },
    Hex {
        dump: String,
        size: usize,
    },
    Binary {
        size: usize,
    },
    Empty,
}

// ── ContentViewer ──

#[derive(Debug, Clone)]
pub struct ContentViewer {
    formatted: FormattedContent,
    auto_detected: ContentType,
}

impl ContentViewer {
    pub fn new(content: &[u8], content_type: Option<&str>) -> Self {
        let auto_detected = detect_content_type(content, content_type);
        let formatted = format_content(content, &auto_detected);
        Self {
            formatted,
            auto_detected,
        }
    }

    pub fn auto_detected(&self) -> &ContentType {
        &self.auto_detected
    }
    pub fn formatted(&self) -> &FormattedContent {
        &self.formatted
    }

    pub fn size(&self) -> usize {
        match &self.formatted {
            FormattedContent::Image { size, .. }
            | FormattedContent::Binary { size }
            | FormattedContent::Html { size, .. }
            | FormattedContent::Hex { size, .. } => *size,
            FormattedContent::Json { original, .. } => original.len(),
            FormattedContent::Text { content }
            | FormattedContent::Xml { formatted: content }
            | FormattedContent::Javascript { content }
            | FormattedContent::Css { content } => content.len(),
            FormattedContent::Empty => 0,
        }
    }
}

// ── Detection Logic ──

fn detect_content_type(bytes: &[u8], content_type: Option<&str>) -> ContentType {
    if bytes.is_empty() {
        return ContentType::Text;
    }
    let ct = content_type.unwrap_or("").to_lowercase();

    if ct.contains("application/json") || ct.contains("text/json") {
        return ContentType::Json;
    }
    if ct.contains("text/html") || ct.contains("application/xhtml") {
        return ContentType::Html;
    }
    if ct.contains("text/xml") || ct.contains("application/xml") {
        return ContentType::Xml;
    }
    if ct.contains("text/javascript") || ct.contains("application/javascript") {
        return ContentType::Javascript;
    }
    if ct.contains("text/css") || ct.contains("application/css") {
        return ContentType::Css;
    }
    if ct.contains("application/pdf") {
        return ContentType::Pdf;
    }
    if ct.contains("image/svg") || ct.contains("svg+xml") {
        return ContentType::Image(ImageType::Svg);
    }
    if ct.starts_with("image/") {
        if ct.contains("png") {
            return ContentType::Image(ImageType::Png);
        }
        if ct.contains("jpeg") || ct.contains("jpg") {
            return ContentType::Image(ImageType::Jpeg);
        }
        if ct.contains("gif") {
            return ContentType::Image(ImageType::Gif);
        }
        if ct.contains("webp") {
            return ContentType::Image(ImageType::Webp);
        }
        if ct.contains("icon") {
            return ContentType::Image(ImageType::Ico);
        }
    }

    if bytes.starts_with(b"{") || bytes.starts_with(b"[") {
        if serde_json::from_slice::<serde_json::Value>(bytes).is_ok() {
            return ContentType::Json;
        }
    }

    if bytes.starts_with(b"<") {
        let preview = String::from_utf8_lossy(&bytes[..bytes.len().min(200)]);
        if preview.contains("<html")
            || preview.contains("<!DOCTYPE html")
            || preview.contains("<head")
        {
            return ContentType::Html;
        }
        if preview.contains("<svg") {
            return ContentType::Image(ImageType::Svg);
        }
        if preview.contains("<?xml") {
            return ContentType::Xml;
        }
    }

    if bytes.starts_with(&[0x89, 0x50, 0x4E, 0x47]) {
        return ContentType::Image(ImageType::Png);
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return ContentType::Image(ImageType::Jpeg);
    }
    if bytes.starts_with(b"GIF8") {
        return ContentType::Image(ImageType::Gif);
    }
    if bytes.starts_with(b"RIFF") && bytes.len() > 8 && &bytes[8..12] == b"WEBP" {
        return ContentType::Image(ImageType::Webp);
    }

    if bytes
        .iter()
        .all(|&b| b.is_ascii_graphic() || b == b'\n' || b == b'\r' || b == b'\t' || b == b' ')
    {
        return ContentType::Text;
    }
    ContentType::Binary
}

// ── Formatting Logic ──

fn format_content(bytes: &[u8], content_type: &ContentType) -> FormattedContent {
    if bytes.is_empty() {
        return FormattedContent::Empty;
    }

    match content_type {
        ContentType::Json => {
            let original = String::from_utf8_lossy(bytes).to_string();
            match serde_json::from_slice::<serde_json::Value>(bytes) {
                Ok(v) => FormattedContent::Json {
                    formatted: serde_json::to_string_pretty(&v)
                        .unwrap_or_else(|_| original.clone()),
                    original,
                },
                Err(_) => FormattedContent::Text { content: original },
            }
        }
        ContentType::Html => {
            let html = String::from_utf8_lossy(bytes).to_string();
            FormattedContent::Html {
                escaped: escape_html(&html),
                size: bytes.len(),
            }
        }
        ContentType::Xml => FormattedContent::Xml {
            formatted: String::from_utf8_lossy(bytes).to_string(),
        },
        ContentType::Text => FormattedContent::Text {
            content: String::from_utf8_lossy(bytes).to_string(),
        },
        ContentType::Javascript => FormattedContent::Javascript {
            content: String::from_utf8_lossy(bytes).to_string(),
        },
        ContentType::Css => FormattedContent::Css {
            content: String::from_utf8_lossy(bytes).to_string(),
        },
        ContentType::Image(image_type) => {
            let source = create_image_data_uri(bytes, image_type);
            FormattedContent::Image {
                source,
                image_type: image_type.clone(),
                size: bytes.len(),
            }
        }
        ContentType::Pdf => FormattedContent::Binary { size: bytes.len() },
        ContentType::Binary => FormattedContent::Hex {
            dump: hex_dump(bytes),
            size: bytes.len(),
        },
    }
}

fn create_image_data_uri(bytes: &[u8], image_type: &ImageType) -> SharedUri {
    let mime = match image_type {
        ImageType::Png => "image/png",
        ImageType::Jpeg => "image/jpeg",
        ImageType::Gif => "image/gif",
        ImageType::Svg => "image/svg+xml",
        ImageType::Webp => "image/webp",
        ImageType::Ico => "image/x-icon",
    };
    let encoded = STANDARD.encode(bytes);
    SharedUri::from(SharedString::from(format!(
        "data:{};base64,{}",
        mime, encoded
    )))
}

fn escape_html(html: &str) -> String {
    html.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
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

// ── UI Rendering ──

fn muted_label(text: &str, cx: &Context<impl Render>) -> impl IntoElement {
    div()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(SharedString::from(text.to_string()))
}

#[track_caller]
pub fn render_formatted_content(
    formatted: FormattedContent,
    element_id: ElementId,
    cx: &Context<impl Render>,
) -> impl IntoElement {
    match formatted {
        FormattedContent::Json { formatted, .. } => {
            let text = SharedString::from(formatted);
            v_flex()
                .id(element_id)
                .size_full()
                .gap_2()
                .font_family("monospace")
                .text_xs()
                .overflow_y_scroll()
                .child(text)
        }

        FormattedContent::Html { escaped, size } => {
            let text = SharedString::from(escaped);
            v_flex()
                .id(element_id)
                .size_full()
                .gap_2()
                .child(muted_label(&format!("HTML ({} bytes)", size), cx))
                .font_family("monospace")
                .text_xs()
                .overflow_y_scroll()
                .child(text)
        }

        FormattedContent::Text { content } => {
            let text = SharedString::from(content);
            v_flex()
                .id(element_id)
                .size_full()
                .gap_2()
                .font_family("monospace")
                .text_xs()
                .overflow_y_scroll()
                .child(text)
        }

        FormattedContent::Xml { formatted } => {
            let text = SharedString::from(formatted);
            v_flex()
                .id(element_id)
                .size_full()
                .gap_2()
                .font_family("monospace")
                .text_xs()
                .overflow_y_scroll()
                .child(text)
        }

        FormattedContent::Javascript { content } => {
            let text = SharedString::from(content);
            v_flex()
                .id(element_id)
                .size_full()
                .gap_2()
                .font_family("monospace")
                .text_xs()
                .overflow_y_scroll()
                .child(text)
        }

        FormattedContent::Css { content } => {
            let text = SharedString::from(content);
            v_flex()
                .id(element_id)
                .size_full()
                .gap_2()
                .font_family("monospace")
                .text_xs()
                .overflow_y_scroll()
                .child(text)
        }

        FormattedContent::Image {
            source,
            image_type,
            size,
        } => v_flex()
            .id(element_id)
            .size_full()
            .gap_2()
            .items_center()
            .justify_center()
            .child(muted_label(
                &format!("Image: {:?} ({} bytes)", image_type, size),
                cx,
            ))
            .child(
                div()
                    .border_1()
                    .border_color(cx.theme().border)
                    .rounded(cx.theme().radius)
                    .p_4()
                    .child(
                        img(source.clone())
                            .object_fit(ObjectFit::Contain)
                            .w(px(300.))
                            .h(px(300.)),
                    ),
            ),

        FormattedContent::Hex { dump, size } => {
            let text = SharedString::from(dump);
            v_flex()
                .id(element_id)
                .size_full()
                .gap_2()
                .child(muted_label(&format!("Binary ({} bytes)", size), cx))
                .font_family("monospace")
                .text_xs()
                .overflow_y_scroll()
                .child(text)
        }

        FormattedContent::Binary { size } => v_flex()
            .id(element_id)
            .size_full()
            .gap_2()
            .items_center()
            .justify_center()
            .child(muted_label(
                &format!("Binary ({} bytes) — No preview available", size),
                cx,
            )),

        FormattedContent::Empty => v_flex()
            .id(element_id)
            .size_full()
            .gap_2()
            .items_center()
            .justify_center()
            .child(muted_label("Empty", cx)),
    }
}

// ── Tests ──

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_json_by_ct() {
        assert_eq!(
            detect_content_type(b"{}", Some("application/json")),
            ContentType::Json
        );
    }

    #[test]
    fn detect_json_by_magic() {
        assert_eq!(detect_content_type(br#"{"a":1}"#, None), ContentType::Json);
    }

    #[test]
    fn detect_html_by_ct() {
        assert_eq!(
            detect_content_type(b"<html></html>", Some("text/html")),
            ContentType::Html
        );
    }

    #[test]
    fn detect_png_magic() {
        assert_eq!(
            detect_content_type(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A], None),
            ContentType::Image(ImageType::Png)
        );
    }

    #[test]
    fn detect_jpeg_magic() {
        assert_eq!(
            detect_content_type(&[0xFF, 0xD8, 0xFF, 0xE0], None),
            ContentType::Image(ImageType::Jpeg)
        );
    }

    #[test]
    fn detect_gif_magic() {
        assert_eq!(
            detect_content_type(b"GIF89a", None),
            ContentType::Image(ImageType::Gif)
        );
    }

    #[test]
    fn detect_text() {
        assert_eq!(
            detect_content_type(b"Hello, World!", None),
            ContentType::Text
        );
    }

    #[test]
    fn detect_binary() {
        assert_eq!(
            detect_content_type(&[0x00, 0x01, 0x02, 0x80, 0xFF], None),
            ContentType::Binary
        );
    }

    #[test]
    fn format_json_pretty() {
        let f = format_content(br#"{"a":1}"#, &ContentType::Json);
        if let FormattedContent::Json { formatted, .. } = f {
            assert!(formatted.contains("\"a\""));
        } else {
            panic!("expected Json");
        }
    }

    #[test]
    fn hex_dump_hello() {
        let d = hex_dump(b"Hello");
        assert!(d.contains("48 65 6c 6c 6f"));
        assert!(d.contains("Hello"));
    }

    #[test]
    fn empty_content() {
        let v = ContentViewer::new(&[], None);
        assert!(matches!(v.formatted(), FormattedContent::Empty));
    }

    #[test]
    fn html_escape_xss() {
        let e = escape_html("<script>alert('xss')</script>");
        assert!(e.contains("&lt;script&gt;"));
        assert!(e.contains("&#39;"));
    }
}
