use gpui::*;
use gpui_component::{h_flex, v_flex, ActiveTheme as _};
use proxy::websocket::WsFrame;

/// A UI panel for displaying WebSocket frames captured by the proxy.
pub struct WsFrameViewer {
    focus_handle: FocusHandle,
    frames: Vec<WsFrame>,
}

impl WsFrameViewer {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            frames: Vec::new(),
        }
    }

    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }

    /// Add frames captured from a WebSocket connection.
    pub fn set_frames(&mut self, frames: Vec<WsFrame>, cx: &mut Context<Self>) {
        self.frames = frames;
        cx.notify();
    }
}

impl Focusable for WsFrameViewer {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for WsFrameViewer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.frames.is_empty() {
            return v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .text_sm()
                        .text_color(cx.theme().muted_foreground)
                        .child("No WebSocket frames captured"),
                )
                .into_any_element();
        }

        let sent_count = self.frames.iter().filter(|f| f.from_client).count();
        let recv_count = self.frames.len() - sent_count;

        v_flex()
            .size_full()
            .child(
                // Summary header
                h_flex()
                    .px_3()
                    .py_2()
                    .gap_3()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .items_center()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .child(format!("{} frames", self.frames.len())),
                    )
                    .child(div().text_xs().text_color(cx.theme().border).child("|"))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().info)
                            .child(format!("↑ {} sent", sent_count)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!("↓ {} received", recv_count)),
                    ),
            )
            .child(
                // Frame list
                div()
                    .flex_1()
                    .children(self.frames.iter().map(|frame| {
                        let direction_color = if frame.from_client {
                            cx.theme().info
                        } else {
                            cx.theme().muted_foreground
                        };
                        let arrow = if frame.from_client { "↑" } else { "↓" };

                        h_flex()
                            .px_3()
                            .py(px(4.))
                            .gap_2()
                            .items_center()
                            .border_b_1()
                            .border_color(cx.theme().border)
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(direction_color)
                                    .font_weight(FontWeight::BOLD)
                                    .child(format!("{} #{}", arrow, frame.sequence)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .px(px(4.))
                                    .py(px(1.))
                                    .rounded(cx.theme().radius)
                                    .bg(cx.theme().secondary)
                                    .text_color(cx.theme().foreground)
                                    .child(format!("{}", frame.opcode_label)),
                            )
                            .child(div().flex_1())
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(format!("{} B", frame.payload_len)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .truncate()
                                    .max_w(px(400.))
                                    .text_color(cx.theme().foreground)
                                    .child(frame.payload_preview.clone()),
                            )
                    })),
            )
            .into_any_element()
    }
}
