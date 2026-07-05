use std::rc::Rc;

use gpui::*;
use gpui_component::{h_flex, v_flex, ActiveTheme as _};

use crate::model::traffic::{RawTraffic, TrafficRecord, TrafficStore};

/// Surge-inspired VPN monitor dashboard.
pub struct VpnPanel {
    focus_handle: FocusHandle,
}

impl VpnPanel {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }

    fn records(cx: &App) -> Vec<Rc<TrafficRecord>> {
        TrafficStore::global(cx)
            .filtered_records()
            .into_iter()
            .filter(|r| matches!(r.as_ref(), TrafficRecord::Vpn(_)))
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
        let vpn_records = Self::records(cx);
        let theme = cx.theme().clone();

        let up: u64 = 2_340_000;
        let down: u64 = 15_600_000;

        div()
            .size_full()
            .child(
                h_flex()
                    .gap(px(10.))
                    .p(px(12.))
                    .child(metric_card("↑ Upload Speed", &format_bytes(up), "MB/s", theme.success, &theme))
                    .child(metric_card("↓ Download Speed", &format_bytes(down), "MB/s", theme.info, &theme))
                    .child(metric_card("Active", &format!("{}", vpn_records.len()), "connections", theme.info, &theme))
                    .child(metric_card(
                        "Total Data",
                        &format!("{} ↑ / {} ↓", format_bytes(up), format_bytes(down)),
                        "",
                        theme.accent,
                        &theme,
                    )),
            )
            .child(
                div().px(px(12.)).pb(px(8.)).child(
                    v_flex()
                        .gap(px(6.))
                        .child(section_header("Tunnel Status", &theme))
                        .child(tunnel_card(
                            "🔒 WireGuard — wg0", "Active",
                            &[("Endpoint", "203.0.113.10:51820"), ("Encryption", "ChaCha20Poly1305"), ("Handshake", "23s ago")],
                            theme.success, false, &theme,
                        ))
                        .child(tunnel_card(
                            "🔒 OpenVPN — tun0", "Idle",
                            &[("Encryption", "AES-256-GCM"), ("Status", "Standby")],
                            theme.muted_foreground, false, &theme,
                        ))
                        .child(tunnel_card(
                            "🔒 IPSec — ipsec0", "Active",
                            &[("SPI", "0xCAFEBABE"), ("Encryption", "AES-256-CBC")],
                            theme.success, true, &theme,
                        )),
                ),
            )
            .child(
                div().px(px(12.)).pb(px(8.)).child(
                    v_flex()
                        .gap(px(4.))
                        .child(section_header("Active Connections", &theme))
                        .children(
                            vpn_records.iter().take(10).map(|rc| {
                                if let TrafficRecord::Vpn(raw) = rc.as_ref() {
                                    let has_leak = raw.metadata.contains_key("dns_leak") || raw.metadata.contains_key("leak");
                                    vpn_conn_row(raw, has_leak, &theme)
                                } else {
                                    div().into_any_element()
                                }
                            }).collect::<Vec<_>>(),
                        ),
                ),
            )
            .child(
                div().px(px(12.)).pb(px(12.)).child(
                    v_flex()
                        .gap(px(4.))
                        .child(section_header("DNS Resolution", &theme))
                        .children(
                            vpn_records.iter()
                                .filter(|rc| {
                                    if let TrafficRecord::Vpn(raw) = rc.as_ref() {
                                        raw.metadata.contains_key("dns_query") || raw.metadata.contains_key("dns_response")
                                    } else { false }
                                })
                                .take(6)
                                .map(|rc| {
                                    if let TrafficRecord::Vpn(raw) = rc.as_ref() {
                                        dns_item(raw, &theme)
                                    } else {
                                        div().into_any_element()
                                    }
                                })
                                .collect::<Vec<_>>(),
                        ),
                ),
            )
    }
}

fn format_bytes(bytes: u64) -> String {
    if bytes >= 1_000_000 {
        format!("{:.1} MB", bytes as f64 / 1_000_000.0)
    } else if bytes >= 1_000 {
        format!("{:.1} KB", bytes as f64 / 1_000.0)
    } else {
        format!("{} B", bytes)
    }
}

fn metric_card(label: &str, value: &str, unit: &str, color: Hsla, theme: &gpui_component::Theme) -> impl IntoElement {
    div()
        .flex_1()
        .p(px(10.))
        .rounded(theme.radius)
        .bg(theme.secondary)
        .border_1()
        .border_color(theme.border)
        .child(
            v_flex()
                .gap(px(4.))
                .child(div().text_xs().text_color(theme.muted_foreground).child(label.to_string()))
                .child(
                    h_flex()
                        .items_baseline()
                        .gap(px(4.))
                        .child(div().text_sm().font_weight(FontWeight::BOLD).text_color(color).child(value.to_string()))
                        .child(div().text_xs().text_color(theme.muted_foreground).child(unit.to_string())),
                ),
        )
}

