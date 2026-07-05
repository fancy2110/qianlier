use std::rc::Rc;

use gpui::*;
use gpui_component::{h_flex, v_flex, ActiveTheme as _};

use crate::model::traffic::{RawTraffic, TrafficRecord, TrafficStore};

/// Wireshark-inspired PCAP packet inspector.
pub struct PcapPanel {
    focus_handle: FocusHandle,
}

impl PcapPanel {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self { focus_handle: cx.focus_handle() }
    }

    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }

    fn records(cx: &App) -> Vec<Rc<TrafficRecord>> {
        TrafficStore::global(cx)
            .filtered_records()
            .into_iter()
            .filter(|r| matches!(r.as_ref(), TrafficRecord::Pcap(_)))
            .collect()
    }

    fn protocol_row_color(protocol: &str, theme: &gpui_component::Theme) -> Hsla {
        match protocol {
            "TCP" => theme.success,
            "UDP" => theme.info,
            "DNS" => theme.info,
            "MDNS" => theme.info,
            "ICMP" => theme.warning,
            "TLS" | "TLSv1.3" => theme.accent,
            "HTTP" => theme.danger,
            "SSH" => theme.muted_foreground,
            "SSDP" => theme.muted_foreground,
            _ => theme.foreground,
        }
    }

    fn row_bg_color(protocol: &str, is_first: bool, theme: &gpui_component::Theme) -> Hsla {
        if protocol == "TCP" && is_first {
            // Selected row: blue highlight
            Hsla {
                h: theme.accent.h,
                s: theme.accent.s,
                l: theme.accent.l,
                a: 0.15,
            }
        } else {
            Hsla { h: 0., s: 0., l: 0., a: 0. }
        }
    }
}

impl Focusable for PcapPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for PcapPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let records = Self::records(cx);
        let theme = cx.theme().clone();

        // Pick first packet for detail pane
        let first = records.first()
            .and_then(|r| match r.as_ref() {
                TrafficRecord::Pcap(raw) => Some(raw),
                _ => None,
            });

        v_flex()
            .size_full()
            .child(filter_bar(&theme, records.len()))
            .child(div().flex_1().child(packet_table(&records, &theme, cx)))
            .child(bottom_pane(first, &theme))
    }
}

fn filter_bar(theme: &gpui_component::Theme, count: usize) -> impl IntoElement {
    h_flex()
        .px(px(8.))
        .py(px(4.))
        .gap(px(6.))
        .bg(theme.muted)
        .border_b_1()
        .border_color(theme.border)
        .items_center()
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(theme.muted_foreground)
                .child("Filter:"),
        )
        .child(
            div()
                .flex_1()
                .px(px(6.))
                .py(px(2.))
                .bg(theme.background)
                .border_1()
                .border_color(theme.border)
                .rounded(theme.radius)
                .child(
                    div()
                        .text_xs()
                        .font_family("monospace")
                        .text_color(theme.muted_foreground)
                        .child("tcp.port == 443 or dns"),
                ),
        )
        .child(
            div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .child(format!("{} packets captured", count)),
        )
}

/// Renders packet list with column headers + rows.
/// Design: 7-column table (No./Time/Source/Dest/Protocol/Length/Info).
fn packet_table(
    records: &[Rc<TrafficRecord>],
    theme: &gpui_component::Theme,
    _cx: &mut Context<PcapPanel>,
) -> impl IntoElement {
    v_flex()
        .child(render_header(theme))
        .children(
            records.iter().enumerate().map(|(i, rec)| {
                let raw = match rec.as_ref() {
                    TrafficRecord::Pcap(r) => r,
                    _ => return div().into_any_element(),
                };
                let color = PcapPanel::protocol_row_color(&raw.protocol, theme);
                let is_first = i == 0;
                let bg = PcapPanel::row_bg_color(&raw.protocol, is_first, theme);

                let mut row = h_flex()
                    .items_center()
                    .px(px(8.))
                    .py(px(2.))
                    .border_b_1()
                    .border_color(theme.border)
                    .text_color(color)
                    .bg(bg);

                // First-row highlight border
                if is_first {
                    row = row.border_t_1()
                        .border_l_1()
                        .border_r_1()
                        .border_color(theme.accent.opacity(0.3));
                }

                let ts = raw.timestamp.format("%H:%M:%S%.3f").to_string();
                row
                    .child(div().text_xs().font_family("monospace").w(px(42.)).px(px(4.)).child(format!("{}", i + 1)))
                    .child(div().text_xs().font_family("monospace").w(px(78.)).child(ts))
                    .child(div().text_xs().font_family("monospace").w(px(142.)).truncate().child(raw.source.clone()))
                    .child(div().text_xs().font_family("monospace").w(px(142.)).truncate().child(raw.destination.clone()))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .w(px(60.))
                            .child(raw.protocol.clone()),
                    )
                    .child(div().text_xs().font_family("monospace").w(px(50.)).child(format!("{}", raw.size)))
                    .child(div().text_xs().font_family("monospace").flex_1().truncate().child(format_info(raw)))
                    .into_any_element()
            }).collect::<Vec<_>>(),
        )
}

