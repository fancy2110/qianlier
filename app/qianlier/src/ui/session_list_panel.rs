use std::rc::Rc;

use gpui::{
    div, prelude::FluentBuilder, px, size, App, AppContext, ClickEvent, Context, Div, Edges,
    Entity, EventEmitter, FocusHandle, Focusable, InteractiveElement, IntoElement, ParentElement,
    Pixels, Render, ScrollStrategy, Size, Styled, Subscription, Window,
};
use gpui_component::{
    button::{Button, ButtonGroup, ButtonVariants},
    divider::Divider,
    h_flex,
    list::{List, ListItem, ListState},
    scroll::{Scrollbar, ScrollbarAxis},
    tree::{self, TreeItem, TreeState},
    v_flex, v_virtual_list, ActiveTheme as _, Icon, Selectable, Sizable, StyledExt,
    VirtualListScrollHandle,
};
use icons::IconName;

use crate::{
    model::traffic::TrafficRecord,
    model::traffic::TrafficStore,
    service::Service,
    ui::{device_list::ModePanel, session_list::TrafficList},
};

#[derive(Debug, Clone)]
pub enum TrafficPanelEvent {
    Selected(Rc<TrafficRecord>),
}

pub struct TrafficPanel {
    focus_handle: FocusHandle,
    tree_state: Entity<TreeState>,
    items: Vec<TreeItem>,
    record_list: Entity<ListState<TrafficList>>,
    mode_panel: Entity<ModePanel>,
    selected_record: Option<Rc<TrafficRecord>>,
    _subscriptions: Vec<Subscription>,
    _traffic_task: gpui::Task<()>,
}

impl EventEmitter<TrafficPanelEvent> for TrafficPanel {}

const ITEM_SIZE: Size<Pixels> = size(px(100.), px(30.));

impl TrafficPanel {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = TrafficStore::global(cx);
        let records: Vec<Rc<TrafficRecord>> = store.records().to_vec();
        let items = Self::build_items_from_records(&records);

        let delegate = TrafficList::new(vec![], records);
        let record_list = cx.new(|cx| ListState::new(delegate, window, cx));
        let tree_state = cx.new(|cx| TreeState::new(cx));

        let mut subscriptions = Vec::new();

        let store_sub = cx.observe_global::<TrafficStore>(move |this: &mut TrafficPanel, cx| {
            let store = TrafficStore::global(cx);
            let records: Vec<Rc<TrafficRecord>> = store.records().to_vec();
            this.items = Self::build_items_from_records(&records);
            cx.notify();
        });
        subscriptions.push(store_sub);

        let mut traffic_rx = Service::global(cx).subscribe();
        let traffic_task = cx.spawn(
            async move |weak_self: gpui::WeakEntity<TrafficPanel>, cx: &mut gpui::AsyncApp| {
                while let Ok(record) = traffic_rx.recv().await {
                    if let Some(this) = weak_self.upgrade() {
                        _ = this.update(cx, |_this, cx| {
                            let store = TrafficStore::global_mut(cx);
                            store.add_traffic_record(record);
                            cx.notify();
                        });
                    }
                }
            },
        );

        Self {
            tree_state,
            items,
            focus_handle: cx.focus_handle(),
            record_list,
            mode_panel: cx.new(|cx| ModePanel::new(window, cx)),
            selected_record: None,
            _subscriptions: subscriptions,
            _traffic_task: traffic_task,
        }
    }

    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }

    fn build_items_from_records(records: &[Rc<TrafficRecord>]) -> Vec<TreeItem> {
        records
            .iter()
            .enumerate()
            .map(|(i, record)| {
                let id = format!("record_{}", i);
                let title = record.title().to_string();
                TreeItem::new(id, title)
            })
            .collect()
    }
}

impl Focusable for TrafficPanel {
    fn focus_handle(&self, _: &gpui::App) -> gpui::FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for TrafficPanel {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        let view = cx.entity();
        v_flex()
            .track_focus(&self.focus_handle)
            .size_full()
            .child(
                tree::tree(
                    &self.tree_state,
                    move |ix, entry, _selected, _window, cx| {
                        view.update(cx, |_, cx| {
                            let item = entry.item();
                            let icon: Option<IconName> = if !entry.is_folder() {
                                None
                            } else if entry.depth() == 0 {
                                Some(IconName::Globe)
                            } else {
                                None
                            };

                            ListItem::new(ix)
                                .w_full()
                                .px_3()
                                .pl(px(16.) * entry.depth() + px(12.))
                                .child(if let Some(icon) = icon {
                                    h_flex()
                                        .gap_2()
                                        .child(Icon::new(icon).text_color(cx.theme().blue_light))
                                        .child(item.label.clone())
                                } else {
                                    div().child(item.label.clone())
                                })
                                .on_click(cx.listener({
                                    let item = item.clone();
                                    move |_, _, _window, _| {
                                        println!("Clicked on item: {} ({})", item.label, item.id);
                                    }
                                }))
                        })
                    },
                )
                .border_b_1()
                .border_color(cx.theme().border),
            )
            .child(self.mode_panel.clone())
    }
}
