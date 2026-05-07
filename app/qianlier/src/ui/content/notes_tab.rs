use std::rc::Rc;

use gpui::{
    self, App, AppContext, Context, Entity, FocusHandle, Focusable, IntoElement, ParentElement,
    Render, Styled, Window, div,
};
use gpui_component::{ActiveTheme as _, v_flex};

use crate::model::traffic::TrafficRecord;

pub(super) struct NotesPanel {
    focus_handle: FocusHandle,
    record: Option<Rc<TrafficRecord>>,
}

impl NotesPanel {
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
