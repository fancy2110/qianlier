use super::*;
use body_view::source::{Layout, Metrics, scroll_keys};
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::scroll::{Scrollbar, ScrollbarHandle, ScrollbarMode};

// Kit positions its thumb relative to the handle, independent of the
// scrollbar element's own parent. Extend only the tracks into their gutters.
// Equal extensions to the content and viewport preserve the final offset.
#[derive(Clone)]
struct SourceTrack {
    list: UniformListScrollHandle,
    bottom: Pixels,
    right: Pixels,
}
impl ScrollbarHandle for SourceTrack {
    fn viewport_bounds(&self) -> Bounds<Pixels> {
        let mut bounds = self.list.viewport_bounds();
        bounds.size.height += self.bottom;
        bounds.size.width += self.right;
        bounds
    }
    fn content_size(&self) -> Size<Pixels> {
        let mut content = self.list.content_size();
        content.height += self.bottom;
        content.width += self.right;
        content
    }
    fn offset(&self) -> Point<Pixels> {
        self.list.offset()
    }
    fn set_offset(&self, offset: Point<Pixels>) {
        self.list.set_offset(offset)
    }
}

#[derive(Default)]
pub(super) struct Reader {
    lines: Arc<[SharedString]>,
    focus: Option<FocusHandle>,
    metrics: Option<Metrics>,
    layout: Option<Layout>,
    no_wrap: bool,
    hex: bool,
    scroll: UniformListScrollHandle,
    reflow: Option<Task<()>>,
}
impl Reader {
    pub(super) fn clear(&mut self) {
        *self = Self {
            no_wrap: self.no_wrap,
            ..Default::default()
        };
    }
    fn wrapping(&self) -> bool {
        !self.no_wrap && !self.hex
    }
    fn anchor(&self) -> (usize, usize) {
        self.layout.as_ref().map_or((0, 0), |l| {
            l.anchor(&self.scroll.0.borrow().base_handle, self.wrapping())
        })
    }
    fn restore(&self, anchor: (usize, usize)) {
        if let Some(layout) = &self.layout {
            let (row, x) = layout.locate(anchor.0, anchor.1, self.wrapping());
            let handle = self.scroll.0.borrow().base_handle.clone();
            handle.set_offset(point(-x, handle.offset().y));
            self.scroll.scroll_to_item_strict(row, ScrollStrategy::Top);
        }
    }
}
impl Editor {
    pub(super) fn install_code(&mut self, cx: &mut Context<Self>) {
        for preview in &mut self.previews {
            if let Some(page) = &mut preview.page
                && !page.text.is_empty()
            {
                preview.reader.hex = preview.mode == 2;
                let text = std::mem::take(&mut page.text);
                preview.reader.lines = text
                    .lines()
                    .map(|s| SharedString::from(s.to_owned()))
                    .collect();
                preview.reader.focus = Some(cx.focus_handle().tab_stop(true));
            }
        }
    }
    fn layout_preview(&mut self, ix: usize, metrics: Metrics, cx: &mut Context<Self>) {
        let p = &mut self.previews[ix];
        let reader = &mut p.reader;
        if reader.focus.is_none() || reader.metrics.as_ref() == Some(&metrics) {
            return;
        }
        let generation = p.generation;
        let lines = reader.lines.clone();
        let system = cx.text_system().clone();
        reader.metrics = Some(metrics.clone());
        let copy = metrics.clone();
        let job = cx.background_spawn(async move {
            let count = lines.len();
            Layout::build(copy, lines, system, count)
        });
        reader.reflow = Some(cx.spawn(async move |this, cx| {
            let layout = job.await;
            if let Some(editor) = this.upgrade() {
                editor.update(cx, |s, cx| {
                    let p = &mut s.previews[ix];
                    if p.generation != generation || p.reader.metrics.as_ref() != Some(&metrics) {
                        return;
                    }
                    let anchor = p.reader.anchor();
                    p.reader.layout = Some(layout);
                    p.reader.restore(anchor);
                    cx.notify();
                });
            }
        }));
    }
    pub(super) fn wrap_button(&self, request: bool, cx: &mut Context<Self>) -> Option<Button> {
        let ix = usize::from(request);
        let reader = &self.previews[ix].reader;
        reader.focus.as_ref()?;
        if reader.hex {
            return None;
        }
        let wrap = reader.wrapping();
        let l = self.locale;
        let toggle = if request {
            "outgoing-wrap"
        } else {
            "incoming-wrap"
        };
        Some(
            Button::new(toggle)
                .small()
                .ghost()
                .label(l.text("Wrap", "换行"))
                .selected(wrap)
                .toggled(wrap)
                .h_7()
                .tooltip(l.text(
                    "When off, focus the body and use ⌘← / ⌘→",
                    "关闭后聚焦正文，使用 ⌘← / ⌘→ 横移",
                ))
                .on_click(cx.listener(move |s, _, _, cx| {
                    let reader = &mut s.previews[ix].reader;
                    let anchor = reader.anchor();
                    reader.no_wrap = !reader.no_wrap;
                    reader.restore(anchor);
                    cx.notify();
                })),
        )
    }

