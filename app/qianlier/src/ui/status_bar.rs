use std::rc::Rc;

use crate::{ActiveTheme, IconName, h_flex};
use gpui::{
    Action, AnyElement, App, AppContext, Div, Edges, Element, ElementId, Entity, FocusHandle,
    Focusable, Hsla, IntoElement, ParentElement, Pixels, Render, RenderOnce, Stateful, Style,
    Styled, VisualContext, Window, div, prelude::FluentBuilder as _, px, relative,
};
use gpui_component::{StyledExt, indigo_500, tag::Tag};
use lsp_types::lsif::Edge;

pub const STATUS_BAR_HEIGHT: Pixels = px(28.);

/// StatusBar displays the current program running status at the bottom of the window.
///
/// It provides a customizable bar where you can add status indicators, messages,
/// and interactive elements to inform users about the current state of the application.
pub struct StatusBar {
    focus_handle: FocusHandle,
}

impl StatusBar {
    pub(crate) fn new(window: &mut Window, cx: &mut App) -> Self {
        // delegate.extend_more(100);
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
            .w_full()
            .bg(cx.theme().sidebar_accent)
            .paddings(Edges::all(px(5.0)))
            .items_center()
            .justify_between()
            .gap_2()
            .child(div().child("https://www.baidu.com"))
            .child(
                h_flex()
                    .justify_end()
                    .child(Tag::info().outline().child("Recording")),
            )
    }

    // fn render(self, window: &mut gpui::Window, cx: &mut App) -> impl IntoElement {
    //     div().w_full().bg(cx.theme().sidebar_accent).child("bottom")
    // }
}
