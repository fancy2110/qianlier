use std::rc::Rc;

use gpui::{ElementId, IntoElement, ParentElement, RenderOnce, Styled, div};
use gpui_component::{ActiveTheme, IndexPath, Selectable, list::ListItem};

use crate::model::Session;

#[derive(IntoElement)]
pub struct SessionItem {
    session: Rc<Session>,
    base: ListItem,
    ix: IndexPath,
    selected: bool,
}

impl SessionItem {
    pub(super) fn new(
        id: impl Into<ElementId>,
        session: Rc<Session>,
        ix: IndexPath,
        selected: bool,
    ) -> Self {
        Self {
            session,
            base: ListItem::new(id),
            ix: ix,
            selected: selected,
        }
    }
}

impl Selectable for SessionItem {
    fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    fn is_selected(&self) -> bool {
        self.selected
    }
}

impl RenderOnce for SessionItem {
    fn render(self, _window: &mut gpui::Window, cx: &mut gpui::App) -> impl IntoElement {
        let session = self.session.as_ref();
        let title = match session {
            Session::Http { title } => title.clone(),
            Session::Traffic(record) => {
                let status = record
                    .response
                    .as_ref()
                    .map(|r| r.status_code.to_string())
                    .unwrap_or_else(|| "…".to_string());
                let host = record.request.host.as_deref().unwrap_or("-");
                format!("{} {} [{}]", record.request.method, host, status)
            }
            Session::Tcp => "Tcp".to_string(),
            Session::Udp => "Udp".to_string(),
        };
        let bg = if self.is_selected() {
            cx.theme().secondary_active
        } else {
            cx.theme().secondary
        };
        div().bg(bg).child(title)
    }
}
