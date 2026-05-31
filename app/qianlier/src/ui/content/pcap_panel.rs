use std::rc::Rc;

use gpui::*;
use gpui_component::{h_flex, v_flex, ActiveTheme as _};

use crate::model::traffic::{RawTraffic, TrafficRecord, TrafficStore};

/// Wireshark-inspired three-pane packet inspector for PCAP mode.
///
/// Layout:
///   ┌─ Filter bar ───────────────────────────────────┐
///   │  Packet list (scrollable table)                │
///   ├──────────────────────┬─────────────────────────┤
///   │  Protocol tree       │  Hex dump               │
///   └──────────────────────┴─────────────────────────┘
pub struct PcapPanel {
    focus_handle: FocusHandle,
    selected_index: Option<usize>,
    // Cached records from the store for rendering
    records: Vec<Rc<TrafficRecord>>,
}

impl PcapPanel {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let records = TrafficStore::global(cx)
            .filtered_records()
            .into_iter()
            .filter(|r| matches!(r.as_ref(), TrafficRecord::Pcap(_)))
            .collect();

        Self {
            focus_handle: cx.focus_handle(),
            selected_index: None,
            records,
        }
    }

    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }

    fn selected_record(&self) -> Option<&RawTraffic> {
        self.selected_index
            .and_then(|i| self.records.get(i))
            .and_then(|r| match r.as_ref() {
                TrafficRecord::Pcap(raw) => Some(raw),
                _ => None,
            })
    }
}

impl Focusable for PcapPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for PcapPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // Refresh records from store each frame for reactivity
        self.records = TrafficStore::global(cx)
            .filtered_records()
            .into_iter()
            .filter(|r| matches!(r.as_ref(), TrafficRecord::Pcap(_)))
            .collect();

        let record_count = self.records.len();
        let selected = self.selected_record();

        v_flex()
            .size_full()
            .child(
                // ── Filter bar ──
                h_flex()
                    .px_2()
                    .py(px(4.))
                    .gap_2()
                    .bg(cx.theme().muted)
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .items_center()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(cx.theme().muted_foreground)
                            .child("Filter:"),
                    )
                    .child(
                        div()
                            .flex_1()
                            .px_2()
                            .py(px(2.))
                            .bg(cx.theme().background)
                            .border_1()
                            .border_color(cx.theme().border)
                            .rounded(cx.theme().radius)
                            .child(
                                div()
                                    .text_xs()
                                    .font_family("monospace")
                                    .text_color(cx.theme().muted_foreground)
                                    .child("tcp.port == 443 or dns"),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!("{} packets", record_count)),
                    ),
            )
            .child(
                // ── Packet list (top pane) ──
                div()
                    .flex_1()
                    .overflow_hidden()
                    .child(self.render_packet_list(cx)),
            )
            .child(
                // ── Bottom pane: details + hex ──
                div()
                    .h(px(200.))
                    .flex_shrink_0()
                    .border_t_2()
                    .border_color(cx.theme().border)
                    .child(
                        h_flex().h_full().child(
                            // Protocol tree
                            div()
                                .w(px(360.))
                                .h_full()
                                
                                .px_2()
                                .py_1()
                                .bg(cx.theme().background)
                                .border_r_1()
                                .border_color(cx.theme().border)
                                .child(self.render_protocol_tree(selected, cx)),
                        ).child(
                            // Hex dump
                            div()
                                .flex_1()
                                .h_full()
                                
                                .px_2()
                                .py_1()
                                .bg(cx.theme().background)
                                .child(self.render_hex_dump(selected, cx)),
                        ),
                    ),
            )
    }
}

