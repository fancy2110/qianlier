use super::*;
use image::{
    AnimationDecoder, DynamicImage, Frame, ImageDecoder, ImageFormat, ImageReader, Limits, codecs,
};
use resvg::{tiny_skia, usvg};
use std::io::Cursor;

const MEMORY: u64 = 32 * 1024 * 1024;

fn limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(MEMORY);
    limits
}

fn bgra(mut frame: Frame) -> Frame {
    for pixel in frame.buffer_mut().pixels_mut() {
        pixel.0.swap(0, 2);
    }
    frame
}

fn animated(frames: image::Frames<'_>, width: u32, height: u32) -> Option<Arc<RenderImage>> {
    let mut frames_out = Vec::new();
    // Reserve scratch space for compositing, including disposal and a
    // possible extra frame needed to detect that a limit was exceeded.
    let frame_size = u64::from(width) * u64::from(height) * 4;
    if frame_size == 0 || frame_size * 4 > MEMORY {
        return None;
    }
    for frame in frames {
        if frames_out.len() >= 120 || (frames_out.len() as u64 + 4) * frame_size > MEMORY {
            return None;
        }
        let frame = frame.ok()?;
        if frame.buffer().dimensions() != (width, height) {
            return None;
        }
        frames_out.push(bgra(frame));
    }
    (!frames_out.is_empty()).then(|| Arc::new(RenderImage::new(frames_out)))
}

pub(super) fn image_preview(bytes: &[u8], mime: &str) -> Option<Arc<RenderImage>> {
    if bytes.len() > body::LIMIT {
        return None;
    }
    let format = image::guess_format(bytes).ok()?;
    if ImageFormat::from_mime_type(mime) != Some(format) {
        return None;
    }
    let input = Cursor::new(bytes);
    let mut budget = limits();
    match format {
        ImageFormat::Gif => {
            let mut decoder = codecs::gif::GifDecoder::new(input).ok()?;
            decoder.set_limits(budget).ok()?;
            let (w, h) = decoder.dimensions();
            return animated(decoder.into_frames(), w, h);
        }
        ImageFormat::Png => {
            let decoder = codecs::png::PngDecoder::with_limits(input, budget.clone()).ok()?;
            if decoder.is_apng().ok()? {
                let (w, h) = decoder.dimensions();
                return animated(decoder.apng().ok()?.into_frames(), w, h);
            }
        }
        ImageFormat::WebP => {
            let mut decoder = codecs::webp::WebPDecoder::new(input).ok()?;
            decoder.set_limits(budget.clone()).ok()?;
            if decoder.has_animation() {
                let (w, h) = decoder.dimensions();
                return animated(decoder.into_frames(), w, h);
            }
        }
        ImageFormat::Ico => {
            // Only inline PNG entries, decoded under the same limits. The
            // generic ICO path may instantiate a nested unbounded decoder.
            let count = u16::from_le_bytes(bytes.get(4..6)?.try_into().ok()?) as usize;
            let (entries, _) = bytes.get(6..6 + 16 * count)?.as_chunks::<16>();
            let png = entries
                .iter()
                .take(64)
                .filter_map(|entry| {
                    let n = u32::from_le_bytes(entry[8..12].try_into().ok()?) as usize;
                    let start = u32::from_le_bytes(entry[12..16].try_into().ok()?) as usize;
                    let data = bytes.get(start..start.checked_add(n)?)?;
                    data.starts_with(b"\x89PNG\r\n\x1a\n").then_some(data)
                })
                .max_by_key(|v| v.len())?;
            return image_preview(png, "image/png");
        }
        ImageFormat::Jpeg | ImageFormat::Bmp => {}
        _ => return None,
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(budget.clone());
    let mut decoder = reader.into_decoder().ok()?;
    let (w, h) = decoder.dimensions();
    budget.reserve(decoder.total_bytes()).ok()?;
    if decoder.color_type() != image::ColorType::Rgba8 {
        budget.reserve_buffer(w, h, image::ColorType::Rgba8).ok()?;
    }
    decoder.set_limits(budget).ok()?;
    let pixels = DynamicImage::from_decoder(decoder).ok()?.into_rgba8();
    Some(Arc::new(RenderImage::new([bgra(Frame::new(pixels))])))
}

// Parse the same bounded, DTD-free tree that is passed to usvg. No CSS
// sheets, scripts, external resources, <use> expansion or filter graphs.
pub(super) fn svg(text: &str) -> Option<Arc<RenderImage>> {
    if text.len() > 256 * 1024 || text.contains("<!DOCTYPE") {
        return None;
    }
    let doc = usvg::roxmltree::Document::parse_with_options(
        text,
        usvg::roxmltree::ParsingOptions {
            nodes_limit: 2048,
            ..Default::default()
        },
    )
    .ok()?;
    if doc.root_element().tag_name().name() != "svg" {
        return None;
    }
    for node in doc.descendants().filter(|n| n.is_element()) {
        if node.ancestors().take(25).count() > 24
            || !matches!(
                node.tag_name().name(),
                "svg"
                    | "g"
                    | "defs"
                    | "title"
                    | "desc"
                    | "path"
                    | "rect"
                    | "line"
                    | "circle"
                    | "ellipse"
                    | "polygon"
                    | "polyline"
                    | "linearGradient"
                    | "radialGradient"
                    | "stop"
            )
        {
            return None;
        }
        for attr in node.attributes() {
            let name = attr.name().to_ascii_lowercase();
            let value = attr.value().to_ascii_lowercase();
            if name.starts_with("on")
                || matches!(name.as_str(), "href" | "src" | "stroke-dasharray")
                || value.contains("dasharray")
                || value.contains('\\')
                || (value.contains("url(") && !value.starts_with("url(#"))
            {
                return None;
            }
        }
    }
    let options = usvg::Options {
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..Default::default()
    };
    let tree = usvg::Tree::from_xmltree(&doc, &options).ok()?;
    let size = tree.size();
    let edge = size.width().max(size.height());
    if !(0.1..=16384.).contains(&edge) || !tree.root().has_children() {
        return None;
    }
    let scale = (768. / edge).min(2.);
    let (w, h) = (
        (size.width() * scale).ceil() as u32,
        (size.height() * scale).ceil() as u32,
    );
    // Reject disproportionate offscreen layers and repeated overdraw
    // before rasterization, including geometry hidden by the viewport.
    let mut pending = vec![tree.root()];
    let mut cost = 0.;
    let mut segments = 0;
    while let Some(group) = pending.pop() {
        for node in group.children() {
            let bounds = node.abs_stroke_bounding_box();
            if !node.abs_transform().is_valid()
                || [bounds.left(), bounds.top(), bounds.right(), bounds.bottom()]
                    .iter()
                    .any(|v| !v.is_finite() || v.abs() * scale > 8192.)
            {
                return None;
            }
            match node {
                usvg::Node::Group(inner) => {
                    if inner.should_isolate() {
                        return None;
                    }
                    pending.push(inner);
                }
                usvg::Node::Path(path) => {
                    if path.stroke().is_some_and(|s| s.dasharray().is_some()) {
                        return None;
                    }
                    segments += path.data().len();
                    cost += bounds.width() * bounds.height() * scale * scale;
                    if segments > 16_384 || cost > 16_777_216. {
                        return None;
                    }
                }
                _ => return None,
            }
        }
    }
    let mut pixels = tiny_skia::Pixmap::new(w, h)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixels.as_mut(),
    );
    let image = image::RgbaImage::from_raw(w, h, pixels.take_demultiplied())?;
    Some(Arc::new(RenderImage::new([bgra(Frame::new(image))])))
}

