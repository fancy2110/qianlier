use std::rc::Rc;

use crate::model::traffic::TrafficRecord;
use gpui::{
    self, div, px, App, AppContext, Context, Entity, FocusHandle, Focusable, FontWeight, Hsla,
    IntoElement, ParentElement, Render, SharedString, Styled, Window,
};
use gpui_component::{h_flex, v_flex, ActiveTheme as _};

pub(super) struct OverviewPanel {
    focus_handle: FocusHandle,
    record: Option<Rc<TrafficRecord>>,
}

impl OverviewPanel {
    fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            record: None,
        }
    }
    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }
    pub fn set_record(&mut self, record: Rc<TrafficRecord>) {
        self.record = Some(record);
    }
}

impl Focusable for OverviewPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

fn method_color(method: &str, cx: &Context<OverviewPanel>) -> Hsla {
    match method.to_uppercase().as_str() {
        "GET" => cx.theme().info,
        "POST" => cx.theme().success,
        "DELETE" => cx.theme().danger,
        "PUT" | "PATCH" => cx.theme().warning,
        "CONNECT" => cx.theme().danger_active,
        _ => cx.theme().muted_foreground,
    }
}

fn status_color(code: u16, cx: &Context<OverviewPanel>) -> Hsla {
    match code {
        200..=299 => cx.theme().success,
        300..=399 => cx.theme().info,
        400..=499 => cx.theme().warning,
        _ => cx.theme().danger,
    }
}

