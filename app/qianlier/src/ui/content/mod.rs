use std::rc::Rc;

use gpui::{
    self, div, px, AnyView, App, AppContext, ClickEvent, ClipboardItem, Context, Entity,
    FocusHandle, FontWeight, Hsla, InteractiveElement, IntoElement, ParentElement, Render,
    SharedString, StatefulInteractiveElement, Styled, Window,
};
use gpui_component::{button::Button, h_flex, tab::TabBar, v_flex, ActiveTheme as _, Sizable};

use crate::{
    model::traffic::TrafficRecord,
    ui::content::{
        chart_tab::ChartPanel, cookie_tab::CookiePanel, notes_tab::NotesPanel,
        overview_tab::OverviewPanel, payload_tab::PayloadPanel, request_tab::RequestTab,
        response_tab::ResponseTab, ssl_tab::SslPanel, summary_tab::SummaryPanel,
    },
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
    record: Option<Rc<TrafficRecord>>,
    active_tab_ix: usize,
}

impl ContentPanel {
    pub(crate) fn new(window: &mut Window, cx: &mut App) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            record: None,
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
        self.record = Some(record.clone());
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
        self.record = None;
        cx.notify();
    }

    fn set_active_tab(&mut self, ix: usize, _: &mut Window, cx: &mut Context<Self>) {
        self.active_tab_ix = ix;
        cx.notify();
    }

    fn render_record_header(&self, cx: &Context<Self>) -> impl IntoElement {
        match &self.record {
            Some(record) => {
                let method = record.method().to_string();
                let title = record.title().to_string();
                let code = record.status_code();
                let protocol = record.protocol_name().to_string();
                let duration = record
                    .duration_ms()
                    .map(|d| format!("{}ms", d))
                    .unwrap_or_default();

                let mut header = h_flex()
                    .px_3()
                    .py_2()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .gap_3()
                    .items_center();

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
                            cx.listener(move |_this, _: &ClickEvent, _window, cx| {
                                if let Some(cmd) = crate::util::clipboard::copy_as_curl(&rec) {
                                    cx.write_to_clipboard(ClipboardItem::new_string(cmd));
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
                            cx.listener(move |_this, _: &ClickEvent, _window, _cx| {
                                if let Some(proxy_rec) = rec.as_proxy() {
                                    tracing::info!(
                                        "Replay requested: {} {}",
                                        proxy_rec.request.method,
                                        proxy_rec.request.uri,
                                    );
                                } else {
                                    tracing::info!("Replay requested for non-proxy record");
                                }
                            })
                        }),
                );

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
}

impl Render for ContentPanel {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        let panel_content: AnyView = match self.active_tab_ix {
            0 => self.overview_panel.clone().into(),
            1 => self.request_tab.clone().into(),
            2 => self.response_tab.clone().into(),
            3 => self.summary_panel.clone().into(),
            4 => self.cookie_panel.clone().into(),
            5 => self.ssl_panel.clone().into(),
            6 => self.chart_panel.clone().into(),
            7 => self.notes_panel.clone().into(),
            _ => self.overview_panel.clone().into(),
        };
        let has_record = self.record.is_some();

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
                        panel_content.into_any_element()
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
    }
}
