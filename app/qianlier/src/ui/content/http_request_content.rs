use std::{f64::DIGITS, rc::Rc};

use gpui::{ParentElement, Render, div};

use crate::model::Session;

// HttpRequestContent represents the content of an HTTP request.
//
pub struct HttpRequestContent {
    session: Rc<Session>,
}

impl HttpRequestContent {
    pub fn new(session: Rc<Session>) -> Self {
        HttpRequestContent { session }
    }
}

impl Render for HttpRequestContent {
    fn render(
        &mut self,
        window: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        div().child("hello, world")
    }
}