impl Render for OverviewPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let record = self.record.clone();
        let proxy_record = record.as_ref().and_then(|r| r.as_proxy());
        let raw_record = record.as_ref().and_then(|r| match r.as_ref() {
            TrafficRecord::Pcap(raw) | TrafficRecord::Vpn(raw) => Some(raw),
            _ => None,
        });
        let source_type = record.as_ref().map(|r| r.source_type()).unwrap_or("");

        let mut items: Vec<gpui::AnyElement> = Vec::new();

        // Connection status bar
        let (conn_label, conn_bg, conn_fg) = if proxy_record.is_none() && raw_record.is_none() {
            (
                "No Connection",
                cx.theme().muted_foreground,
                cx.theme().muted_foreground,
            )
        } else if proxy_record.is_some() {
            let has_failure = proxy_record
                .and_then(|r| r.response.as_ref())
                .map_or(false, |r| r.status_code >= 400);
            if has_failure {
                (
                    "Connection Failed",
                    cx.theme().danger,
                    cx.theme().danger_foreground,
                )
            } else {
                (
                    "Connection Established",
                    cx.theme().success,
                    cx.theme().success,
                )
            }
        } else {
            ("Packet Captured", cx.theme().info, cx.theme().info)
        };
        items.push(
            h_flex()
                .items_center()
                .gap_2()
                .px_3()
                .py_2()
                .rounded(cx.theme().radius)
                .bg(conn_bg)
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(conn_fg)
                        .child(SharedString::from(conn_label)),
                )
                .into_any_element(),
        );

        if let Some(r) = proxy_record {
            let method = &r.request.method;
            let _host = r.request.host.as_deref().unwrap_or("");
            let _path = &r.request.path;
            let uri = &r.request.uri;
            let code = r.response.as_ref().map(|rsp| rsp.status_code);
            let st = r
                .response
                .as_ref()
                .map(|rsp| rsp.status_text.as_str())
                .unwrap_or("");
            let protocol = &r.metadata.http_version;
            let server = &r.metadata.server_addr;
            let tls = if r.metadata.tls_enabled {
                r.metadata.tls_version.as_deref().unwrap_or("TLS")
            } else {
                "No"
            };

            // Row 1: GENERAL | TIMING
            let mut gen_items: Vec<gpui::AnyElement> = Vec::new();
            gen_items.push(kv("Request URL", uri, cx));
            gen_items.push(kv("Method", method, cx));
            let status_text = code.map_or("—".to_string(), |c| format!("{} {}", c, st));
            gen_items.push(kv("Status Code", &status_text, cx));
            gen_items.push(kv("Remote Address", server, cx));
            gen_items.push(kv("Protocol", protocol, cx));
            gen_items.push(kv("TLS", tls, cx));

            let timing = &r.timing;
            let total_ms = timing.total_duration_ms.unwrap_or(0);

            let connection_ready = timing
                .tls_end
                .or(timing.connect_end)
                .or(timing.dns_end)
                .unwrap_or(timing.start_time);
            let request_sent_ms = timing
                .request_time
                .map(|rt| rt.saturating_sub(connection_ready))
                .unwrap_or(0);

            let bars: Vec<(&str, u64)> = vec![
                ("DNS Lookup", timing.dns_duration_ms().unwrap_or(0)),
                ("TCP Connect", timing.connect_duration_ms().unwrap_or(0)),
                ("TLS Handshake", timing.tls_duration_ms().unwrap_or(0)),
                ("Request Sent", request_sent_ms),
                ("TTFB", timing.ttfb_ms().unwrap_or(0)),
                ("Content Download", timing.transfer_ms().unwrap_or(0)),
            ];
            let max_ms = bars.iter().map(|(_, m)| *m).max().unwrap_or(1).max(1);
            let colors = [
                cx.theme().info,    // DNS
                cx.theme().info,    // TCP
                cx.theme().success, // TLS
                cx.theme().warning, // Request Sent
                cx.theme().warning, // TTFB
                cx.theme().success, // Content Download
            ];
            let timing_content = bars
                .iter()
                .enumerate()
                .map(|(i, (lbl, ms))| {
                    let color = colors[i % colors.len()];
                    let pct = if max_ms > 0 {
                        *ms as f32 / max_ms as f32
                    } else {
                        0.0
                    };
                    let bar_w = (200. * pct).max(1.);
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .w(px(98.))
                                .child(SharedString::from(*lbl)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .h(px(14.))
                                .bg(cx.theme().secondary)
                                .rounded(px(2.))
                                .child(
                                    div().h_full().bg(color).rounded(px(2.)).w(px(bar_w)).child(
                                        div()
                                            .text_xs()
                                            .px_1()
                                            .child(SharedString::from(format!("{}ms", ms))),
                                    ),
                                ),
                        )
                        .into_any_element()
                })
                .collect::<Vec<_>>();

            let total_label = if total_ms > 0 {
                format!("TIMING BREAKDOWN  •  Total: {}ms", total_ms)
            } else {
                "TIMING BREAKDOWN".to_string()
            };
            let timing_card = card_v(&total_label, timing_content, cx);
            let gen_card = card_kv("GENERAL", gen_items, cx);

            items.push(
                h_flex()
                    .gap_3()
                    .child(gen_card)
                    .child(timing_card)
                    .into_any_element(),
            );

            // Row 2: REQUEST HEADERS | RESPONSE HEADERS
            let req_headers = &r.request.headers;
            let mut req_items: Vec<gpui::AnyElement> = Vec::new();
            for (k, vs) in req_headers.iter() {
                for v in vs {
                    let display_value = util::redact::redact_header(k, v);
                    req_items.push(
                        h_flex()
                            .py(px(1.))
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(cx.theme().muted_foreground)
                                    .w(px(110.))
                                    .child(SharedString::from(k.clone())),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_family("monospace")
                                    .text_color(cx.theme().foreground)
                                    .child(SharedString::from(display_value)),
                            )
                            .into_any_element(),
                    );
                }
            }

            let mut resp_items: Vec<gpui::AnyElement> = Vec::new();
            if let Some(resp) = &r.response {
                for (k, vs) in resp.headers.iter() {
                    for v in vs {
                        let display_value = util::redact::redact_header(k, v);
                        resp_items.push(
                            h_flex()
                                .py(px(1.))
                                .gap_2()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(cx.theme().muted_foreground)
                                        .w(px(110.))
                                        .child(SharedString::from(k.clone())),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .font_family("monospace")
                                        .text_color(cx.theme().foreground)
                                        .child(SharedString::from(display_value)),
                                )
                                .into_any_element(),
                        );
                    }
                }
            }

            items.push(
                h_flex()
                    .gap_3()
                    .child(card_v("Request Headers", req_items, cx))
                    .child(card_v("Response Headers", resp_items, cx))
                    .into_any_element(),
            );

            // Row 3: Request Body
            let req_body_text = r
                .request
                .body
                .as_ref()
                .map(|b| match &b.content {
                    proxy::BodyContent::Text(t) => {
                        let t = t.clone();
                        if t.len() > 500 {
                            format!("{}...", &t[..500])
                        } else {
                            t
                        }
                    }
                    _ => "[binary]".into(),
                })
                .unwrap_or_else(|| "[empty]".into());
            let req_body_vec: Vec<gpui::AnyElement> = vec![div()
                .text_xs()
                .font_family("monospace")
                .child(SharedString::from(req_body_text))
                .into_any_element()];
            items.push(card_v("Request Body", req_body_vec, cx).into_any_element());

            // Row 4: Response Body
            let resp_body_text = r
                .response
                .as_ref()
                .and_then(|r| r.body.as_ref())
                .map(|b| match &b.content {
                    proxy::BodyContent::Text(t) => {
                        let t = t.clone();
                        if t.len() > 500 {
                            format!("{}...", &t[..500])
                        } else {
                            t
                        }
                    }
                    _ => "[binary]".into(),
                })
                .unwrap_or_else(|| "[empty]".into());
            let resp_body_vec: Vec<gpui::AnyElement> = vec![div()
                .text_xs()
                .font_family("monospace")
                .child(SharedString::from(resp_body_text))
                .into_any_element()];
            items.push(card_v("Response Body", resp_body_vec, cx).into_any_element());
        }

        if let Some(raw) = raw_record {
            let source_type_label = match source_type {
                "pcap" => "PCAP",
                "vpn" => "VPN",
                _ => "RAW",
            };
            let mut gen_items: Vec<gpui::AnyElement> = Vec::new();
            gen_items.push(kv("Source", &raw.source, cx));
            gen_items.push(kv("Destination", &raw.destination, cx));
            gen_items.push(kv("Protocol", &raw.protocol, cx));
            gen_items.push(kv("Size", &format!("{} bytes", raw.size), cx));
            gen_items.push(kv("Timestamp", &raw.timestamp.to_rfc3339(), cx));
            gen_items.push(kv("Type", source_type_label, cx));
            for (k, v) in &raw.metadata {
                gen_items.push(kv(k, v, cx));
            }
            items.push(
                card_kv(
                    &format!("{} Packet Details", source_type_label),
                    gen_items,
                    cx,
                )
                .into_any_element(),
            );
        }

        v_flex().p_4().size_full().gap_3().children(items)
    }
}

