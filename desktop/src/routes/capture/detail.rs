use super::*;
use std::{collections::HashSet, ops::Range};

/// Inspector has already checked the selected ID and the detail generation.
/// Share its one record and discard the interaction state when that generation changes.
pub(crate) fn details(record: Arc<TrafficRecord>, request: u64, locale: Locale) -> AnyElement {
    Packet {
        record,
        request,
        locale,
    }
    .into_any_element()
}

#[derive(IntoElement)]
struct Packet {
    record: Arc<TrafficRecord>,
    request: u64,
    locale: Locale,
}

// Eight columns keep both representations visible at the Inspector minimum.
const COLUMNS: usize = 8;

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

#[derive(Default)]
struct Cursor {
    collapsed: HashSet<usize>,
    node: Option<Node>,
    highlight: Range<usize>,
    tree: UniformListScrollHandle,
    bytes: UniformListScrollHandle,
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

    fn select_node(&mut self, node: Node, raw: &RawTraffic) {
        if node.field.is_none() && !self.collapsed.remove(&node.layer) {
            self.collapsed.insert(node.layer);
        }
        self.node = Some(node);
        self.highlight = node.range(raw);
        if !self.highlight.is_empty() {
            self.bytes
                .scroll_to_item(self.highlight.start / COLUMNS, ScrollStrategy::Center);
        }
    }

