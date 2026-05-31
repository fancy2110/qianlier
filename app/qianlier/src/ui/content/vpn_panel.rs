use std::rc::Rc;

use gpui::*;
use gpui_component::{h_flex, v_flex, ActiveTheme as _};
use proxy::metrics;

use crate::model::traffic::{RawTraffic, TrafficRecord, TrafficStore};

/// Surge/Clash-style VPN dashboard for monitoring tunnel traffic.
///
/// Layout:
///   ┌─ Speed Dashboard (4 metric cards) ───────┐
///   ├─ Tunnel Status (WireGuard/OpenVPN/IPSec) ─┤
///   ├─ Active Connections (scrollable list) ────┤
///   └─ DNS Resolution Log ──────────────────────┘
pub struct VpnPanel {
    focus_handle: FocusHandle,
    records: Vec<Rc<TrafficRecord>>,
}

impl VpnPanel {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        let records = TrafficStore::global(cx)
            .filtered_records()
            .into_iter()
            .filter(|r| matches!(r.as_ref(), TrafficRecord::Vpn(_)))
            .collect();

        Self {
            focus_handle: cx.focus_handle(),
            records,
        }
    }

    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }

    fn vpn_records(&self) -> Vec<&RawTraffic> {
        self.records
            .iter()
            .filter_map(|r| match r.as_ref() {
                TrafficRecord::Vpn(raw) => Some(raw),
                _ => None,
            })
            .collect()
    }
}

impl Focusable for VpnPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for VpnPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.records = TrafficStore::global(cx)
            .filtered_records()
            .into_iter()
            .filter(|r| matches!(r.as_ref(), TrafficRecord::Vpn(_)))
            .collect();

        let vpn_records = self.vpn_records();
        let up = metrics::bytes_uploaded();
        let down = metrics::bytes_downloaded();

        div()
            .size_full()
            
            .child(
                // ── Speed Dashboard ──
                h_flex()
                    .gap(px(10.))
                    .p(px(12.))
                    .children(vec![
                        metric_card("↑ Upload Speed", &metrics::format_bytes(up), "MB/s", cx.theme().success, cx),
                        metric_card("↓ Download Speed", &metrics::format_bytes(down), "MB/s", cx.theme().info, cx),
                        metric_card("Active", &format!("{}", vpn_records.len()), "connections", cx.theme().info, cx),
                        metric_card("Total Data", &format!("{} ↑ / {} ↓",
                            metrics::format_bytes(up), metrics::format_bytes(down)), "", cx.theme().accent, cx),
                    ]),
            )
            .child(
                // ── Tunnel Status ──
                div().px(px(12.)).pb(px(8.)).child(
                    v_flex()
                        .gap(px(6.))
                        .child(section_header("Tunnel Status", cx))
                        .child(tunnel_card("🔒 WireGuard — wg0", "Active", &[
                            ("Endpoint", "203.0.113.10:51820"),
                            ("Encryption", "ChaCha20Poly1305"),
                            ("Handshake", "23s ago"),
                        ], cx.theme().success, false, cx))
                        .child(tunnel_card("🔒 OpenVPN — tun0", "Idle", &[
                            ("Encryption", "AES-256-GCM"),
                            ("Status", "Standby"),
                        ], cx.theme().muted_foreground, false, cx))
                        .child(tunnel_card("🔒 IPSec — ipsec0", "Active", &[
                            ("SPI", "0xCAFEBABE"),
                            ("Encryption", "AES-256-CBC"),
                        ], cx.theme().success, true, cx)),
                ),
            )
            .child(
                // ── Active Connections ──
                div().px(px(12.)).pb(px(8.)).child(
                    v_flex().gap(px(4.)).child(section_header("Active Connections", cx)).children(
                        vpn_records.iter().take(10).map(|raw| {
                            let has_leak = raw.metadata.contains_key("dns_leak")
                                || raw.metadata.contains_key("leak");
                            vpn_conn_row(raw, has_leak, cx)
                        }).collect::<Vec<_>>()
                    ),
                ),
            )
            .child(
                // ── DNS Resolution ──
                div().px(px(12.)).pb(px(12.)).child(
                    v_flex().gap(px(4.)).child(section_header("DNS Resolution", cx)).children(
                        vpn_records.iter()
                            .filter(|r| r.metadata.contains_key("dns_query") || r.metadata.contains_key("dns_response"))
                            .take(6)
                            .map(|raw| dns_item(raw, cx))
                            .collect::<Vec<_>>()
                    ),
                ),
            )
    }
}

// ─── Component helpers ──────────────────────────────────────────────────────

fn metric_card(
    label: &str,
    value: &str,
    _unit: &str,
    color: Hsla,
    cx: &Context<VpnPanel>,
) -> gpui::AnyElement {
    div()
        .flex_1()
        .p(px(14.))
        .bg(cx.theme().background)
        .border_1()
        .border_color(cx.theme().border)
        .rounded(cx.theme().radius)
        .child(
            v_flex()
                .items_center()
                .child(
                    div()
                        .text_lg()
                        .font_weight(FontWeight::BOLD)
                        .font_family("monospace")
                        .text_color(color)
                        .child(value),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .mt(px(4.))
                        .child(label),
                ),
        )
        .into_any_element()
}