fn kv(label: &str, value: &str, cx: &Context<OverviewPanel>) -> gpui::AnyElement {
    h_flex()
        .py(px(2.))
        .gap_2()
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(cx.theme().muted_foreground)
                .w(px(110.))
                .child(SharedString::from(label.to_owned())),
        )
        .child(
            div()
                .text_xs()
                .font_family("monospace")
                .text_color(cx.theme().foreground)
                .child(SharedString::from(value.to_owned())),
        )
        .into_any_element()
}

fn card_kv(
    title: &str,
    rows: Vec<gpui::AnyElement>,
    cx: &Context<OverviewPanel>,
) -> gpui::AnyElement {
    v_flex()
        .flex_1()
        .p_3()
        .border_1()
        .border_color(cx.theme().border)
        .rounded(cx.theme().radius)
        .bg(cx.theme().background)
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(cx.theme().muted_foreground)
                .mb_2()
                .child(SharedString::from(title.to_owned())),
        )
        .child(v_flex().children(rows))
        .into_any_element()
}

fn card_v(
    title: &str,
    children: Vec<gpui::AnyElement>,
    cx: &Context<OverviewPanel>,
) -> gpui::AnyElement {
    let content = if children.is_empty() {
        vec![div()
            .text_xs()
            .text_color(cx.theme().muted_foreground)
            .child("—")
            .into_any_element()]
    } else {
        children
    };
    v_flex()
        .flex_1()
        .p_3()
        .border_1()
        .border_color(cx.theme().border)
        .rounded(cx.theme().radius)
        .bg(cx.theme().background)
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(cx.theme().muted_foreground)
                .mb_2()
                .child(SharedString::from(title.to_owned())),
        )
        .child(v_flex().children(content))
        .into_any_element()
}
