use std::rc::Rc;

use gpui::{ParentElement, Render, div};

use crate::model::traffic::TrafficRecord;

// HttpRequestContent represents the content of an HTTP request.
//
pub struct HttpRequestContent {
    record: Rc<TrafficRecord>,
}

impl HttpRequestContent {
    pub fn new(record: Rc<TrafficRecord>) -> Self {
        HttpRequestContent { record }
    }
}

impl Render for HttpRequestContent {
    fn render(
        &mut self,
        _window: &mut gpui::Window,
        _cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        div().child("hello, world")
    }
}