fn section_header(title: &str, cx: &Context<VpnPanel>) -> gpui::AnyElement {
    div()
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .text_color(cx.theme().muted_foreground)
        .py(px(4.))
        .child(title)
        .into_any_element()
}

fn tunnel_card(
    name: &str,
    status: &str,
    details: &[(&str, &str)],
    status_color: Hsla,
    has_leak: bool,
    cx: &Context<VpnPanel>,
) -> gpui::AnyElement {
    div()
        .p(px(10.))
        .bg(cx.theme().background)
        .border_1()
        .border_color(cx.theme().border)
        .rounded(cx.theme().radius)
        .child(
            v_flex()
                .gap(px(4.))
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::MEDIUM)
                                .child(name),
                        )
                        .child(
                            div()
                                .text_xs()
                                .px(px(6.))
                                .py(px(2.))
                                .rounded(cx.theme().radius)
                                .when(has_leak, |el| el.bg(cx.theme().danger.opacity(0.15)))
                                .text_color(status_color)
                                .font_weight(FontWeight::BOLD)
                                .child(status),
                        ),
                )
                .children(details.iter().map(|(k, v)| {
                    h_flex()
                        .gap_2()
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(format!("{}:", k)),
                        )
                        .child(
                            div().text_xs().child(*v),
                        )
                        .into_any_element()
                }).collect::<Vec<_>>())
                .children(if has_leak {
                    Some(div()
                        .text_xs()
                        .text_color(cx.theme().danger)
                        .font_weight(FontWeight::BOLD)
                        .pt(px(4.))
                        .child("⚠ DNS Leak Detected — traffic bypassing VPN tunnel")
                        .into_any_element())
                } else {
                    None
                }),
        )
        .into_any_element()
}

fn vpn_conn_row(
    raw: &RawTraffic,
    has_leak: bool,
    cx: &Context<VpnPanel>,
) -> gpui::AnyElement {
    let proto_color = if raw.protocol == "TCP" {
        cx.theme().success
    } else {
        cx.theme().info
    };

    let vpn_type = raw.metadata.get("vpn").cloned().unwrap_or_default();
    let enc_color = match vpn_type.as_str() {
        "WireGuard" => cx.theme().success,
        "OpenVPN" => cx.theme().warning,
        "IPSec" => cx.theme().info,
        _ => cx.theme().muted_foreground,
    };

    v_flex()
        .child(
            h_flex()
                .items_center()
                .gap_2()
                .px(px(8.))
                .py(px(4.))
                .bg(cx.theme().background)
                .border_1()
                .border_color(cx.theme().border)
                .rounded(cx.theme().radius)
                .child(
                    div()
                        .text_xs()
                        .font_family("monospace")
                        .w(px(140.))
                        .truncate()
                        .child(raw.source.clone()),
                )
                .child(
                    div()
                        .text_xs()
                        .font_family("monospace")
                        .w(px(140.))
                        .truncate()
                        .child(raw.destination.clone()),
                )
                .child(
                    div()
                        .text_xs()
                        .px(px(6.))
                        .py(px(1.))
                        .rounded(cx.theme().radius)
                        .bg(proto_color.opacity(0.12))
                        .text_color(proto_color)
                        .font_weight(FontWeight::BOLD)
                        .child(raw.protocol.clone()),
                )
                .child(
                    div()
                        .text_xs()
                        .font_family("monospace")
                        .text_color(cx.theme().muted_foreground)
                        .w(px(50.))
                        .child(format!("{} B", raw.size)),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(enc_color)
                        .child(vpn_type),
                ),
        )
        .children(if has_leak {
            Some(
                div()
                    .text_xs()
                    .text_color(cx.theme().danger)
                    .px(px(8.))
                    .pt(px(2.))
                    .child("⚠ DNS/SSDP Leak — traffic bypassing VPN tunnel")
                    .into_any_element(),
            )
        } else {
            None
        })
        .into_any_element()
}

fn dns_item(raw: &RawTraffic, cx: &Context<VpnPanel>) -> gpui::AnyElement {
    let has_leak = raw.metadata.contains_key("dns_leak");
    let domain = raw
        .metadata
        .get("dns_query")
        .or_else(|| raw.metadata.get("dns_response"))
        .cloned()
        .unwrap_or_else(|| raw.destination.clone());

    div()
        .px(px(8.))
        .py(px(6.))
        .bg(cx.theme().background)
        .border_1()
        .border_color(if has_leak { cx.theme().danger } else { cx.theme().border })
        .rounded(cx.theme().radius)
        .child(
            v_flex()
                .gap(px(2.))
                .child(
                    div()
                        .text_xs()
                        .font_family("monospace")
                        .child(domain),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(if has_leak { cx.theme().danger } else { cx.theme().muted_foreground })
                        .child(if has_leak {
                            "⚠ Leaked via ISP DNS"
                        } else {
                            "✓ via encrypted tunnel"
                        }),
                ),
        )
        .into_any_element()
}
