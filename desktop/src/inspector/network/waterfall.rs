use super::*;
use proxy::timing::{Failure, Span};

impl Workspace {
    pub(in crate::inspector) fn waterfall(&self, r: &proxy::TrafficRecord, cx: &Cx) -> AnyElement {
        let mut content = v_flex().px_4().py_3().gap_2().text_xs().min_w_0();
        let n = r.timing.network.as_deref();
        let domain = n
            .and_then(|n| n.host.as_deref())
            .filter(|h| h.parse::<std::net::IpAddr>().is_err())
            .or(r.request.host.as_deref())
            .map(stats::host)
            .unwrap_or("")
            .to_owned();
        let lookup = domain.clone();
        let muted = cx.theme().muted_foreground;
        let connect = r.request.method == "CONNECT";
        let replay = r.metadata.replay_of.is_some();
        let source = if replay {
            self.t("Replay client", "重放客户端")
        } else if connect {
            self.t("CONNECT setup", "CONNECT 建立")
        } else if r.metadata.inspection_mode == Some(proxy::InspectionMode::HttpsMitm) {
            self.t("Decrypted HTTPS", "HTTPS 解密")
        } else {
            self.t("Proxy", "代理")
        };
        content = content.child(
            h_flex()
                .gap_1()
                .flex_wrap()
                .child(
                    div()
                        .flex_1()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(source),
                )
                .child(
                    button("timing-stats", self.t("API stats", "API 统计")).on_click(
                        cx.listener(|s, _, w, cx| s.show_panel(Panel::Stats, None, w, cx)),
                    ),
                )
                .child(
                    button("dns-current", self.t("Look up DNS", "查询 DNS"))
                        .disabled(lookup.is_empty() || lookup.parse::<std::net::IpAddr>().is_ok())
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.show_panel(Panel::Dns, Some(lookup.clone()), w, cx);
                            s.run_lookup(w, cx);
                        })),
                ),
        );
        if let Some(n) = n {
            let scale = n.total.max(1) as f32;
            let connection = match n.reused {
                Some(true) => self.t("Reused / shared", "复用 / 共享"),
                Some(false) => self.t("New connection", "新建连接"),
                None => "—",
            };
            let total = if n.streaming {
                self.t("In progress", "传输中").to_owned()
            } else {
                format!("{} ms", time(Some(n.total)))
            };
            content=content.child(h_flex().gap_2().flex_wrap()
                .child(div().text_base().font_weight(FontWeight::SEMIBOLD).child(total))
                .child(connection).child(n.upstream.clone().unwrap_or_default()))
                .child(div().text_color(muted).child(if connect {self.t("Client TLS handshake or opaque upstream dial only. Excludes relay lifetime.","仅客户端 TLS 握手或透传上游拨号，不含中继时长。")}else if replay{self.t("Replay dispatch to body EOF. Client decoding may apply.","从重放发出至正文读完，客户端可能已解码。")}else{self.t("Proxy handler entry to response ready or stream close. Excludes client rendering.","代理处理开始至响应就绪或流关闭，不含客户端渲染。")}));
            let primary = cx.theme().chart_1;
            let accent = cx.theme().chart_5;
            let band = |color: Hsla, overlap: bool| {
                div().bg(color).when(overlap, |v| {
                    v.border_y_2().border_color(color).bg(cx.theme().muted)
                })
            };
            let danger = cx.theme().danger;
            let missing = self.t("Unseen", "未观测");
            let na = self.t("N/A", "不适用");
            let setup = if n.reused == Some(true) {
                self.t("Reused", "复用")
            } else if n.host.is_none() {
                na
            } else {
                missing
            };
            let track = |label: &'static str,
                         span: Option<Span>,
                         fallback: &'static str,
                         color: Hsla,
                         failure: Option<Failure>| {
                let failed = failure.is_some() && n.failure == failure;
                let overlap = color == accent;
                let color = if failed { danger } else { color };
                let span = span.filter(|s| s.end >= s.start && s.end <= n.total);
                let value = span.map_or_else(|| fallback.to_owned(), |s| time(s.duration()));
                let mut bar = div()
                    .flex_1()
                    .min_w_0()
                    .relative()
                    .h_2p5()
                    .bg(cx.theme().muted)
                    .rounded_sm()
                    .overflow_hidden();
                for tick in [0.25, 0.5, 0.75] {
                    bar = bar.child(
                        div()
                            .absolute()
                            .left(relative(tick))
                            .w_px()
                            .h_full()
                            .bg(cx.theme().border),
                    );
                }
                if let Some(s) = span {
                    bar = bar.child(
                        band(color, overlap)
                            .absolute()
                            .h_full()
                            .left(relative((s.start as f32 / scale).min(0.995)))
                            .w(relative((s.end - s.start) as f32 / scale))
                            .min_w_px(),
                    );
                }
                h_flex()
                    .gap_2()
                    .child(
                        div()
                            .w_24()
                            .child(if failed {
                                format!("× {label}")
                            } else {
                                label.to_owned()
                            })
                            .when(failed, |d| d.text_color(danger)),
                    )
                    .child(bar)
                    .child(
                        div()
                            .w_20()
                            .text_right()
                            .when(failed, |d| d.text_color(danger))
                            .child(value),
                    )
            };
            content = content
                .child(
                    h_flex()
                        .gap_2()
                        .text_color(muted)
                        .child(div().w_24().child(self.t("Stage", "阶段")))
                        .child(
                            h_flex()
                                .flex_1()
                                .justify_between()
                                .child("0")
                                .child("50%")
                                .child("100%"),
                        )
                        .child(div().w_20().text_right().child("ms")),
                )
                .child(track(
                    self.t("Total", "总耗时"),
                    (!n.streaming).then_some(Span {
                        start: 0,
                        end: n.total,
                    }),
                    missing,
                    primary,
                    None,
                ));
            if connect {
                if n.client_tls.is_some() {
                    content = content.child(track(
                        self.t("Client TLS", "客户端 TLS"),
                        n.client_tls,
                        na,
                        accent,
                        Some(Failure::ClientTls),
                    ));
                } else {
                    content = content.child(track(
                        self.t("DNS + TCP", "拨号合计"),
                        n.dial,
                        missing,
                        primary,
                        Some(Failure::Dial),
                    ));
                }
            } else {
                for (title, span) in [
                    (self.t("Req. pause", "请求断点"), n.request_pause),
                    (self.t("Upload delay", "上传限速"), n.upload_delay),
                ] {
                    if span.is_some() {
                        content = content.child(track(title, span, na, accent, None));
                    }
                }
                let literal = n
                    .host
                    .as_ref()
                    .is_some_and(|s| s.parse::<std::net::IpAddr>().is_ok());
                content = content
                    .child(track(
                        "DNS",
                        n.dns,
                        if literal { na } else { setup },
                        primary,
                        Some(Failure::Dns),
                    ))
                    .child(track("TCP", n.tcp, setup, primary, Some(Failure::Tcp)))
                    .child(track(
                        "TLS",
                        n.tls,
                        if !n.https { na } else { setup },
                        primary,
                        Some(Failure::Tls),
                    ))
                    .child(track(
                        self.t("Write request", "请求写入"),
                        n.send,
                        missing,
                        primary,
                        None,
                    ))
                    .child(track(
                        self.t("First read", "等首字节"),
                        n.wait,
                        missing,
                        primary,
                        None,
                    ))
                    .child(track(
                        self.t("To headers", "至响应头"),
                        n.headers,
                        missing,
                        accent,
                        Some(Failure::Upstream),
                    ));
                if n.download_delay.is_some() {
                    content = content.child(track(
                        self.t("Body delay", "下载限速"),
                        n.download_delay,
                        na,
                        accent,
                        None,
                    ));
                }
                content = content.child(track(
                    self.t("Download", "下载"),
                    n.download,
                    if n.download_bytes == Some(0) {
                        na
                    } else {
                        missing
                    },
                    primary,
                    Some(Failure::Download),
                ));
                if n.response_pause.is_some() {
                    content = content.child(track(
                        self.t("Resp. pause", "响应断点"),
                        n.response_pause,
                        na,
                        accent,
                        None,
                    ));
                }
                content=content.child(h_flex().gap_2().flex_wrap().text_color(muted)
                .child(band(primary,false).w_5().h_2p5()).child(self.t("Upstream","上游"))
                .child(band(accent,true).w_5().h_2p5()).child(self.t("Wait or overlap","代理等待或重叠区间"))
                .child(self.t("× Failed · Do not sum","× 失败 · 各行不可相加")))
                    .child(div().text_color(muted).child(self.t("First read starts at the last HTTP/1 write. Headers start at dispatch. HTTP/2 has no per-stream socket timing. Neither measures server work alone.","首字节从 HTTP/1 最后一次写入算起，响应头从发起转发算起。HTTP/2 无逐流套接字计时。两者都含网络开销。")));
            }
            if let Some(f) = n.failure {
                let label = match f {
                    Failure::Dns => "DNS",
                    Failure::Tcp => "TCP",
                    Failure::Tls => "TLS",
                    Failure::Proxy => self.t("Proxy", "代理"),
                    Failure::Upstream => self.t("Upstream exchange", "上游交换"),
                    Failure::ClientTls => self.t("Client TLS", "客户端 TLS"),
                    Failure::Download => self.t("Download", "下载"),
                    Failure::Dial => self.t("Dial", "拨号"),
                };
                content = content.child(div().text_color(danger).child(format!(
                    "{} · {label}  {}",
                    self.t("Failed", "失败"),
                    n.error.as_deref().unwrap_or("")
                )));
            }
            if !connect {
                if n.revalidated {
                    content = content.child(self.t(
                        "Conditional request received 304. No response body transferred.",
                        "条件请求收到 304，未传输响应正文。",
                    ));
                }
                let rate = |bytes: Option<u64>, span: Option<Span>| {
                    let value = bytes
                        .zip(span.and_then(Span::duration))
                        .filter(|(b, d)| *b > 0 && *d > 0)
                        .map(|(b, d)| b.saturating_mul(1_000_000) / d);
                    format!("{} · {}/s", volume(bytes), volume(value))
                };
                let state = |body: Option<&proxy::BodyRecord>| match body {
                    Some(b) if b.truncated => self.t("Truncated", "截断"),
                    Some(_) => self.t("Captured", "已采集"),
                    None => self.t("Missing", "缺失"),
                };
                let down_state = match &r.response {
                    Some(res) if res.transferred_body_size(&r.request.method) == Some(0) => {
                        self.t("No response body", "无响应正文")
                    }
                    Some(res) if !res.body_omitted => state(res.body.as_ref()),
                    _ => self.t("Missing", "缺失"),
                };
                content=content.child(div().pt_2().border_t_1().border_color(cx.theme().border).child(self.t("Upstream body · before content decoding","上游正文 · 内容解码前")))
                    .child(format!("↑ {}    {}",rate(n.upload_bytes,n.send),if n.upload_bytes == Some(0) {self.t("No request body","无请求正文")}else if r.request.body_omitted(){self.t("Missing","缺失")}else{state(r.request.body.as_ref())}))
                    .child(format!("↓ {}    {}",rate(n.download_bytes,n.download),down_state))
                    .child(format!("{}   {}",self.t("Captured response after decoding", "留存响应解码后"),volume(self.ins.tools.decoded)))
                    .child(div().text_color(muted).child(self.t("Body bytes only. Download includes backpressure. Decoded size requires complete identity or bounded gzip content.","只计正文。下载受读取背压影响。解码大小限完整原文或限额内的 gzip。")));
                if !n.server.is_empty() {
                    content = content.child(div().font_weight(FontWeight::SEMIBOLD).child(self.t(
                        "Server-Timing · reported by upstream, may overlap",
                        "Server-Timing · 上游自报，可能重叠",
                    )));
                    for (name, ms) in &n.server {
                        content = content.child(format!("{name}    {ms} ms"));
                    }
                }
            }
            let addresses = n
                .addresses
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join("\n");
            content = content
                .child(
                    div()
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .pt_2()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(self.t("At capture · system resolver", "抓包时 · 系统解析器")),
                )
                .child(format!(
                    "{}    {}",
                    self.t("Target", "目标"),
                    n.host.as_deref().unwrap_or("—")
                ))
                .child(format!(
                    "{}    {}",
                    self.t("Connected IP", "连接 IP"),
                    n.peer.map_or_else(|| "—".into(), |a| a.to_string())
                ));
            if !addresses.is_empty() {
                content = content
                    .child(
                        h_flex()
                            .gap_2()
                            .child(if n.addresses_truncated {
                                self.t("First 32 addresses", "前 32 个地址")
                            } else {
                                self.t("Resolved addresses", "返回地址")
                            })
                            .child(self.copy_result("capture-copy", addresses.clone(), cx)),
                    )
                    .child(addresses);
            }
            content=content.child(div().text_color(muted).child(self.t("System lookup time includes scheduling. DNS packets, cache hits and TTL are unknown.","系统解析耗时包括调度。DNS 报文耗时、缓存命中及 TTL 未知。")));
        } else {
            content = content
                .child(format!(
                    "{}    {}",
                    self.t("Recorded total", "记录总时长"),
                    r.timing
                        .total_duration_ms
                        .map_or_else(|| "—".into(), |ms| format!("{ms} ms"))
                ))
                .child(self.t(
                    "No measured phase offsets. Legacy timestamps can represent complete headers.",
                    "无实测阶段偏移。旧版首字节时间可能代表完整响应头。",
                ))
                .child(div().text_color(muted).child(pretty(&r.timing)));
        }
        div()
            .min_h_0()
            .flex_1()
            .overflow_y_scrollbar()
            .child(content)
            .into_any_element()
    }
}
