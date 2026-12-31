//! A background index maps display rows back to logical lines and UTF-8 ranges.
//! The same pieces are virtualized across both axes in unwrapped mode.
use super::*;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, PartialEq)]
pub(in crate::inspector) struct Metrics {
    width: Pixels,
    rem: Pixels,
    font: SharedString,
}

impl Metrics {
    pub(in crate::inspector) fn new(width: Pixels, w: &Window, cx: &App) -> Self {
        Self {
            width,
            rem: w.rem_size(),
            font: cx.theme().mono_font_family.clone(),
        }
    }
}

struct Piece {
    line: usize,
    bytes: Range<usize>,
    x: Pixels,
}

pub(in crate::inspector) struct Layout {
    metrics: Metrics,
    lines: Arc<[SharedString]>,
    pieces: Vec<Piece>,
    gutter: Pixels,
    cell: Pixels,
    width: Pixels,
    pub(in crate::inspector) limited: bool,
}

impl Layout {
    pub(in crate::inspector) fn build(
        metrics: Metrics,
        lines: Arc<[SharedString]>,
        system: Arc<TextSystem>,
        last_line: usize,
    ) -> Self {
        let font = system.resolve_font(&font(metrics.font.clone()));
        let size = metrics.rem * (13. / 16.);
        let cell = system.layout_width(font, size, '0').max(size / 2.);
        let gutter = (cell * (last_line.to_string().len() as f32 + 1.)).max(metrics.rem * 2.75);
        let available = (metrics.width - gutter - metrics.rem * 2.).max(cell * 4.);
        let mut pieces = Vec::with_capacity(lines.len());
        let mut width = Pixels::ZERO;
        let mut widths = std::collections::HashMap::new();
        let mut limited = false;
        'lines: for (line, text) in lines.iter().enumerate() {
            let mut start = 0;
            let mut x = Pixels::ZERO;
            let mut push = |end, advance: Pixels| {
                if pieces.len() >= 150_000 {
                    limited = true;
                    return false;
                }
                pieces.push(Piece {
                    line,
                    bytes: start..end,
                    x,
                });
                start = end;
                // Keep invisible runs from accumulating at a single scroll position.
                x += advance.max(cell);
                width = width.max(x);
                true
            };
            if text.is_ascii() && !text.contains('\t') {
                let step = ((available / cell).floor() as usize).clamp(1, 2048);
                let mut pos = 0;
                loop {
                    let end = (pos + step).min(text.len());
                    if !push(end, cell * (end - pos) as f32) {
                        break 'lines;
                    }
                    if end == text.len() {
                        break;
                    }
                    pos = end;
                }
            } else {
                let mut advance = Pixels::ZERO;
                let mut pos = 0;
                for (ix, cluster) in text.grapheme_indices(true) {
                    // Bound shaping even for pathological combining sequences.
                    if cluster.len() > 2048 {
                        limited = true;
                        break 'lines;
                    }
                    let next = if cluster.len() == 1 && cluster != "\t" {
                        cell
                    } else if let Some(v) = widths.get(cluster) {
                        *v
                    } else if widths.len() < 1024 {
                        let v = cluster
                            .chars()
                            .take(8)
                            .map(|ch| system.layout_width(font, size, ch))
                            .fold(Pixels::ZERO, Pixels::max);
                        widths.insert(cluster, v);
                        v
                    } else {
                        size
                    };
                    if ix > pos && (advance + next > available || ix + cluster.len() - pos > 2048) {
                        if !push(ix, advance) {
                            break 'lines;
                        }
                        pos = ix;
                        advance = Pixels::ZERO;
                    }
                    advance += next;
                }
                if !push(text.len(), advance) {
                    break;
                }
            }
        }
        Self {
            metrics,
            lines,
            pieces,
            gutter,
            cell,
            width,
            limited,
        }
    }

    pub(super) fn overflows(&self) -> bool {
        self.width + self.gutter + self.metrics.rem * 2. > self.metrics.width
    }

    fn pieces_for(&self, line: usize) -> Range<usize> {
        self.pieces.partition_point(|p| p.line < line)
            ..self.pieces.partition_point(|p| p.line <= line)
    }

    pub(in crate::inspector) fn count(&self, wrap: bool) -> usize {
        if wrap {
            self.pieces.len()
        } else {
            self.pieces.last().map_or(0, |p| p.line + 1)
        }
    }

    pub(in crate::inspector) fn locate(
        &self,
        line: usize,
        byte: usize,
        wrap: bool,
    ) -> (usize, Pixels) {
        let range = self.pieces_for(line);
        let ix = range.start
            + self.pieces[range].partition_point(|p| p.bytes.end <= byte && !p.bytes.is_empty());
        if wrap {
            (ix, Pixels::ZERO)
        } else {
            (line, self.pieces.get(ix).map_or(Pixels::ZERO, |p| p.x))
        }
    }

    pub(in crate::inspector) fn anchor(&self, scroll: &ScrollHandle, wrap: bool) -> (usize, usize) {
        let offset = -scroll.offset();
        let row = (offset.y / (self.metrics.rem * (21. / 16.))).floor() as usize;
        let ix = if wrap {
            row
        } else {
            let range = self.pieces_for(row);
            range.start
                + self.pieces[range]
                    .partition_point(|p| p.x <= offset.x)
                    .saturating_sub(1)
        };
        self.pieces
            .get(ix)
            .map_or((0, 0), |p| (p.line, p.bytes.start))
    }

    pub(super) fn row(&self, ix: usize, ins: &Inspector, cx: &App) -> AnyElement {
        let wrapped = ins.wrapping();

        let offset = -ins.navigation.scroll.0.borrow().base_handle.offset().x;
        self.source_row(
            ix,
            wrapped,
            offset,
            &ins.formatted,
            ins.navigation.current,
            cx,
        )
    }
    pub(in crate::inspector) fn source_row(
        &self,
        ix: usize,
        wrapped: bool,
        offset: Pixels,
        page: &body::Page,
        current: usize,
        cx: &App,
    ) -> AnyElement {
        let line = if wrapped { self.pieces[ix].line } else { ix };
        let range = if wrapped {
            ix..ix + 1
        } else {
            let range = self.pieces_for(line);
            let pieces = &self.pieces[range.clone()];
            let left = pieces.partition_point(|p| p.x <= offset).saturating_sub(1);
            let right = pieces.partition_point(|p| p.x < offset + self.metrics.width);
            range.start + left..range.start + right
        };
        let inset = self.metrics.rem * 0.75;
        let hover = ui::palette(cx).line_hover;
        let mut row = h_flex()
            .relative()
            .hover(move |v| v.bg(hover))
            .h(unit(21.))
            .line_height(unit(21.))
            .text_size(unit(13.))
            .font_family(self.metrics.font.clone())
            .whitespace_nowrap()
            .when(!wrapped, |row| {
                row.w(self.width + self.gutter + self.metrics.rem * 2.)
            });
        // Guides belong to the logical prefix only, never to wrapped text.
        if !wrapped || self.pieces[ix].bytes.start == 0 {
            let spaces = self.lines[line]
                .bytes()
                .take_while(|b| *b == b' ')
                .take(64)
                .count();
            for column in (0..spaces).step_by(2) {
                row = row.child(
                    div()
                        .absolute()
                        .left(inset + self.gutter + self.cell * column as f32)
                        .w_px()
                        .h_full()
                        .bg(cx.theme().table_row_border),
                );
            }
        }
        for p in &self.pieces[range] {
            let left = if wrapped { Pixels::ZERO } else { p.x };
            let text = SharedString::from(self.lines[line][p.bytes.clone()].to_owned());
            let rendered = styled_line(
                page,
                self.lines.len(),
                current,
                line,
                text.clone(),
                p.bytes.start,
                cx,
            );
            #[cfg(test)]
            let rendered = rendered.test_text(text);
            row = row.child(
                div()
                    .absolute()
                    .left(inset + self.gutter + left)
                    .child(rendered),
            );
        }
        let number = page.match_lines.get(line).map(|v| v.0).unwrap_or(line + 1);
        row = row.child(
            div()
                .absolute()
                .left(offset)
                .w(self.gutter)
                .h_full()
                .pr_2()
                .text_right()
                .text_xs()
                .line_height(unit(21.))
                .bg(cx.theme().background)
                .text_color(cx.theme().muted_foreground)
                .when(!wrapped || self.pieces[ix].bytes.start == 0, |v| {
                    v.child(number.to_string())
                }),
        );
        row.into_any_element()
    }
}