impl PcapPanel {
    fn render_packet_list(&self, cx: &Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            
            .child({
                let rows: Vec<gpui::AnyElement> = self
                    .records
                    .iter()
                    .enumerate()
                    .map(|(i, rec)| {
                        let raw = match rec.as_ref() {
                            TrafficRecord::Pcap(r) => r,
                            _ => return div().into_any_element(),
                        };

                        let is_selected = self.selected_index == Some(i);
                        let proto_color = protocol_color(raw.protocol.as_str(), cx);

                        h_flex()
                            .items_center()
                            .gap_2()
                            .px_2()
                            .py(px(2.))
                            .border_b_1()
                            .border_color(cx.theme().border)
                            .when(is_selected, |el| {
                                el.bg(cx.theme().accent.opacity(0.15))
                            })
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.selected_index = Some(i);
                                cx.notify();
                            }))
                            .child(
                                // No.
                                div()
                                    .text_xs()
                                    .font_family("monospace")
                                    .text_color(cx.theme().muted_foreground)
                                    .w(px(40.))
                                    .text_align(TextAlign::Right)
                                    .child(format!("{}", i + 1)),
                            )
                            .child(
                                // Time
                                div()
                                    .text_xs()
                                    .font_family("monospace")
                                    .text_color(cx.theme().foreground)
                                    .w(px(80.))
                                    .child(raw.timestamp.format("%H:%M:%S%.3f").to_string()),
                            )
                            .child(
                                // Source
                                div()
                                    .text_xs()
                                    .font_family("monospace")
                                    .text_color(cx.theme().foreground)
                                    .w(px(150.))
                                    .truncate()
                                    .child(raw.source.clone()),
                            )
                            .child(
                                // Destination
                                div()
                                    .text_xs()
                                    .font_family("monospace")
                                    .text_color(cx.theme().foreground)
                                    .w(px(150.))
                                    .truncate()
                                    .child(raw.destination.clone()),
                            )
                            .child(
                                // Protocol badge
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .px(px(4.))
                                    .py(px(1.))
                                    .rounded(cx.theme().radius)
                                    .bg(cx.theme().muted)
                                    .text_color(proto_color)
                                    .w(px(60.))
                                    .child(raw.protocol.clone()),
                            )
                            .child(
                                // Length
                                div()
                                    .text_xs()
                                    .font_family("monospace")
                                    .text_color(cx.theme().muted_foreground)
                                    .w(px(50.))
                                    .text_align(TextAlign::Right)
                                    .child(format!("{}", raw.size)),
                            )
                            .child(
                                // Info
                                div()
                                    .text_xs()
                                    .font_family("monospace")
                                    .text_color(cx.theme().foreground)
                                    .flex_1()
                                    .truncate()
                                    .child(format_info(raw)),
                            )
                            .into_any_element()
                    })
                    .collect();

