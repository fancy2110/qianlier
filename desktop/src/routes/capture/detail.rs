use super::*;
use crate::ui::icon;
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::{resizable::ResizableState, scroll::Scrollbar};
use std::{collections::HashSet, ops::Range};

/// Inspector has already checked the selected ID and the detail generation.
/// Share its one record and discard the interaction state when that generation changes.
pub(crate) fn details(
    record: Arc<TrafficRecord>,
    dataset: u64,
    cursor_epoch: u64,
    locale: Locale,
) -> AnyElement {
    Packet {
        record,
        dataset,
        cursor_epoch,
        locale,
        cursor: None,
    }
    .into_any_element()
}

pub(crate) fn details_with_cursor(
    record: Arc<TrafficRecord>,
    cursor: PacketCursor,
    locale: Locale,
) -> AnyElement {
    Packet {
        record,
        dataset: cursor.dataset,
        cursor_epoch: cursor.epoch,
        locale,
        cursor: Some(cursor),
    }
    .into_any_element()
}

#[derive(IntoElement)]
struct Packet {
    record: Arc<TrafficRecord>,
    dataset: u64,
    cursor_epoch: u64,
    locale: Locale,
    cursor: Option<PacketCursor>,
}

// Protocol layers and fields have immutable positions within a single packet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Node {
    layer: usize,
    field: Option<usize>,
}

impl Node {
    fn range(self, raw: &RawTraffic) -> Range<usize> {
        let layer = &raw.layers[self.layer];
        let (start, length) = if let Some(ix) = self.field {
            let field = &layer.fields[ix];
            (field.offset, field.length)
        } else {
            (layer.offset, layer.length)
        };
        let end = raw.raw_bytes.len();
        start.min(end)..start.saturating_add(length).min(end)
    }

    fn at(raw: &RawTraffic, offset: usize) -> Option<Self> {
        raw.layers
            .iter()
            .enumerate()
            .flat_map(|(layer, item)| {
                std::iter::once(Self { layer, field: None }).chain((0..item.fields.len()).map(
                    move |ix| Self {
                        layer,
                        field: Some(ix),
                    },
                ))
            })
            .filter(|n| n.range(raw).contains(&offset))
            .min_by_key(|n| (n.field.is_none(), n.range(raw).len()))
    }
}

pub(super) struct Cursor {
    tree_focus: FocusHandle,
    byte_focus: FocusHandle,
    offset: Option<usize>,
    last_columns: Cell<usize>,
    collapsed: HashSet<usize>,
    node: Option<Node>,
    highlight: Range<usize>,
    tree: UniformListScrollHandle,
    bytes: UniformListScrollHandle,
}

#[derive(Clone)]
pub(crate) struct PacketCursor {
    dataset: u64,
    id: String,
    epoch: u64,
    cursor: Entity<Cursor>,
}

impl PacketCursor {
    pub(super) fn new(dataset: u64, id: &str, epoch: u64, cursor: Entity<Cursor>) -> Self {
        Self {
            dataset,
            id: id.to_owned(),
            epoch,
            cursor,
        }
    }

    pub(super) fn matches(&self, dataset: u64, id: &str, epoch: u64) -> bool {
        self.dataset == dataset && self.id == id && self.epoch == epoch
    }
}

pub(super) fn create_cursor(cx: &mut Cx) -> Entity<Cursor> {
    cx.new(|cx| Cursor::new(cx))
}

impl Cursor {
    fn nodes(&self, raw: &RawTraffic) -> Vec<Node> {
        let mut nodes = vec![];
        for (layer, item) in raw.layers.iter().enumerate() {
            nodes.push(Node { layer, field: None });
            if !self.collapsed.contains(&layer) {
                nodes.extend((0..item.fields.len()).map(|ix| Node {
                    layer,
                    field: Some(ix),
                }));
            }
        }
        nodes
    }

    fn select_node(&mut self, node: Node, raw: &RawTraffic, columns: usize, toggle: bool) {
        if toggle && node.field.is_none() && !self.collapsed.remove(&node.layer) {
            self.collapsed.insert(node.layer);
        }
        self.node = Some(node);
        self.highlight = node.range(raw);
        self.offset = self.highlight.clone().next();
        if !self.highlight.is_empty() {
            self.bytes
                .scroll_to_item(self.highlight.start / columns, ScrollStrategy::Center);
        }
    }

