use std::rc::Rc;

use crate::model::traffic::TrafficRecord;
use gpui::{
    self, div, px, App, AppContext, Context, Entity, FocusHandle, Focusable, FontWeight, Hsla,
    IntoElement, ParentElement, Render, SharedString, Styled, Window,
};
use gpui_component::{h_flex, v_flex, ActiveTheme as _};
use proxy::waterfall::build_waterfall;

pub(super) struct ChartPanel {
    focus_handle: FocusHandle,
    record: Option<Rc<TrafficRecord>>,
}

impl ChartPanel {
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

impl Focusable for ChartPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

const BAR_MAX_WIDTH: f32 = 560.;

fn timing_bar(
    label: String,
    value_ms: u64,
    total_ms: u64,
    color: Hsla,
    cx: &Context<ChartPanel>,
) -> gpui::Div {
    let pct = if total_ms > 0 {
        (value_ms as f32 / total_ms as f32 * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };
    let bar_w = (BAR_MAX_WIDTH * pct / 100.0).max(2.0);
    let label_clone = label.clone();

    v_flex()
        .gap_1()
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(SharedString::from(label_clone)),
        )
        .child(
            h_flex()
                .w(px(BAR_MAX_WIDTH))
                .h(px(18.))
                .rounded(cx.theme().radius)
                .bg(cx.theme().muted)
                .child(
                    div()
                        .h_full()
                        .w(px(bar_w))
                        .rounded(cx.theme().radius)
                        .bg(color),
                ),
        )
        .child(
            div()
                .text_xs()
                .font_family("monospace")
                .text_color(cx.theme().foreground)
                .child(SharedString::from(format!("{}ms / {:.0}%", value_ms, pct))),
        )
}

fn tbar(
    label: &str,
    value_ms: u64,
    total_ms: u64,
    color: Hsla,
    cx: &Context<ChartPanel>,
) -> gpui::Div {
    timing_bar(label.to_string(), value_ms, total_ms, color, cx)
}

impl Render for ChartPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let record = self.record.as_ref().and_then(|r| r.as_proxy());

        let timing = record.map(|r| &r.timing);
        let total_ms = timing.and_then(|t| t.total_duration_ms).unwrap_or(0);
        let start_time = timing.map(|t| t.start_time).unwrap_or(0);
        let request_ms = timing.and_then(|t| t.request_time).unwrap_or(0);
        let response_ms = timing.and_then(|t| t.response_time).unwrap_or(0);
        let end_ms = timing.and_then(|t| t.end_time).unwrap_or(0);

        let has_timing = total_ms > 0;

        let mut items: Vec<gpui::AnyElement> = Vec::new();