fn section_header(title: &str, theme: &gpui_component::Theme) -> impl IntoElement {
    div()
        .text_xs()
        .font_weight(FontWeight::BOLD)
        .text_color(theme.muted_foreground)
        .mb(px(4.))
        .child(title.to_string())
}

fn tunnel_card(
    name: &str, status: &str, details: &[(&str, &str)], status_color: Hsla, has_leak: bool, theme: &gpui_component::Theme,
) -> gpui::AnyElement {
    let border_c = if has_leak { theme.danger } else { theme.border };
    let leak_line = if has_leak {
        Some(
            div()
                .text_xs()
                .text_color(theme.danger)
                .font_weight(FontWeight::BOLD)
                .pt(px(4.))
                .child("⚠ DNS Leak Detected — traffic bypassing VPN tunnel")
                .into_any_element(),
        )
    } else {
        None
    };

    div()
        .p(px(8.))
        .rounded(theme.radius)
        .bg(theme.secondary)
        .border_1()
        .border_color(border_c)
        .child(
            v_flex()
                .gap(px(4.))
                .child(
                    h_flex()
                        .justify_between()
                        .items_center()
                        .child(div().text_xs().font_weight(FontWeight::MEDIUM).child(name.to_string()))
                        .child(
                            div()
                                .text_xs()
                                .px(px(6.))
                                .py(px(2.))
                                .rounded(theme.radius)
                                .bg(theme.secondary)
                                .text_color(status_color)
                                .child(status.to_string()),
                        ),
                )
                .children(details.iter().map(|(k, v)| {
                    h_flex()
                        .gap_2()
                        .child(div().text_xs().text_color(theme.muted_foreground).child(format!("{}:", k)))
                        .child(div().text_xs().child((*v).to_string()))
                        .into_any_element()
                }).collect::<Vec<_>>())
                .children(leak_line),
        )
        .into_any_element()
}

fn vpn_conn_row(raw: &RawTraffic, has_leak: bool, theme: &gpui_component::Theme) -> gpui::AnyElement {
    let proto_color = if raw.protocol == "TCP" { theme.success } else { theme.info };
    let vpn_type = raw.metadata.get("vpn_type").cloned().unwrap_or_else(|| raw.protocol.clone());
    let enc_color = match vpn_type.as_str() {
        "WireGuard" => theme.success,
        "OpenVPN" => theme.warning,
        "IPSec" => theme.info,
        _ => theme.muted_foreground,
    };
    let border_c = if has_leak { theme.danger } else { theme.border };
    let leak_line = if has_leak {
        Some(
            div().pt(px(4.)).child(
                div()
                    .text_xs()
                    .text_color(theme.danger)
                    .child("⚠ DNS Leak — bypassing tunnel"),
            ).into_any_element(),
        )
    } else {
        None
    };

    div()
        .px(px(8.))
        .py(px(6.))
        .bg(theme.background)
        .border_1()
        .border_color(border_c)
        .rounded(theme.radius)
        .child(
            h_flex()
                .gap(px(8.))
                .items_center()
                .child(div().text_xs().font_family("monospace").text_color(theme.foreground).w(px(120.)).truncate().child(raw.source.clone()))
                .child(div().text_xs().text_color(theme.muted_foreground).child("→"))
                .child(div().text_xs().font_family("monospace").text_color(theme.foreground).w(px(120.)).truncate().child(raw.destination.clone()))
                .child(div().flex_1())
                .child(
                    div()
                        .text_xs()
                        .px(px(4.))
                        .py(px(1.))
                        .rounded(theme.radius)
                        .bg(theme.muted)
                        .text_color(proto_color)
                        .child(raw.protocol.clone()),
                )
                .child(div().text_xs().text_color(theme.muted_foreground).w(px(50.)).child(format!("{} B", raw.size)))
                .child(div().text_xs().text_color(enc_color).child(vpn_type)),
        )
        .children(leak_line)
        .into_any_element()
}

fn dns_item(raw: &RawTraffic, theme: &gpui_component::Theme) -> gpui::AnyElement {
    let domain = raw.metadata.get("dns_query")
        .or_else(|| raw.metadata.get("dns_response"))
        .cloned()
        .unwrap_or_else(|| "unknown".to_string());
    let has_leak = raw.metadata.contains_key("dns_leak") || raw.metadata.contains_key("leak");
    let resolved_ip = raw.metadata.get("resolved_ip").cloned();
    let border_c = if has_leak { theme.danger } else { theme.border };
    let status = if has_leak {
        "⚠ Leaked via ISP DNS"
    } else if let Some(ref ip) = resolved_ip {
        ip.as_str()
    } else {
        "Resolving..."
    };
    let status_color = if has_leak { theme.danger } else { theme.muted_foreground };

    div()
        .px(px(8.))
        .py(px(6.))
        .bg(theme.background)
        .border_1()
        .border_color(border_c)
        .rounded(theme.radius)
        .child(
            v_flex()
                .gap(px(2.))
                .child(div().text_xs().font_family("monospace").child(domain))
                .child(div().text_xs().text_color(status_color).child(status.to_string())),
        )
        .into_any_element()
}
