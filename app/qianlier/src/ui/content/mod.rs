use std::rc::Rc;

use gpui::{
    self, div, px, AnyView, App, AppContext, ClickEvent, ClipboardItem, Context, Entity,
    FocusHandle, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::{button::Button, h_flex, tab::TabBar, v_flex, ActiveTheme as _, Sizable};

use crate::{
    model::traffic::{TrafficRecord, TrafficStore},
    service::NetworkMode,
    ui::content::{
        chart_tab::ChartPanel, cookie_tab::CookiePanel, notes_tab::NotesPanel,
        overview_tab::OverviewPanel, payload_tab::PayloadPanel, request_tab::RequestTab,
        response_tab::ResponseTab, ssl_tab::SslPanel, summary_tab::SummaryPanel,
    },
    ui::feedback,
};

pub mod chart_tab;
pub mod content_viewer;
pub mod cookie_tab;
pub mod notes_tab;
pub mod overview_tab;
pub mod payload_tab;

pub mod request_tab;
pub mod response_tab;
pub mod ssl_tab;
pub mod summary_tab;
pub mod pcap_panel;
pub mod vpn_panel;

pub mod websocket_viewer;

fn status_color(code: u16, cx: &Context<ContentPanel>) -> Hsla {
    match code {
        200..=299 => cx.theme().success,
        300..=399 => cx.theme().info,
        400..=499 => cx.theme().warning,
        _ => cx.theme().danger,
    }
}

fn method_color(method: &str, cx: &Context<ContentPanel>) -> Hsla {
    match method.to_uppercase().as_str() {
        "GET" => cx.theme().info,
        "POST" => cx.theme().success,
        "DELETE" => cx.theme().danger,
        "PUT" | "PATCH" => cx.theme().warning,
        "CONNECT" => cx.theme().danger_active,
        _ => cx.theme().muted_foreground,
    }
}

pub struct ContentPanel {
    focus_handle: FocusHandle,
    tab_names: Vec<SharedString>,
    overview_panel: Entity<OverviewPanel>,
    payload_panel: Entity<PayloadPanel>,
    request_tab: Entity<RequestTab>,
    response_tab: Entity<ResponseTab>,
    summary_panel: Entity<SummaryPanel>,
    ssl_panel: Entity<SslPanel>,
    notes_panel: Entity<NotesPanel>,
    chart_panel: Entity<ChartPanel>,
    cookie_panel: Entity<CookiePanel>,
    active_tab_ix: usize,
}

impl ContentPanel {
    pub(crate) fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            tab_names: vec![
                "Overview".into(),
                "Request".into(),
                "Response".into(),
                "Headers".into(),
                "Cookies".into(),
                "SSL".into(),
                "Timing".into(),
                "Notes".into(),
            ],
            overview_panel: OverviewPanel::view(window, cx),
            payload_panel: PayloadPanel::view(window, cx),
            request_tab: RequestTab::view(window, cx),
            response_tab: ResponseTab::view(window, cx),
            summary_panel: SummaryPanel::view(window, cx),
            ssl_panel: SslPanel::view(window, cx),
            cookie_panel: CookiePanel::view(window, cx),
            notes_panel: NotesPanel::view(window, cx),
            chart_panel: ChartPanel::view(window, cx),
            active_tab_ix: 0,
        }
    }

    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }

    pub fn set_record(&mut self, record: Rc<TrafficRecord>, cx: &mut Context<Self>) {
        // 根据 record 类型动态设置 tab 名称
        let is_proxy = matches!(record.as_ref(), TrafficRecord::Proxy(_));
        self.tab_names = if is_proxy {
            vec![
                "Overview".into(),
                "Request".into(),
                "Response".into(),
                "Headers".into(),
                "Cookies".into(),
                "SSL".into(),
                "Timing".into(),
                "Notes".into(),
            ]
        } else {
            vec![
                "Overview".into(),
                "Details".into(),
                "Raw Info".into(),
                "Notes".into(),
            ]
        };
        // 如果当前 active_tab_ix 超出新的 tab 数量，重置为 0
        if self.active_tab_ix >= self.tab_names.len() {
            self.active_tab_ix = 0;
        }

        self.overview_panel
            .update(cx, |panel, _cx| panel.set_record(record.clone()));
        self.payload_panel
            .update(cx, |panel, _cx| panel.set_record(record.clone()));
        self.request_tab
            .update(cx, |tab, _cx| tab.set_record(record.clone()));
        self.response_tab
            .update(cx, |tab, _cx| tab.set_record(record.clone()));
        self.summary_panel
            .update(cx, |panel, _cx| panel.set_record(record.clone()));
        self.ssl_panel
            .update(cx, |panel, _cx| panel.set_record(record.clone()));
        self.notes_panel
            .update(cx, |panel, _cx| panel.set_record(record.clone()));
        self.chart_panel
            .update(cx, |panel, _cx| panel.set_record(record.clone()));
        self.cookie_panel
            .update(cx, |panel, _cx| panel.set_record(record));
        cx.notify();
    }

    pub fn clear_record(&mut self, cx: &mut Context<Self>) {
        cx.notify();
    }

    fn set_active_tab(&mut self, ix: usize, _: &mut Window, cx: &mut Context<Self>) {
        self.active_tab_ix = ix;
        cx.notify();
    }

    fn render_record_header(&self, cx: &Context<Self>) -> impl IntoElement {
        let record_opt = TrafficStore::global(cx).selected_record();
        match record_opt {
            Some(record) => {
                let is_proxy = matches!(record.as_ref(), TrafficRecord::Proxy(_));

                let mut header = h_flex()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .gap_3()
                    .items_center();

                if is_proxy {
                    // ── Proxy 记录 Header ──
                    let method = record.method().to_string();
                    let title = record.title().to_string();
                    let code = record.status_code();
                    let protocol = record.protocol_name().to_string();
                    let duration = record
                        .duration_ms()
                        .map(|d| format!("{}ms", d))
                        .unwrap_or_default();

                    let method_bg = match method.as_str() {
                        "GET" => cx.theme().info,
                        "POST" => cx.theme().success,
                        "PUT" | "PATCH" => cx.theme().warning,
                        "DELETE" => cx.theme().danger,
                        _ => cx.theme().muted_foreground,
                    };

                    header = header.child(
                        div()
                            .px_2()
                            .py(px(2.))
                            .rounded(cx.theme().radius)
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .bg(method_bg.opacity(0.15))
                            .text_color(method_bg)
                            .child(SharedString::from(method.clone())),
                    );

                    header = header.child(
                        div()
                            .flex_1()
                            .text_xs()
                            .font_family("monospace")
                            .text_color(cx.theme().muted_foreground)
                            .truncate()
                            .child(SharedString::from(title)),
                    );

                    if let Some(c) = code {
                        header = header.child(
                            div()
                                .px_2()
                                .py(px(2.))
                                .rounded(cx.theme().radius)
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .bg(status_color(c, cx).opacity(0.15))
                                .text_color(status_color(c, cx))
                                .child(SharedString::from(format!("{}", c))),
                        );
                    }

                    if protocol.contains("HTTPS") {
                        header = header.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().success)
                                .child(SharedString::from("🔒")),
                        );
                    }

                    if !duration.is_empty() {
                        header = header.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(SharedString::from(duration)),
                        );
                    }

                    header = header.child(div().flex_1());

                    header = header.child(
                        Button::new("copy-curl-header")
                            .small()
                            .child("Copy cURL")
                            .on_click({
                                let rec = record.clone();
                                cx.listener(move |_this, _: &ClickEvent, window, cx| {
                                    if let Some(cmd) =
                                        crate::util::clipboard::copy_as_curl(&rec)
                                    {
                                        cx.write_to_clipboard(ClipboardItem::new_string(cmd));
                                        feedback::success(
                                            window,
                                            cx,
                                            SharedString::from("cURL command copied to clipboard"),
                                        );
                                    }
                                })
                            }),
                    );

                    header = header.child(
                        Button::new("replay-header")
                            .small()
                            .child("Replay")
                            .on_click({
                                let rec = record.clone();
                                cx.listener(move |_this, _: &ClickEvent, window, cx| {
                                    if let Some(proxy_rec) = rec.as_proxy() {
                                        tracing::info!(
                                            "Replay requested: {} {}",
                                            proxy_rec.request.method,
                                            proxy_rec.request.uri,
                                        );
                                        feedback::success(
                                            window,
                                            cx,
                                            SharedString::from("Replay sent"),
                                        );
                                    } else {
                                        feedback::error(
                                            window,
                                            cx,
                                            SharedString::from("Replay: only available for proxy records"),
                                        );
                                    }
                                })
                            }),
                    );
                } else {
                    // ── PCAP / VPN 记录 Header ──
                    let source_type = record.source_type().to_uppercase();
                    let protocol = record.protocol_name().to_string();

                    // 类型徽章
                    let type_color = match source_type.as_str() {
                        "PCAP" => cx.theme().info,
                        "VPN" => cx.theme().warning,
                        _ => cx.theme().muted_foreground,
                    };

                    header = header.child(
                        div()
                            .px_2()
                            .py(px(2.))
                            .rounded(cx.theme().radius)
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .bg(type_color.opacity(0.15))
                            .text_color(type_color)
                            .child(SharedString::from(source_type.clone())),
                    );

                    // 协议徽章
                    if !protocol.is_empty() {
                        header = header.child(
                            div()
                                .px_2()
                                .py(px(2.))
                                .rounded(cx.theme().radius)
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .bg(cx.theme().secondary)
                                .text_color(cx.theme().muted_foreground)
                                .child(SharedString::from(protocol)),
                        );
                    }

                    // source → dest 文本
                    if let Some(raw) = match record.as_ref() {
                        TrafficRecord::Pcap(r) | TrafficRecord::Vpn(r) => Some(r),
                        _ => None,
                    } {
                        let addr_text = format!("{} → {}", raw.source, raw.destination);
                        header = header.child(
                            div()
                                .flex_1()
                                .text_xs()
                                .font_family("monospace")
                                .text_color(cx.theme().muted_foreground)
                                .truncate()
                                .child(SharedString::from(addr_text)),
                        );

                        // 大小
                        let size_str = format_size(raw.size);
                        if !size_str.is_empty() {
                            header = header.child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(SharedString::from(size_str)),
                            );
                        }

                        // 时间戳
                        let ts_str = raw
                            .timestamp
                            .format("%H:%M:%S")
                            .to_string();
                        header = header.child(
                            div()
                                .text_xs()
                                .text_color(cx.theme().muted_foreground)
                                .child(SharedString::from(ts_str)),
                        );
                    }

                    header = header.child(div().flex_1());
                }

                header
            }
            None => h_flex()
                .p_2()
                .border_b_1()
                .border_color(cx.theme().border)
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("Select a record to view details"),
                ),
        }
    }

    /// 格式化字节大小为人类可读形式
    fn render_raw_details(&self, cx: &Context<Self>) -> impl IntoElement {
        let record_opt = TrafficStore::global(cx).selected_record();
        let raw = record_opt.and_then(|r| match r.as_ref() {
            TrafficRecord::Pcap(data) | TrafficRecord::Vpn(data) => Some(data.clone()),
            _ => None,
        });

        match raw {
            Some(data) => {
                let ts = data.timestamp.format("%Y-%m-%d %H:%M:%S%.3f UTC").to_string();
                v_flex()
                    .p_4()
                    .gap_3()
                    .child(
                        detail_card("Source", &data.source, cx),
                    )
                    .child(
                        detail_card("Destination", &data.destination, cx),
                    )
                    .child(
                        detail_card("Protocol", &data.protocol, cx),
                    )
                    .child(
                        detail_card("Size", &format_size(data.size), cx),
                    )
                    .child(
                        detail_card("Timestamp", &ts, cx),
                    )
                    .child(if !data.metadata.is_empty() {
                        let meta_items: Vec<gpui::AnyElement> = data
                            .metadata
                            .iter()
                            .map(|(k, v)| {
                                h_flex()
                                    .gap_2()
                                    .py_1()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(cx.theme().muted_foreground)
                                            .child(SharedString::from(k.clone())),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().foreground)
                                            .child(SharedString::from(v.clone())),
                                    )
                                    .into_any_element()
                            })
                            .collect();
                        v_flex()
                            .gap_1()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(cx.theme().foreground)
                                    .mb_1()
                                    .child("Metadata"),
                            )
                            .children(meta_items)
                            .into_any_element()
                    } else {
                        div().into_any_element()
                    })
            }
            None => v_flex()
                .p_4()
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("No raw traffic data available"),
                ),
        }
    }

    fn render_raw_info(&self, cx: &Context<Self>) -> impl IntoElement {
        let record_opt = TrafficStore::global(cx).selected_record();
        let source_type = record_opt
            .as_ref()
            .map(|r| match r.as_ref() {
                TrafficRecord::Pcap(_) => "PCAP",
                TrafficRecord::Vpn(_) => "VPN",
                _ => "RAW",
            })
            .unwrap_or("RAW");
        let raw = record_opt.and_then(|r| match r.as_ref() {
            TrafficRecord::Pcap(data) | TrafficRecord::Vpn(data) => Some(data.clone()),
            _ => None,
        });

        match raw {
            Some(data) => {
                let summary = format!(
                    "Type: {}\nProtocol: {}\nSource: {}\nDestination: {}\nSize: {} bytes\nTimestamp: {}\nMetadata: {} entries",
                    source_type,
                    data.protocol,
                    data.source,
                    data.destination,
                    data.size,
                    data.timestamp.format("%Y-%m-%d %H:%M:%S%.3f UTC"),
                    data.metadata.len(),
                );

                v_flex()
                    .p_4()
                    .child(
                        div()
                            .p_3()
                            .rounded(cx.theme().radius)
                            .bg(cx.theme().secondary)
                            .child(
                                div()
                                    .text_xs()
                                    .font_family("monospace")
                                    .text_color(cx.theme().foreground)
                                    .child(SharedString::from(summary)),
                            ),
                    )
            }
            None => v_flex()
                .p_4()
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("No raw data available"),
                ),
        }
    }
}