        if has_timing {
            let duration_text = if total_ms >= 1000 {
                SharedString::from(format!("{:.2}s", total_ms as f64 / 1000.0))
            } else {
                SharedString::from(format!("{}ms", total_ms))
            };

            items.push(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(label_text("Total", cx))
                    .child(
                        div()
                            .text_lg()
                            .font_weight(FontWeight::BOLD)
                            .text_color(cx.theme().foreground)
                            .font_family("monospace")
                            .child(duration_text),
                    )
                    .into_any_element(),
            );

            let connect_ms = request_ms.saturating_sub(start_time);
            let _wait_ms = if request_ms > 0 && response_ms > 0 {
                response_ms.saturating_sub(request_ms)
            } else {
                0
            };
            let _resp_ms = if response_ms > 0 && end_ms > 0 {
                end_ms.saturating_sub(response_ms)
            } else if end_ms > 0 {
                end_ms.saturating_sub(start_time)
            } else {
                0
            };

            let has_phases = request_ms > 0 || response_ms > 0;

            if has_phases {
                items.push(section_title("Request Timeline", cx).into_any_element());

                if request_ms > 0 {
                    items.push(
                        tbar(
                            "Connect / DNS",
                            connect_ms,
                            total_ms,
                            cx.theme().warning,
                            cx,
                        )
                        .into_any_element(),
                    );
                }

                if request_ms > 0 && response_ms > 0 {
                    items.push(
                        tbar(
                            "Request Send",
                            response_ms.saturating_sub(request_ms),
                            total_ms,
                            cx.theme().info,
                            cx,
                        )
                        .into_any_element(),
                    );
                }

                if end_ms > response_ms && response_ms > 0 {
                    items.push(
                        tbar(
                            "Wait (TTFB)",
                            end_ms.saturating_sub(response_ms),
                            total_ms,
                            cx.theme().warning,
                            cx,
                        )
                        .into_any_element(),
                    );
                }

                if end_ms > response_ms && response_ms > 0 {
                    items.push(
                        tbar(
                            "Response Receive",
                            end_ms.saturating_sub(response_ms),
                            total_ms,
                            cx.theme().success,
                            cx,
                        )
                        .into_any_element(),
                    );
                }
            } else {
                items.push(section_title("Request Timeline", cx).into_any_element());
                items.push(
                    tbar("Total Duration", total_ms, total_ms, cx.theme().info, cx)
                        .into_any_element(),
                );

                let connect_est = (total_ms as f64 * 0.15) as u64;
                let request_est = (total_ms as f64 * 0.10) as u64;
                let wait_est = (total_ms as f64 * 0.50) as u64;
                let response_est = (total_ms as f64 * 0.25) as u64;

                items.push(
                    div()
                        .text_xs()
                        .text_color(cx.theme().muted_foreground)
                        .child("Estimated breakdown (no phase timing data)")
                        .into_any_element(),
                );

                items.push(
                    tbar(
                        "→ DNS/Connect",
                        connect_est,
                        total_ms,
                        cx.theme().warning,
                        cx,
                    )
                    .into_any_element(),
                );
                items.push(
                    tbar("→ Request Send", request_est, total_ms, cx.theme().info, cx)
                        .into_any_element(),
                );
                items.push(
                    tbar("→ Wait (TTFB)", wait_est, total_ms, cx.theme().warning, cx)
                        .into_any_element(),
                );
                items.push(
                    tbar(
                        "→ Response Receive",
                        response_est,
                        total_ms,
                        cx.theme().success,
                        cx,
                    )
                    .into_any_element(),
                );
            }

            if let Some(timing) = timing {
                let waterfall_bars = build_waterfall(timing);
                if !waterfall_bars.is_empty() {
                    items.push(section_title("Waterfall", cx).into_any_element());
                    for bar in &waterfall_bars {
                        let color = match bar.color {
                            "#8B5CF6" => cx.theme().info,
                            "#F59E0B" => cx.theme().warning,
                            "#EF4444" | "#10B981" => cx.theme().success,
                            "#3B82F6" => cx.theme().info,
                            _ => cx.theme().muted_foreground,
                        };
                        items.push(
                            tbar(bar.label, bar.duration_ms, total_ms, color, cx)
                                .into_any_element(),
                        );
                    }
                }
            }

            items.push(section_title("Timing Details", cx).into_any_element());

            let metrics = vec![
                (
                    "Start Time",
                    SharedString::from(format!("{}ms", start_time)),
                ),
                (
                    "Total Duration",
                    SharedString::from(format!("{}ms", total_ms)),
                ),
                (
                    "Request Sent",
                    if request_ms > 0 {
                        SharedString::from(format!("{}ms", request_ms))
                    } else {
                        SharedString::from("N/A")
                    },
                ),
                (
                    "Response Start",
                    if response_ms > 0 {
                        SharedString::from(format!("{}ms", response_ms))
                    } else {
                        SharedString::from("N/A")
                    },
                ),
                (
                    "End Time",
                    if end_ms > 0 {
                        SharedString::from(format!("{}ms", end_ms))
                    } else {
                        SharedString::from("N/A")
                    },
                ),
            ];

            for (label, value) in metrics {
                items.push(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(label_text(label, cx))
                        .child(
                            div()
                                .text_sm()
                                .font_family("monospace")
                                .text_color(cx.theme().foreground)
                                .child(value),
                        )
                        .into_any_element(),
                );
            }
        }

        v_flex()
            .p_4()
            .size_full()
            .gap_4()
            .child(
                div()
                    .text_lg()
                    .font_weight(FontWeight::BOLD)
                    .text_color(cx.theme().foreground)
                    .child("Request Timing Chart"),
            )
            .child(v_flex().gap_4().children(if has_timing {
                items
            } else {
                vec![div()
                    .text_sm()
                    .text_color(cx.theme().muted_foreground)
                    .child("No timing data available for this session")
                    .into_any_element()]
            }))
    }
}

fn section_title(text: &str, cx: &Context<ChartPanel>) -> impl IntoElement {
    div()
        .pt_2()
        .text_sm()
        .font_weight(FontWeight::MEDIUM)
        .text_color(cx.theme().muted_foreground)
        .child(SharedString::from(text.to_owned()))
}

fn label_text(text: &str, cx: &Context<ChartPanel>) -> impl IntoElement {
    div()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(cx.theme().muted_foreground)
        .w(px(120.))
        .child(SharedString::from(text.to_owned()))
}
