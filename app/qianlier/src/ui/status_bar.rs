use gpui::{
    App, AppContext as _, Entity, FocusHandle, Focusable, IntoElement, ParentElement, Pixels,
    Render, Styled, Window, div, px,
};
use gpui_component::{ActiveTheme as _, h_flex, tag::Tag};

pub const STATUS_BAR_HEIGHT: Pixels = px(28.);

/// StatusBar displays the current program running status at the bottom of the window.
///
/// It provides a customizable bar where you can add status indicators, messages,
/// and interactive elements to inform users about the current state of the application.
pub struct StatusBar {
    focus_handle: FocusHandle,
}

impl StatusBar {
    pub(crate) fn new(_window: &mut Window, cx: &mut App) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }
}

impl Focusable for StatusBar {
    fn focus_handle(&self, _: &gpui::App) -> gpui::FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for StatusBar {
    fn render(&mut self, _: &mut Window, cx: &mut gpui::Context<Self>) -> impl IntoElement {
        h_flex()
            .flex_auto()
            .w_full()
            .bg(cx.theme().sidebar_accent)
            .px_2()
            .py(px(4.))
            .items_center()
            .justify_between()
            .gap_2()
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("Ready"),
            )
            .child(Tag::info().outline().child("Recording"))
    }
}