    fn select_byte(&mut self, offset: usize, raw: &RawTraffic) {
        self.offset = Some(offset);
        self.node = Node::at(raw, offset);
        self.highlight = if let Some(node) = self.node {
            self.collapsed.remove(&node.layer);
            if let Some(ix) = self.nodes(raw).iter().position(|n| *n == node) {
                self.tree.scroll_to_item(ix, ScrollStrategy::Nearest);
            }
            node.range(raw)
        } else {
            offset..offset + 1
        };
    }
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8] = b"0123456789ABCDEF";
    let mut text = String::with_capacity(bytes.len() * 3);
    for &byte in bytes {
        if !text.is_empty() {
            text.push(' ');
        }
        text.push(DIGITS[usize::from(byte >> 4)] as char);
        text.push(DIGITS[usize::from(byte & 15)] as char);
    }
    text
}

impl Cursor {
    fn new(cx: &App) -> Self {
        Self {
            tree_focus: cx.focus_handle().tab_stop(true),
            byte_focus: cx.focus_handle().tab_stop(true),
            offset: None,
            last_columns: Cell::default(),
            collapsed: HashSet::new(),
            node: None,
            highlight: 0..0,
            tree: UniformListScrollHandle::new(),
            bytes: UniformListScrollHandle::new(),
        }
    }

    fn move_byte(&mut self, raw: &RawTraffic, columns: usize, key: &str) -> bool {
        let Some(last) = raw.raw_bytes.len().checked_sub(1) else {
            return false;
        };
        let current = self.offset.unwrap_or_default();
        let next = match key {
            "left" => current.saturating_sub(1),
            "right" => current + 1,
            "up" => current.saturating_sub(columns),
            "down" => current + columns,
            "home" => 0,
            "end" => last,
            _ => return false,
        }
        .min(last);
        self.select_byte(next, raw);
        self.bytes
            .scroll_to_item(next / columns, ScrollStrategy::Nearest);
        true
    }

    fn move_node(&mut self, raw: &RawTraffic, columns: usize, key: &str) -> bool {
        let nodes = self.nodes(raw);
        let Some(last) = nodes.len().checked_sub(1) else {
            return false;
        };
        let current = nodes.iter().position(|n| Some(*n) == self.node);
        let ix = current.unwrap_or_default();
        let node = nodes[ix];
        let mut toggle = false;
        let next = match key {
            "home" => 0,
            "end" => last,
            "up" => ix.saturating_sub(1),
            "down" => current.map_or(0, |i| (i + 1).min(last)),
            "left" if node.field.is_some() => ix - node.field.unwrap_or_default() - 1,
            "right"
                if node.field.is_none()
                    && !self.collapsed.contains(&node.layer)
                    && !raw.layers[node.layer].fields.is_empty() =>
            {
                ix + 1
            }
            "left" | "right" | "enter" | "space" => {
                toggle = match key {
                    "right" => self.collapsed.contains(&node.layer),
                    "left" => !self.collapsed.contains(&node.layer),
                    _ => true,
                };
                ix
            }
            _ => return false,
        };
        self.select_node(nodes[next], raw, columns, toggle);
        self.tree.scroll_to_item(next, ScrollStrategy::Nearest);
        true
    }
}

// Each virtualized pane has one tab stop. Retain focus on the pane when
// keyboard navigation scrolls the previous child out of the rendered range.
#[derive(Clone)]
struct Decoder {
    record: Arc<TrafficRecord>,
    cursor: Entity<Cursor>,
    columns: usize,
    tree_width: f32,
}