    pub(super) fn source_view(&self, request: bool, cx: &mut Context<Self>) -> Div {
        let ix = usize::from(request);
        let reader = &self.previews[ix].reader;
        let mut result = v_flex().w_full().min_w_0().gap_1();
        let Some(focus) = reader.focus.as_ref() else {
            return result;
        };
        let l = self.locale;
        let wrap = reader.wrapping();
        let id = if request {
            "outgoing-source"
        } else {
            "incoming-source"
        };
        let gutter = Scrollbar::width() + px(2.);
        let track = SourceTrack {
            list: reader.scroll.clone(),
            bottom: if wrap { px(0.) } else { gutter },
            right: if reader.hex { gutter } else { px(0.) },
        };
        let field = v_flex().id(id);
        #[cfg(test)]
        let field = field.test_support();
        let count = reader
            .layout
            .as_ref()
            .map_or(0, |layout| layout.count(wrap));
        let list = uniform_list(
            ("replay-lines", ix),
            count,
            cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                let p = &s.previews[ix];
                let reader = &p.reader;
                let (Some(layout), Some(page)) = (&reader.layout, &p.page) else {
                    return vec![];
                };
                let offset = -reader.scroll.0.borrow().base_handle.offset().x;
                range
                    .map(|i| layout.source_row(i, reader.wrapping(), offset, page, 0, cx))
                    .collect()
            }),
        )
        .flex_1()
        .min_h_0()
        .track_scroll(&reader.scroll)
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained);
        if reader.layout.as_ref().is_some_and(|l| l.limited) {
            result = result.child(
                div()
                    .text_color(cx.theme().warning)
                    .child(l.text("Source preview limited", "源码预览已限长")),
            );
        }
        result.child(
            field
                .relative()
                .h(self.reader_height + px(4.) + track.bottom)
                .w_full()
                .min_w_0()
                .on_prepaint(cx.processor(move |s, bounds: Bounds<Pixels>, w, cx| {
                    if bounds.size.width > Pixels::ZERO {
                        let metrics = Metrics::new(bounds.size.width, w, cx);
                        if s.previews[ix].reader.metrics.as_ref() != Some(&metrics) {
                            cx.defer_in(w, move |s, _, cx| s.layout_preview(ix, metrics, cx));
                        }
                    }
                }))
                .track_focus(focus)
                .focus(|v| v.border_color(cx.theme().ring))
                .border_2()
                .border_color(cx.theme().background)
                .on_key_down(cx.listener(move |s, event: &KeyDownEvent, w, cx| {
                    let handle = s.previews[ix].reader.scroll.0.borrow().base_handle.clone();
                    scroll_keys(&handle, event, w, cx);
                }))
                .when(reader.layout.is_none(), |v| {
                    v.child(
                        div()
                            .px_2()
                            .text_color(cx.theme().muted_foreground)
                            .child(l.text("Loading…", "正在加载…")),
                    )
                })
                // List padding scrolls with the content. Keep a fixed track outside its clip.
                .child(
                    div()
                        .flex_1()
                        .min_h_0()
                        .mr(track.right)
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .child(list),
                )
                .when(!wrap, |v| v.child(div().flex_shrink_0().h(track.bottom)))
                .child(Scrollbar::new(&track).mode(ScrollbarMode::Always)),
        )
    }
}
