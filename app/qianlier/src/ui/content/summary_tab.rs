use std::rc::Rc;

use gpui::{
    self, div, prelude::FluentBuilder as _, px, App, AppContext, Context, Entity, FocusHandle,
    Focusable, FontWeight, IntoElement, ParentElement, Render, SharedString, Styled, Window,
};
use gpui_component::{h_flex, v_flex, ActiveTheme as _};

use crate::model::traffic::TrafficRecord;
use proxy::query::parse_query_string;

pub(super) struct SummaryPanel {
    focus_handle: FocusHandle,
    record: Option<Rc<TrafficRecord>>,
}

impl SummaryPanel {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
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

impl Focusable for SummaryPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for SummaryPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let record = self.record.as_ref().and_then(|r| r.as_proxy());
        v_flex()
            .p_4()
            .size_full()
            .gap_4()
            .child(if let Some(r) = record {
                v_flex()
                    .gap_4()
                    .child(section_header("Request Headers", cx))
                    .child(headers_table(&r.request.headers, cx))
                    .child(maybe_query_params(&r.request.query, cx))
                    .child(section_header("Response Headers", cx))
                    .child(headers_table(
                        &r.response
                            .as_ref()
                            .map(|rsp| &rsp.headers)
                            .cloned()
                            .unwrap_or_default(),
                        cx,
                    ))
            } else {
                div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("No data")
            })
    }
}

fn maybe_query_params(query: &Option<String>, cx: &Context<SummaryPanel>) -> impl IntoElement {
    let empty = Vec::new();
    let pairs = query
        .as_ref()
        .map(|q| parse_query_string(q))
        .unwrap_or(empty);
    if pairs.is_empty() {
        return v_flex().into_any_element();
    }
    let rows: Vec<_> = pairs
        .iter()
        .map(|p| {
            h_flex()
                .gap_4()
                .items_center()
                .py(px(2.))
                .child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(cx.theme().muted_foreground)
                        .w(px(180.))
                        .child(SharedString::from(p.name.clone())),
                )
                .child(
                    div()
                        .text_xs()
                        .font_family("monospace")
                        .child(SharedString::from(p.value.clone())),
                )
        })
        .collect();
    v_flex()
        .gap_1()
        .child(section_header("Query Parameters", cx))
        .child(v_flex().gap_1().children(rows))
        .into_any_element()
}

fn section_header(t: &str, cx: &Context<SummaryPanel>) -> impl IntoElement {
    let title = SharedString::from(t.to_owned());
    div()
        .text_sm()
        .font_weight(FontWeight::BOLD)
        .text_color(cx.theme().foreground)
        .child(title)
}

fn headers_table(
    headers: &std::collections::HashMap<String, Vec<String>>,
    cx: &Context<SummaryPanel>,
) -> impl IntoElement {
    let rows: Vec<_> = headers
        .iter()
        .flat_map(|(name, values)| {
            let n = SharedString::from(name.clone());
            values.iter().map(move |val| {
                let display_value = util::redact::redact_header(name, val);
                let v = SharedString::from(display_value);
                h_flex()
                    .gap_4()
                    .items_center()
                    .py(px(2.))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(cx.theme().muted_foreground)
                            .w(px(180.))
                            .child(n.clone()),
                    )
                    .child(div().text_xs().font_family("monospace").child(v.clone()))
            })
        })
        .collect();
    v_flex().gap_1().children(rows)
}
