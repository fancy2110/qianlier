use std::rc::Rc;

use gpui::{
    self, div, prelude::FluentBuilder as _, px, App, AppContext, Context, Entity, FocusHandle,
    Focusable, IntoElement, ParentElement, Render, SharedString, Styled, Window,
};
use gpui_component::{v_flex, ActiveTheme as _};

use crate::model::Session;

pub(super) struct NotesPanel {
    focus_handle: FocusHandle,
    session: Option<Rc<Session>>,
}

impl NotesPanel {
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        Self {
            focus_handle: cx.focus_handle(),
            session: None,
        }
    }
    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }
    pub fn set_session(&mut self, session: Rc<Session>) {
        self.session = Some(session);
    }
}

impl Focusable for NotesPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for NotesPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex().p_4().size_full().child(
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("Notes will be available here."),
        )
    }
}