/// Scope the timer and texture to the visible element, including a compact
/// inspector that returns to the list without changing the selection.
#[derive(IntoElement)]
pub(in crate::inspector) struct Preview {
    pub(in crate::inspector) request: u64,
    pub(in crate::inspector) image: Arc<RenderImage>,
    pub(in crate::inspector) locale: Locale,
}

impl RenderOnce for Preview {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        w.use_keyed_state(("body-media", self.request as usize), cx, |_, cx| {
            Playback::new(self.image, self.locale, cx)
        })
    }
}

/// Painting an explicit frame keeps pause/resume at the actual frame.
struct Playback {
    image: Arc<RenderImage>,
    frame: usize,
    timer: Option<Task<()>>,
    locale: Locale,
}

impl Playback {
    fn new(image: Arc<RenderImage>, locale: Locale, cx: &mut Context<Self>) -> Self {
        cx.on_release(|s, cx| cx.drop_image(s.image.clone(), None))
            .detach();
        let mut player = Self {
            image,
            frame: 0,
            timer: None,
            locale,
        };
        if player.image.frame_count() > 1 && !cx.reduce_motion() {
            player.play(cx);
        }
        player
    }

    fn play(&mut self, cx: &mut Context<Self>) {
        self.timer = Some(cx.spawn(async move |this, cx| {
            loop {
                let Ok(delay) = this.read_with(cx, |s, _| Duration::from(s.image.delay(s.frame)))
                else {
                    break;
                };
                cx.background_executor()
                    .timer(delay.max(Duration::from_millis(20)))
                    .await;
                if this
                    .update(cx, |s, cx| {
                        s.frame = (s.frame + 1) % s.image.frame_count();
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
    }
}

impl Render for Playback {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let image = self.image.clone();
        let frame = self.frame;
        let count = image.frame_count();
        v_flex()
            .min_h_0()
            .flex_1()
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, _| {
                        let fitted = ObjectFit::Contain.get_bounds(bounds, image.size(frame));
                        if let Err(error) =
                            w.paint_image(bounds, fitted, Default::default(), image, frame, false)
                        {
                            eprintln!("Cannot paint preview: {error}");
                        }
                    },
                )
                .size_full()
                .flex_1()
                .min_h_0(),
            )
            .when(count > 1, |v| {
                v.child(
                    h_flex()
                        .justify_center()
                        .gap_2()
                        .py_1()
                        .child(
                            button(
                                "animation-toggle",
                                if self.timer.is_some() {
                                    self.locale.text("Pause", "暂停")
                                } else {
                                    self.locale.text("Play", "播放")
                                },
                            )
                            .on_click(cx.listener(|s, _, _, cx| {
                                if s.timer.take().is_none() {
                                    s.play(cx)
                                }
                                cx.notify();
                            })),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(format!("{} / {count}", frame + 1)),
                        ),
                )
            })
    }
}