    fn select_byte(&mut self, offset: usize, raw: &RawTraffic) {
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

fn tree_node(
    record: &Arc<TrafficRecord>,
    cursor: &Entity<Cursor>,
    node: Node,
    cx: &App,
) -> AnyElement {
    let TrafficRecord::Capture(raw) = record.as_ref() else {
        return div().into_any_element();
    };
    let layer = &raw.layers[node.layer];
    let state = cursor.read(cx);
    let (id, label) = if let Some(ix) = node.field {
        let f = &layer.fields[ix];
        (
            format!("field-{}-{ix}", node.layer),
            format!("{}  {}", f.name, f.value),
        )
    } else {
        let marker = if layer.fields.is_empty() {
            ""
        } else if state.collapsed.contains(&node.layer) {
            "▸ "
        } else {
            "▾ "
        };
        (
            format!("layer-{}", node.layer),
            format!("{marker}{}  {}", layer.name, layer.summary),
        )
    };
    let record = record.clone();
    let cursor = cursor.clone();
    let span = node.range(raw);
    h_flex()
        .h_6()
        .px_1()
        .when(node.field.is_some(), |row| row.pl_5())
        .child(
            Button::new(SharedString::from(id))
                .ghost()
                .small()
                .w_full()
                .selected(state.node == Some(node))
                .toggled(state.node == Some(node))
                .accessibility_label(label.clone())
                .tooltip(label.clone())
                .child(div().flex_1().min_w_0().truncate().child(label))
                .child(
                    div()
                        .text_xs()
                        .child(format!("{:04X} +{}", span.start, span.len())),
                )
                .on_click(move |_, _, cx| {
                    if let TrafficRecord::Capture(raw) = record.as_ref() {
                        cursor.update(cx, |state, cx| {
                            state.select_node(node, raw);
                            cx.notify();
                        });
                    }
                }),
        )
        .into_any_element()
}

fn byte_line(
    record: &Arc<TrafficRecord>,
    cursor: &Entity<Cursor>,
    start: usize,
    cx: &App,
) -> AnyElement {
    let TrafficRecord::Capture(raw) = record.as_ref() else {
        return div().into_any_element();
    };
    let bytes = &raw.raw_bytes[start..(start + COLUMNS).min(raw.raw_bytes.len())];
    let mut line = h_flex()
        .h_6()
        .text_xs()
        .font_family(cx.theme().mono_font_family.clone())
        .child(
            div()
                .w_12()
                .pl_1()
                .text_color(cx.theme().muted_foreground)
                .child(format!("{start:04X}")),
        );
    for ascii in [false, true] {
        let width = if ascii { 1.0 } else { 1.5 };
        let mut cells = h_flex().w(rems(width * COLUMNS as f32));
        for (ix, &byte) in bytes.iter().enumerate() {
            let offset = start + ix;
            let selected = cursor.read(cx).highlight.contains(&offset);
            let (kind, label) = if ascii {
                let ch = if byte.is_ascii_graphic() || byte == b' ' {
                    byte as char
                } else {
                    '.'
                };
                ("ascii", ch.to_string())
            } else {
                ("hex", format!("{byte:02X}"))
            };
            let cursor = cursor.clone();
            let record = record.clone();
            cells = cells.child(
                Button::new((kind, offset))
                    .ghost()
                    .xsmall()
                    .p_0()
                    .w(rems(width))
                    .selected(selected)
                    .toggled(selected)
                    // Fixed-width glyphs fit the cell without Button's ellipsis wrapper.
                    .child(label)
                    .accessibility_label(format!("{kind} {offset:04X} · {byte:02X}"))
                    .on_click(move |_, _, cx| {
                        if let TrafficRecord::Capture(raw) = record.as_ref() {
                            cursor.update(cx, |state, cx| {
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

impl RenderOnce for Packet {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let record = self.record;
        let TrafficRecord::Capture(raw) = record.as_ref() else {
            return div().into_any_element();
        };
        let locale = self.locale;
        let cursor = w.use_keyed_state(("packet", self.request as usize), cx, |_, _| {
            Cursor::default()
        });
        let state = cursor.read(cx);
        let selected = state.highlight.clone();
        let len = raw.raw_bytes.len();
        let clipped = raw.truncated || (len as u64) < raw.size.max(raw.captured_length);
        let mut pane = v_flex()
            .size_full()
            .min_w_0()
            .text_xs()
            .child(div().p_2().child(packet(raw)))
            .when(clipped, |v| {
                v.child(
                    div()
                        .px_2()
                        .text_color(cx.theme().warning)
                        .child(locale.text(
                            "Truncated packet · Only captured bytes are shown",
                            "数据包已截断 · 仅显示已捕获字节",
                        )),
                )
            });
        if raw.layers.is_empty() {
            pane = pane.child(
                div()
                    .px_2()
                    .text_color(cx.theme().muted_foreground)
                    .child(locale.text("No decoded layers", "无可解析的协议层")),
            );
        } else {
            let nodes = state.nodes(raw);
            let record = record.clone();
            let cursor = cursor.clone();
            pane = pane.child(
                uniform_list("protocol-tree", nodes.len(), move |range, _, cx| {
                    range
                        .map(|ix| tree_node(&record, &cursor, nodes[ix], cx))
                        .collect()
                })
                .track_scroll(&state.tree)
                .flex_1()
                .min_h_0(),
            );
        }
        if len == 0 {
            return pane
                .child(
                    div()
                        .p_2()
                        .child(locale.text("No captured bytes", "未捕获到字节")),
                )
                .into_any_element();
        }
        let copy = record.clone();
        pane.child(
            h_flex()
                .bg(cx.theme().muted)
                .px_2()
                .gap_2()
                .child("Hex / ASCII")
                .child(div().flex_1().when(!selected.is_empty(), |d| {
                    d.child(format!("{:04X} +{}", selected.start, selected.len()))
                }))
                .child(
                    button("copy-hex", locale.text("Copy hex", "复制 Hex")).on_click(
                        move |_, w, cx| {
                            if let TrafficRecord::Capture(raw) = copy.as_ref() {
                                cx.write_to_clipboard(ClipboardItem::new_string(hex(
                                    &raw.raw_bytes
                                )));
                                w.push_notification(
                                    locale.text("Packet hex copied", "已复制数据包 Hex"),
                                    cx,
                                );
                            }
                        },
                    ),
                ),
        )
        .child(
            uniform_list(
                "packet-bytes",
                len.div_ceil(COLUMNS),
                move |range, _, cx| {
                    range
                        .map(|ix| byte_line(&record, &cursor, ix * COLUMNS, cx))
                        .collect()
                },
            )
            .track_scroll(&state.bytes)
            .flex_1()
            .min_h_0(),
        )
        .into_any_element()
    }
}