impl Decoder {
    fn tree_node(&self, node: Node, cx: &App) -> AnyElement {
        let TrafficRecord::Capture(raw) = self.record.as_ref() else {
            return div().into_any_element();
        };
        let layer = &raw.layers[node.layer];
        let state = self.cursor.read(cx);
        let compact = self.tree_width < 460.;
        let inset = if compact { 6. } else { 12. };
        let layer_width = if compact { 42. } else { 65. };
        let (id, name, value) = if let Some(ix) = node.field {
            let f = &layer.fields[ix];
            (format!("field-{}-{ix}", node.layer), &f.name, &f.value)
        } else {
            (format!("layer-{}", node.layer), &layer.name, &layer.summary)
        };
        let span = node.range(raw);
        let label = format!("{name}  {value}  ·  {:04X} +{}", span.start, span.len());
        let selected = state.node == Some(node);
        let decoder = self.clone();
        let body = h_flex()
            .w_full()
            .min_w_0()
            .gap_2()
            .when(node.field.is_none(), |row| {
                row.child(
                    div()
                        .flex_shrink_0()
                        .w(unit(layer_width))
                        .font_family(cx.theme().mono_font_family.clone())
                        .font_weight(FontWeight::BOLD)
                        .text_size(unit(12.))
                        .text_color(cx.theme().primary)
                        .truncate()
                        .child(name.clone()),
                )
            })
            .when(node.field.is_some(), |row| {
                row.child(
                    div()
                        .flex_shrink_0()
                        .w(if compact {
                            relative(0.43)
                        } else {
                            unit(194.).into()
                        })
                        .truncate()
                        .text_size(unit(12.))
                        .text_color(if selected {
                            cx.theme().foreground
                        } else {
                            cx.theme().muted_foreground
                        })
                        .when(selected, |name| name.font_weight(FontWeight::SEMIBOLD))
                        .child(name.clone()),
                )
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font_family(cx.theme().mono_font_family.clone())
                    .font_weight(FontWeight::NORMAL)
                    .text_size(unit(if node.field.is_some() { 11.5 } else { 11. }))
                    .text_color(if node.field.is_some() {
                        cx.theme().foreground
                    } else {
                        cx.theme().muted_foreground
                    })
                    .child(value.clone()),
            )
            .when(node.field.is_none() && !layer.fields.is_empty(), |row| {
                row.child(
                    icon(if state.collapsed.contains(&node.layer) {
                        Glyph::ChevronRight
                    } else {
                        Glyph::ChevronDown
                    })
                    .text_color(cx.theme().muted_foreground),
                )
            });
        h_flex()
            .w_full()
            .h(unit(22.))
            .pr(unit(16.))
            .pl(unit(if node.field.is_none() {
                inset
            } else if compact {
                16.
            } else {
                // Align field names with the layer summary after gap_2.
                inset + layer_width + 8.
            }))
            .when(node.field.is_none() && node.layer > 0, |row| {
                row.border_t_1()
                    .border_color(cx.theme().border.opacity(0.55))
            })
            .child(
                Button::new(SharedString::from(id))
                    .ghost()
                    .xsmall()
                    .p_0()
                    .w_full()
                    .tab_stop(false)
                    .selected(selected)
                    .toggled(selected)
                    .when(selected, |b| {
                        b.bg(cx.theme().secondary)
                            .text_color(cx.theme().foreground)
                            .rounded(cx.theme().radius)
                    })
                    .accessibility_label(label.clone())
                    .tooltip(label)
                    .child(body)
                    .on_click(move |_, w, cx| {
                        if let TrafficRecord::Capture(raw) = decoder.record.as_ref() {
                            decoder.cursor.update(cx, |state, cx| {
                                state.tree_focus.focus(w, cx);
                                state.select_node(node, raw, decoder.columns, true);
                                cx.notify();
                            });
                        }
                    }),
            )
            .into_any_element()
    }

    fn byte_line(&self, start: usize, w: &Window, cx: &App) -> AnyElement {
        let TrafficRecord::Capture(raw) = self.record.as_ref() else {
            return div().into_any_element();
        };
        let state = self.cursor.read(cx);
        let bytes = &raw.raw_bytes[start..(start + self.columns).min(raw.raw_bytes.len())];
        let compact = self.columns < 16;
        let focus = state.byte_focus.is_focused(w);
        let mut line = h_flex()
            .h(unit(19.))
            .pl(unit(if compact { 6. } else { 14. }))
            .font_family(cx.theme().mono_font_family.clone())
            .text_color(cx.theme().muted_foreground)
            .child(
                div()
                    .flex_shrink_0()
                    .text_size(unit(12.))
                    .w(unit(if compact { 42. } else { 60. }))
                    .child(if compact {
                        format!("{start:04x}")
                    } else {
                        format!("0x{start:04x}")
                    }),
            );
        for ascii in [false, true] {
            let width = if ascii { 8. } else { 18. };
            let mut cells = h_flex()
                .flex_shrink_0()
                .w(unit(width * self.columns as f32))
                .when(ascii, |v| v.ml(unit(if compact { 6. } else { 18. })));
            for (ix, &byte) in bytes.iter().enumerate() {
                let offset = start + ix;
                let selected = state.highlight.contains(&offset);
                let (kind, label) = if ascii {
                    let ch = if byte.is_ascii_graphic() || byte == b' ' {
                        byte as char
                    } else {
                        '.'
                    };
                    ("ascii", ch.to_string())
                } else {
                    ("hex", format!("{byte:02x}"))
                };
                let cursor = self.cursor.clone();
                let record = self.record.clone();
                cells = cells.child(
                    // Base Toggle retains semantic pressed state without the
                    // styled button content wrapper for every single glyph.
                    gpui_kit::base::Toggle::new((kind, offset))
                        .w(unit(width))
                        .h(unit(19.))
                        .flex_shrink_0()
                        .text_size(unit(12.))
                        .text_center()
                        .when(!ascii, |b| b.text_color(cx.theme().foreground))
                        .line_height(unit(19.))
                        .tab_stop(false)
                        .pressed(selected)
                        .when(selected, |b| {
                            b.bg(cx.theme().secondary).text_color(cx.theme().foreground)
                        })
                        .when(focus && state.offset == Some(offset), |b| {
                            b.bg(cx.theme().secondary_active)
                                .text_color(cx.theme().foreground)
                        })
                        .when(!selected && !(focus && state.offset == Some(offset)), |b| {
                            b.hover(|b| {
                                b.bg(cx.theme().list_hover)
                                    .text_color(cx.theme().foreground)
                            })
                            .active(|b| b.bg(cx.theme().list_active))
                        })
                        .child(label)
                        .accessibility_label(format!("{kind} {offset:04X} · {byte:02X}"))
                        .on_change(move |_, _, w, cx| {
                            if let TrafficRecord::Capture(raw) = record.as_ref() {
                                cursor.update(cx, |state, cx| {
                                    state.byte_focus.focus(w, cx);
                                    state.select_byte(offset, raw);
                                    cx.notify();
                                });
                            }
                        }),
                );
            }
            line = line.child(cells);
        }
        line.into_any_element()
    }

    fn pane(&self, tree: bool, raw: &RawTraffic, locale: Locale, cx: &App) -> AnyElement {
        let state = self.cursor.read(cx);
        let (id, scroll, focus, label) = if tree {
            (
                "packet-tree-pane",
                &state.tree,
                &state.tree_focus,
                locale.text("Protocol fields", "协议字段"),
            )
        } else {
            (
                "packet-byte-pane",
                &state.bytes,
                &state.byte_focus,
                "Hex / ASCII",
            )
        };
        let decoder = self.clone();
        let list = if tree {
            let nodes = state.nodes(raw);
            if nodes.is_empty() {
                return empty(locale.text("No decoded layers", "无可解析的协议层"), cx);
            }
            uniform_list("protocol-tree", nodes.len(), move |range, _, cx| {
                range.map(|ix| decoder.tree_node(nodes[ix], cx)).collect()
            })
        } else {
            if raw.raw_bytes.is_empty() {
                return empty(locale.text("No captured bytes", "未捕获到字节"), cx);
            }
            uniform_list(
                "packet-bytes",
                raw.raw_bytes.len().div_ceil(self.columns),
                move |range, w, cx| {
                    range
                        .map(|ix| decoder.byte_line(ix * decoder.columns, w, cx))
                        .collect()
                },
            )
        };
        let keys = self.clone();
        let columns = self.columns;
        let cursor = self.cursor.clone();
        let pane = div()
            .id(id)
            .relative()
            .size_full()
            .min_w_0()
            .min_h_0()
            .role(Role::Group)
            .aria_label(label);
        #[cfg(test)]
        let pane = pane.test_support();
        pane.track_focus(focus)
            .when(!tree, |pane| {
                pane.on_prepaint(move |_, _, cx| {
                    // A row number cannot identify the same byte across a reflow.
                    let state = cursor.read(cx);
                    if state.last_columns.replace(columns) != columns
                        && let Some(offset) = state.offset
                    {
                        state
                            .bytes
                            .scroll_to_item(offset / columns, ScrollStrategy::Nearest);
                    }
                })
            })
            .focus_visible(|v| v.bg(cx.theme().sidebar))
            .on_key_down(move |event, w, cx| {
                if !event.keystroke.modifiers.modified()
                    && let TrafficRecord::Capture(raw) = keys.record.as_ref()
                {
                    keys.cursor.update(cx, |state, cx| {
                        let key = event.keystroke.key.as_str();
                        let handled = if tree {
                            state.move_node(raw, keys.columns, key)
                        } else {
                            state.move_byte(raw, keys.columns, key)
                        };
                        if handled {
                            if tree {
                                state.tree_focus.focus(w, cx)
                            } else {
                                state.byte_focus.focus(w, cx)
                            }
                            cx.stop_propagation();
                            cx.notify();
                        }
                    })
                }
            })
            .child(
                div()
                    .size_full()
                    .pt_2()
                    .child(list.track_scroll(scroll).size_full()),
            )
            .child(Scrollbar::vertical(scroll))
            .into_any_element()
    }
}

fn empty(message: &'static str, cx: &App) -> AnyElement {
    div()
        .p_2()
        .text_xs()
        .text_color(cx.theme().muted_foreground)
        .child(message)
        .into_any_element()
}

impl Packet {
    fn heading(
        &self,
        raw: &RawTraffic,
        wide: bool,
        action_target: FocusHandle,
        selected: Range<usize>,
        cx: &App,
    ) -> impl IntoElement + use<> {
        let locale = self.locale;
        let len = raw.raw_bytes.len();
        let clipped = raw.truncated || (len as u64) < raw.size.max(raw.captured_length);
        let copy = self.record.clone();
        let number = qianlier::model::traffic::record_id(&self.record)
            .and_then(|s| s.rsplit_once('_'))
            .map(|(_, seq)| format!("#{seq}"));
        let bar = h_flex()
            .id("packet-heading")
            .track_focus(&action_target)
            .flex_shrink_0()
            .h(unit(32.))
            .pl(unit(if wide { 12. } else { 8. }))
            .pr_2()
            .gap_2()
            .font_family(cx.theme().mono_font_family.clone())
            .border_b_1()
            .border_color(cx.theme().border);
        #[cfg(test)]
        let bar = bar.test_support();
        bar.when(!wide, |bar| {
            let target = action_target.clone();
            bar.child(
                icon_button(
                    "toggle-details",
                    Glyph::ArrowLeft,
                    locale.text("Back to packets", "返回数据包"),
                )
                .on_click(move |_, w, cx| {
                    target.dispatch_action(&crate::TogglePacketDetail, w, cx)
                }),
            )
        })
        .when_some(number, |v, n| {
            v.child(
                div()
                    .flex_shrink_0()
                    .text_size(unit(12.))
                    .text_color(cx.theme().primary)
                    .font_weight(FontWeight::BOLD)
                    .child(n),
            )
        })
        .child(
            div()
                .id("packet-meta")
                .min_w_0()
                .truncate()
                .text_color(cx.theme().muted_foreground)
                .text_size(unit(12.))
                .child(format!(
                    "{} · {} → {}",
                    raw.protocol, raw.source, raw.destination
                ))
                .tooltip({
                    let info = packet(raw);
                    move |w, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(info.clone()).build(w, cx)
                    }
                }),
        )
        .child(
            div()
                .flex_shrink_0()
                .text_size(unit(12.))
                .text_color(cx.theme().muted_foreground)
                .when(clipped, |d| d.text_color(cx.theme().warning))
                .child(if clipped {
                    format!(
                        "{} {len} / {} B",
                        locale.text("Truncated", "已截断"),
                        raw.size.max(raw.captured_length)
                    )
                } else {
                    format!("{len} B")
                }),
        )
        .when(!selected.is_empty(), |v| {
            v.child(
                div()
                    .flex_shrink_0()
                    .text_size(unit(12.))
                    .text_color(cx.theme().info)
                    .child(format!("0x{:04x} +{}", selected.start, selected.len())),
            )
        })
        .child(div().flex_1().min_w_0())
        .when(len > 0, |v| {
            v.child(
                icon_button("copy-hex", Glyph::Copy, locale.text("Copy hex", "复制 Hex")).on_click(
                    move |_, w, cx| {
                        if let TrafficRecord::Capture(raw) = copy.as_ref() {
                            cx.write_to_clipboard(ClipboardItem::new_string(hex(&raw.raw_bytes)));
                            w.push_notification(
                                locale.text("Packet hex copied", "已复制数据包 Hex"),
                                cx,
                            );
                        }
                    },
                ),
            )
        })
        .when(wide, |v| {
            v.child(
                icon_button(
                    "maximize-packet",
                    Glyph::Maximize,
                    locale.text("Maximize or restore decoder", "最大化或还原解码区"),
                )
                .on_click(move |_, w, cx| {
                    action_target.dispatch_action(&crate::TogglePacketDetail, w, cx)
                }),
            )
        })
    }
}