                div().children(rows)
            })
    }

    fn render_protocol_tree(
        &self,
        raw: Option<&RawTraffic>,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let raw = match raw {
            Some(r) => r,
            None => {
                return v_flex()
                    .size_full()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Select a packet to view protocol details"),
                    )
                    .into_any_element();
            }
        };

        v_flex()
            .gap(px(4.))
            .py_1()
            .child(tree_section("Frame", &[("Length", &format!("{} bytes", raw.size))], cx))
            .child(tree_section("Ethernet II", &[("Type", "IPv4 (0x0800)")], cx))
            .child(tree_section("Internet Protocol", &[
                ("Source", &raw.source),
                ("Destination", &raw.destination),
            ], cx))
            .child(tree_section(
                &format!("{} Protocol", raw.protocol),
                &[],
                cx,
            ))
            .child({
                let meta_items: Vec<(&str, String)> = raw
                    .metadata
                    .iter()
                    .map(|(k, v)| (k.as_str(), v.clone()))
                    .collect();
                if meta_items.is_empty() {
                    div().into_any_element()
                } else {
                    let entries: Vec<(&str, &str)> = meta_items.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
                    tree_section("Metadata", &entries, cx).into_any_element()
                }
            })
            .into_any_element()
    }

    fn render_hex_dump(
        &self,
        raw: Option<&RawTraffic>,
        cx: &Context<Self>,
    ) -> impl IntoElement {
        let raw = match raw {
            Some(r) => r,
            None => {
                return v_flex()
                    .size_full()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Select a packet to view hex dump"),
                    )
                    .into_any_element();
            }
        };

        // Simulated hex dump — real implementation would read raw packet bytes
        let hex_rows: Vec<(String, String, String)> = vec![
            ("0000".into(), "aa bb cc dd ee ff 11 22  33 44 55 66 08 00 45 00".into(), "......\"3DUf..E.".into()),
            ("0010".into(), "02 47 00 00 40 00 36 06  c0 a8 01 64 8e fa 50 2e".into(), ".G..@.6....d..P.".into()),
            ("0020".into(), "cc 80 01 bb 00 00 00 00  00 00 00 01 50 18 ff ff".into(), "............P...".into()),
        ];

        v_flex()
            .py_1()
            .children(hex_rows.iter().map(|(offset, hex, ascii)| {
                h_flex()
                    .gap_3()
                    .py(px(1.))
                    .child(
                        div()
                            .text_xs()
                            .font_family("monospace")
                            .text_color(cx.theme().muted_foreground)
                            .w(px(40.))
                            .child(offset.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_family("monospace")
                            .text_color(cx.theme().foreground)
                            .flex_1()
                            .child(hex.clone()),
                    )
                    .child(
                        div()
                            .text_xs()
                            .font_family("monospace")
                            .text_color(cx.theme().success)
                            .w(px(110.))
                            .child(ascii.clone()),
                    )
            }))
            .into_any_element()
    }
}

// ─── Helpers ────────────────────────────────────────────────────────────────

fn protocol_color(proto: &str, cx: &Context<PcapPanel>) -> Hsla {
    match proto {
        "TCP" => cx.theme().success,
        "UDP" => cx.theme().info,
        "ICMP" => cx.theme().warning,
        "DNS" => cx.theme().info,
        "TLS" | "TLSv1.3" => cx.theme().accent,
        "HTTP" => cx.theme().danger,
        _ => cx.theme().text,
    }
}

fn format_info(raw: &RawTraffic) -> String {
    if let Some(flags) = raw.metadata.get("flags") {
        if let Some(query) = raw.metadata.get("dns_query") {
            format!("[{}] DNS query {}", flags, query)
        } else if let Some(resp) = raw.metadata.get("dns_response") {
            format!("[{}] DNS response {}", flags, resp)
        } else if let Some(tls) = raw.metadata.get("tls_hello") {
            format!("[{}] {}", flags, tls)
        } else {
            format!("[{}] {}:{} → {}", flags, raw.source, raw.protocol, raw.size)
        }
    } else {
        format!("{} bytes — {} → {}", raw.size, raw.source, raw.destination)
    }
}

fn tree_section(
    title: &str,
    fields: &[(&str, &str)],
    cx: &Context<PcapPanel>,
) -> gpui::AnyElement {
    v_flex()
        .child(
            h_flex()
                .gap_1()
                .items_center()
                .py(px(1.))
                .child(div().text_xs().text_color(cx.theme().muted_foreground).child("▾"))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::BOLD)
                        .text_color(cx.theme().info)
                        .child(title),
                ),
        )
        .children(
            if fields.is_empty() {
                vec![]
            } else {
                fields
                    .iter()
                    .map(|(key, val)| {
                        h_flex()
                            .gap_2()
                            .pl(px(14.))
                            .child(
                                div()
                                    .text_xs()
                                    .font_family("monospace")
                                    .text_color(cx.theme().info)
                                    .child(format!("{}:", key)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_family("monospace")
                                    .text_color(cx.theme().foreground)
                                    .child(*val),
                            )
                            .into_any_element()
                    })
                    .collect()
            },
        )
        .into_any_element()
}