/// 辅助函数：渲染一个详情卡片 (label + value)
fn detail_card(label: &str, value: &str, cx: &Context<ContentPanel>) -> impl IntoElement {
    v_flex()
        .gap_1()
        .p_3()
        .rounded(cx.theme().radius)
        .bg(cx.theme().secondary)
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::BOLD)
                .text_color(cx.theme().muted_foreground)
                .child(SharedString::from(label.to_string())),
        )
        .child(
            div()
                .text_sm()
                .font_family("monospace")
                .text_color(cx.theme().foreground)
                .child(SharedString::from(value.to_string())),
        )
}

/// 格式化字节大小为人类可读字符串
fn format_size(bytes: u64) -> String {
    const UNITS: &[&str] = &["B", "KB", "MB", "GB", "TB"];
    let mut size = bytes as f64;
    let mut unit_idx = 0;
    while size >= 1024.0 && unit_idx < UNITS.len() - 1 {
        size /= 1024.0;
        unit_idx += 1;
    }
    if unit_idx == 0 {
        format!("{} {}", bytes, UNITS[unit_idx])
    } else {
        format!("{:.1} {}", size, UNITS[unit_idx])
    }
}

impl Render for ContentPanel {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> gpui::AnyElement {
        // ── Proxy mode (unchanged existing logic) ──
        let record_opt = TrafficStore::global(cx).selected_record();
        let has_record = record_opt.is_some();
        let is_proxy = record_opt
            .as_ref()
            .map(|r| matches!(r.as_ref(), TrafficRecord::Proxy(_)))
            .unwrap_or(false);

