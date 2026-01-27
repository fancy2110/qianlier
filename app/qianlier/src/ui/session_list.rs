use std::rc::Rc;

use gpui::{App, Context, Entity, Window};
use gpui_component::{
    IndexPath,
    list::{ListDelegate, ListState},
    tree::{TreeItem, TreeState},
};

use crate::{
    model::{Host, Session},
    ui::session_item::SessionItem,
};

pub struct Filter {
    // Implement filter logic here
}

pub struct SessionList {
    _hosts: Vec<Host>,
    // original sessions include all http/tcp/udp etc connections
    _sessions: Vec<Rc<Session>>,
    // matched session with filter
    _matched_sessions: Vec<Rc<Session>>,
    // selected session, should show details about it in the right panel
    selected_index: Option<IndexPath>,
    // filter for session list
    filter: Option<Filter>,
}

impl SessionList {
    // Implement methods here
    pub fn new(_hosts: Vec<Host>, _sessions: Vec<Rc<Session>>) -> Self {
        Self {
            _hosts,
            _sessions: _sessions.clone(),
            _matched_sessions: _sessions,
            selected_index: None,
            filter: None,
        }
    }
}

impl ListDelegate for SessionList {
    type Item = SessionItem;

    fn sections_count(&self, cx: &gpui::App) -> usize {
        // self._hosts.len()
        1
    }

    fn items_count(&self, section: usize, cx: &gpui::App) -> usize {
        self._matched_sessions.len()
    }

    fn render_item(
        &mut self,
        ix: gpui_component::IndexPath,
        window: &mut gpui::Window,
        cx: &mut Context<ListState<Self>>,
    ) -> Option<Self::Item> {
        let selected = Some(ix) == self.selected_index;
        if let Some(session) = self._matched_sessions.get(ix.row) {
            return Some(SessionItem::new(ix, session.clone(), ix, selected));
        }
        None
    }

    fn load_more(&mut self, window: &mut Window, cx: &mut gpui::Context<ListState<Self>>) {}

    fn set_selected_index(
        &mut self,
        ix: Option<IndexPath>,
        _: &mut Window,
        cx: &mut Context<ListState<Self>>,
    ) {
        self.selected_index = ix;
        cx.notify();
    }
}