impl RenderOnce for Packet {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let TrafficRecord::Capture(raw) = self.record.as_ref() else {
            return div().into_any_element();
        };
        let cursor = if let Some(cursor) = self.cursor.as_ref() {
            cursor.cursor.clone()
        } else {
            let record_key = qianlier::model::traffic::record_id(self.record.as_ref())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("cursor:{}", self.cursor_epoch));
            let dataset_key = gpui_kit::ElementId::from(("packet", self.dataset));
            let cursor_key = gpui_kit::ElementId::from((
                dataset_key,
                format!("{}:{record_key}", self.cursor_epoch),
            ));
            w.use_keyed_state((cursor_key, record_key), cx, |_, cx| Cursor::new(cx))
        };
        let split = w.use_keyed_state("packet-columns", cx, |_, _| ResizableState::default());
        let rem = w.rem_size();
        let stacked = w.viewport_size().width < rem * 45. && w.viewport_size().height >= rem * 18.;
        let sizes = split.read(cx).sizes();
        let width = |ix: usize| {
            if stacked {
                (w.viewport_size().width / rem - 2.75) * 16.
            } else {
                sizes.get(ix).map_or(0., |px| *px / rem * 16.)
            }
        };
        let columns = if width(1) >= 510. {
            16
        } else if width(1) >= 270. {
            8
        } else {
            4
        };
        let decoder = Decoder {
            record: self.record.clone(),
            cursor,
            columns,
            tree_width: width(0),
        };
        let selected = decoder.cursor.read(cx).highlight.clone();
        // A pointer click can arrive with focus outside the decoder.
        let target = w.use_keyed_state("packet-actions", cx, |_, cx| cx.focus_handle());

        let panes = if stacked {
            gpui_kit::component::v_resizable("packet-rows")
                .child(
                    resizable_panel()
                        .flex_basis(relative(0.56))
                        .size_range(rem * 4.0..Pixels::MAX)
                        .child(decoder.pane(true, raw, self.locale, cx)),
                )
                .child(
                    resizable_panel()
                        .flex_basis(relative(0.44))
                        .size_range(rem * 3.0..Pixels::MAX)
                        .child(decoder.pane(false, raw, self.locale, cx)),
                )
        } else {
            h_resizable("packet-split")
                .with_state(&split)
                .child(
                    resizable_panel()
                        .flex_basis(relative(0.54))
                        .size_range(rem * 10.5..Pixels::MAX)
                        .child(decoder.pane(true, raw, self.locale, cx)),
                )
                .child(
                    resizable_panel()
                        .flex_basis(relative(0.46))
                        .size_range(rem * 11.25..Pixels::MAX)
                        .child(decoder.pane(false, raw, self.locale, cx)),
                )
        };
        v_flex()
            .size_full()
            .min_w_0()
            .min_h_0()
            .bg(cx.theme().background)
            .child(self.heading(
                raw,
                !Workspace::single_packet_pane(w),
                target.read(cx).clone(),
                selected,
                cx,
            ))
            .child(div().flex_1().min_h_0().min_w_0().child(panes))
            .into_any_element()
    }
}