impl Workspace {
    pub(super) fn reflow(&self, metrics: Metrics, w: &Window, cx: &mut Cx) {
        let nav = &self.ins.navigation;
        let Some(layout) = &nav.source else { return };
        if layout.metrics == metrics || nav.reflowing {
            return;
        }
        let request = self.ins.request;
        cx.defer_in(w, move |s, w, cx| {
            let nav = &mut s.ins.navigation;
            let Some(layout) = &nav.source else { return };
            if request != s.ins.request || nav.reflowing || layout.metrics == metrics {
                return;
            }
            nav.reflowing = true;
            let lines = layout.lines.clone();
            let last_line = s
                .ins
                .formatted
                .match_lines
                .last()
                .map(|v| v.0)
                .unwrap_or(lines.len());
            let system = cx.text_system().clone();
            s.run(
                w,
                cx,
                async move { Ok(Layout::build(metrics, lines, system, last_line)) },
                move |s, layout, _, _| {
                    if s.ins.request != request {
                        return;
                    }
                    let ins = &mut s.ins;
                    let anchor = ins.source_anchor();
                    ins.navigation.source = Some(layout);
                    ins.navigation.reflowing = false;
                    ins.restore_anchor(anchor);
                },
            );
        });
    }

    pub(super) fn source_keys(&mut self, event: &KeyDownEvent, w: &mut Window, cx: &mut Cx) {
        let handle = self.ins.navigation.scroll.0.borrow().base_handle.clone();
        scroll_keys(&handle, event, w, cx);
    }
}
pub(in crate::inspector) fn scroll_keys<T: 'static>(
    handle: &ScrollHandle,
    event: &KeyDownEvent,
    w: &mut Window,
    cx: &mut Context<T>,
) {
    let k = &event.keystroke;
    let m = k.modifiers;
    if m.control || m.alt || m.shift {
        return;
    }

    let mut pos = handle.offset();
    let max = handle.max_offset();
    let step = w.rem_size() * (21. / 16.);
    let page = (handle.bounds().size.height - step).max(step);
    match (k.key.as_str(), m.platform) {
        ("home", false) | ("left", true) if max.x > Pixels::ZERO => pos.x = Pixels::ZERO,
        ("end", false) | ("right", true) if max.x > Pixels::ZERO => pos.x = -max.x,
        ("home", false) | ("up", true) | ("left", true) => pos.y = Pixels::ZERO,
        ("end", false) | ("down", true) | ("right", true) => pos.y = -max.y,
        ("left", false) => pos.x += w.rem_size() * 3.,
        ("right", false) => pos.x -= w.rem_size() * 3.,
        ("up", false) => pos.y += step,
        ("down", false) => pos.y -= step,
        ("pageup", false) => pos.y += page,
        ("pagedown", false) => pos.y -= page,
        _ => return,
    }
    handle.set_offset(point(
        pos.x.clamp(-max.x, Pixels::ZERO),
        pos.y.clamp(-max.y, Pixels::ZERO),
    ));
    cx.stop_propagation();
    cx.notify();
}

impl Inspector {
    pub(super) fn wrapping(&self) -> bool {
        !self.no_wrap[usize::from(self.tab == 2)]
    }

    pub(super) fn source_anchor(&self) -> (usize, usize) {
        self.navigation.source.as_ref().map_or((0, 0), |layout| {
            layout.anchor(
                &self.navigation.scroll.0.borrow().base_handle,
                self.wrapping(),
            )
        })
    }

    pub(super) fn restore_anchor(&self, anchor: (usize, usize)) {
        if self.formatted.searching {
            self.focus_match();
            return;
        }
        self.move_to(anchor.0, anchor.1, ScrollStrategy::Top);
    }

    pub(super) fn move_to(&self, line: usize, byte: usize, strategy: ScrollStrategy) {
        let (row, x) = self
            .navigation
            .source
            .as_ref()
            .map_or((line, Pixels::ZERO), |layout| {
                layout.locate(line, byte, self.wrapping())
            });
        let scroll = &self.navigation.scroll;
        let handle = scroll.0.borrow().base_handle.clone();
        handle.set_offset(point(-x, handle.offset().y));
        scroll.scroll_to_item_strict(row, strategy);
    }
}