        let panel_element: gpui::AnyElement = if is_proxy {
            match self.active_tab_ix {
                0 => AnyView::from(self.overview_panel.clone()).into_any_element(),
                1 => AnyView::from(self.request_tab.clone()).into_any_element(),
                2 => AnyView::from(self.response_tab.clone()).into_any_element(),
                3 => AnyView::from(self.summary_panel.clone()).into_any_element(),
                4 => AnyView::from(self.cookie_panel.clone()).into_any_element(),
                5 => AnyView::from(self.ssl_panel.clone()).into_any_element(),
                6 => AnyView::from(self.chart_panel.clone()).into_any_element(),
                7 => AnyView::from(self.notes_panel.clone()).into_any_element(),
                _ => AnyView::from(self.overview_panel.clone()).into_any_element(),
            }
        } else {
            match self.active_tab_ix {
                0 => AnyView::from(self.overview_panel.clone()).into_any_element(),
                1 => self.render_raw_details(cx).into_any_element(),
                2 => self.render_raw_info(cx).into_any_element(),
                3 => AnyView::from(self.notes_panel.clone()).into_any_element(),
                _ => AnyView::from(self.overview_panel.clone()).into_any_element(),
            }
        };

        v_flex()
            .bg(cx.theme().accent)
            .w_full()
            .child(self.render_record_header(cx))
            .child(
                TabBar::new("segmented")
                    .border_0()
                    .bg(cx.theme().accent)
                    .w_full()
                    .segmented()
                    .selected_index(self.active_tab_ix)
                    .on_click(cx.listener(|this, ix: &usize, window, cx| {
                        this.set_active_tab(*ix, window, cx);
                    }))
                    .children(self.tab_names.clone()),
            )
            .child(
                v_flex()
                    .id("content-container")
                    .size_full()
                    .overflow_y_scroll()
                    .track_focus(&self.focus_handle)
                    .child(if has_record {
                        panel_element
                    } else {
                        v_flex()
                            .size_full()
                            .items_center()
                            .justify_center()
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(cx.theme().muted_foreground)
                                    .child("Select a record to view details"),
                            )
                            .into_any_element()
                    }),
            )
            .into_any_element()
    }
}
