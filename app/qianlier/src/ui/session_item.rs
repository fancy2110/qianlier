use std::rc::Rc;

use gpui::{ElementId, IntoElement, ParentElement, RenderOnce, Styled, div};
use gpui_component::{ActiveTheme, IndexPath, Selectable, list::ListItem};

use crate::model::traffic::TrafficRecord;

#[derive(IntoElement)]
pub struct TrafficItem {
    record: Rc<TrafficRecord>,
    base: ListItem,
    ix: IndexPath,
    selected: bool,
}

impl TrafficItem {
    pub(super) fn new(
        id: impl Into<ElementId>,
        record: Rc<TrafficRecord>,
        ix: IndexPath,
        selected: bool,
    ) -> Self {
        Self {
            record,
            base: ListItem::new(id),
            ix,
            selected,
        }
    }
}

impl Selectable for TrafficItem {
    fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.selected
    }
}

impl RenderOnce for TrafficItem {
    fn render(self, _window: &mut gpui::Window, cx: &mut gpui::App) -> impl IntoElement {
        let title = if let Some(r) = self.record.as_proxy() {
            let status = r
                .response
                .as_ref()
                .map(|resp| resp.status_code.to_string())
                .unwrap_or_else(|| "…".to_string());
            let host = r.request.host.as_deref().unwrap_or("-");
            format!("{} {} [{}]", r.request.method, host, status)
        } else {
            self.record.title().to_string()
        };
        let bg = if self.is_selected() {
            cx.theme().secondary_active
        } else {
            cx.theme().secondary
        };
        div().bg(bg).child(title)
    }
}
