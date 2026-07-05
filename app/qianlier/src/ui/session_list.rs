use std::rc::Rc;

use gpui::{Context, Window};
use gpui_component::{IndexPath, list::{ListDelegate, ListState}};

use crate::{
    model::{Host, traffic::TrafficRecord},
    ui::session_item::TrafficItem,
};

pub struct Filter {}

pub struct TrafficList {
    _hosts: Vec<Host>,
    _records: Vec<Rc<TrafficRecord>>,
    _matched_records: Vec<Rc<TrafficRecord>>,
    selected_index: Option<IndexPath>,
    filter: Option<Filter>,
}

impl TrafficList {
    pub fn new(_hosts: Vec<Host>, _records: Vec<Rc<TrafficRecord>>) -> Self {
        Self {
            _hosts,
            _records: _records.clone(),
            _matched_records: _records,
            selected_index: None,
            filter: None,
        }
    }
}

impl ListDelegate for TrafficList {
    type Item = TrafficItem;

    fn sections_count(&self, _cx: &gpui::App) -> usize {
        1
    }

    fn items_count(&self, _section: usize, _cx: &gpui::App) -> usize {
        self._matched_records.len()
    }

    fn render_item(
        &mut self,
        ix: gpui_component::IndexPath,
        _window: &mut gpui::Window,
        _cx: &mut Context<ListState<Self>>,
    ) -> Option<Self::Item> {
        let selected = Some(ix) == self.selected_index;
        if let Some(record) = self._matched_records.get(ix.row) {
            return Some(TrafficItem::new(ix, record.clone(), ix, selected));
        }
        None
    }

    fn load_more(&mut self, _window: &mut Window, _cx: &mut gpui::Context<ListState<Self>>) {}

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