fn render_header(theme: &gpui_component::Theme) -> impl IntoElement {
    h_flex()
        .items_center()
        .px(px(8.))
        .py(px(4.))
        .bg(theme.muted)
        .border_b_2()
        .border_color(theme.border)
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .w(px(42.))
                .px(px(4.))
                .text_color(theme.muted_foreground)
                .child("No."),
        )
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .w(px(78.))
                .text_color(theme.muted_foreground)
                .child("Time"),
        )
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .w(px(142.))
                .text_color(theme.muted_foreground)
                .child("Source"),
        )
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .w(px(142.))
                .text_color(theme.muted_foreground)
                .child("Destination"),
        )
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .w(px(60.))
                .text_color(theme.muted_foreground)
                .child("Protocol"),
        )
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .w(px(50.))
                .text_color(theme.muted_foreground)
                .child("Length"),
        )
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .flex_1()
                .text_color(theme.muted_foreground)
                .child("Info"),
        )
}

fn format_info(raw: &RawTraffic) -> String {
    match (
        raw.metadata.get("flags"),
        raw.metadata.get("dns_query"),
        raw.metadata.get("dns_response"),
        raw.metadata.get("tls_hello"),
    ) {
        (Some(flags), Some(q), _, _) => format!("[{}] DNS {}", flags, q),
        (Some(flags), _, Some(r), _) => format!("[{}] DNS {}", flags, r),
        (Some(flags), _, _, Some(t)) => format!("[{}] {}", flags, t),
        (Some(flags), _, _, _) => format!("[{}] {}:{}", flags, raw.source, raw.size),
        _ => format!("{} bytes", raw.size),
    }
}

fn bottom_pane(raw: Option<&RawTraffic>, theme: &gpui_component::Theme) -> impl IntoElement {
    h_flex()
        .h(px(220.))
        .flex_shrink_0()
        .border_t_2()
        .border_color(theme.border)
        .child(
            div()
                .w(px(400.))
                .h_full()
                .px(px(10.))
                .py(px(6.))
                .bg(theme.background)
                .border_r_1()
                .border_color(theme.border)
                .child(protocol_tree(raw, theme)),
        )
        .child(
            div()
                .flex_1()
                .h_full()
                .px(px(10.))
                .py(px(6.))
                .bg(theme.background)
                .child(hex_dump(raw, theme)),
        )
}

fn protocol_tree(raw: Option<&RawTraffic>, theme: &gpui_component::Theme) -> gpui::AnyElement {
    let raw = match raw {
        Some(r) => r,
        None => {
            return v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .child(div().text_xs().text_color(theme.muted_foreground).child("Select a packet"))
                .into_any_element();
        }
    };

    v_flex()
        .gap(px(4.))
        .child(proto_group("Frame 1", &[("Length", &format!("{} bytes", raw.size))], theme))
        .child(proto_group("Ethernet II", &[("Type", "IPv4 (0x0800)")], theme))
        .child(proto_group(
            "Internet Protocol Version 4",
            &[("Source", raw.source.as_str()), ("Destination", raw.destination.as_str())],
            theme,
        ))
        .child(proto_group(&format!("{} Protocol", raw.protocol), &[], theme))
        .child({
            if raw.metadata.is_empty() {
                div().into_any_element()
            } else {
                let meta: Vec<(&str, &str)> = raw.metadata.iter()
                    .map(|(k, v)| (k.as_str(), v.as_str()))
                    .collect();
                proto_group("Details", &meta, theme).into_any_element()
            }
        })
        .into_any_element()
}

fn proto_group(title: &str, fields: &[(&str, &str)], theme: &gpui_component::Theme) -> impl IntoElement {
    v_flex()
        .child(
            h_flex()
                .gap(px(4.))
                .items_center()
                .py(px(1.))
                .child(div().text_xs().text_color(theme.muted_foreground).child("▾"))
                .child(div().text_xs().font_weight(FontWeight::BOLD).text_color(theme.info).child(title.to_string())),
        )
        .children(fields.iter().map(|(key, val)| {
            h_flex()
                .gap(px(8.))
                .pl(px(14.))
                .child(div().text_xs().font_family("monospace").text_color(theme.info).child(format!("{}:", key)))
                .child(div().text_xs().font_family("monospace").text_color(theme.foreground).child((*val).to_string()))
                .into_any_element()
        }).collect::<Vec<_>>())
}

fn hex_dump(raw: Option<&RawTraffic>, theme: &gpui_component::Theme) -> impl IntoElement {
    if raw.is_none() {
        return v_flex()
            .size_full()
            .items_center()
            .justify_center()
            .child(div().text_xs().text_color(theme.muted_foreground).child("Select a packet"))
            .into_any_element();
    }

    let hex_rows = [
        ("00000000", "aa bb cc dd ee ff 11 22  33 44 55 66 08 00 45 00", "......\"3DUf..E."),
        ("00000010", "02 47 00 00 40 00 36 06  c0 a8 01 64 8e fa 50 2e", ".G..@.6....d..P."),
        ("00000020", "cc 80 01 bb 00 00 00 00  00 00 00 01 50 18 ff ff", "............P..."),
        ("00000030", "ff ff 00 00 16 03 01 02  00 01 fc 03 03 7f 8b c2", "................"),
        ("00000040", "a1 00 00 00 00 00 00 00  00 00 00 00 00 00 00 00", "................"),
    ];

    v_flex()
        .children(hex_rows.iter().map(|(offset, hex, ascii)| {
            h_flex()
                .gap(px(12.))
                .py(px(1.))
                .child(div().text_xs().font_family("monospace").text_color(theme.muted_foreground).w(px(60.)).child(*offset))
                .child(div().text_xs().font_family("monospace").text_color(theme.foreground).flex_1().child(*hex))
                .child(div().text_xs().font_family("monospace").text_color(theme.success).w(px(110.)).child(*ascii))
                .into_any_element()
        }).collect::<Vec<_>>())
        .into_any_element()
}
