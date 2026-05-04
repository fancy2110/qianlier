use std::{ops::Range, rc::Rc};

use gpui::{
    App, AppContext, ClickEvent, Context, Div, Edges, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement, IntoElement, ParentElement, Pixels, Render, ScrollStrategy, Size, Styled,
    Subscription, Window, div, prelude::FluentBuilder, px, size,
};
use gpui_component::{
    ActiveTheme as _, Icon, Selectable, Sizable, StyledExt, VirtualListScrollHandle,
    button::{Button, ButtonGroup, ButtonVariants},
    divider::Divider,
    h_flex,
    list::{List, ListItem, ListState},
    scroll::{Scrollbar, ScrollbarAxis},
    tree::{self, TreeItem, TreeState},
    v_flex, v_virtual_list,
};
use icons::IconName;

use crate::{
    model::Session,
    ui::{device_list::ModePanel, session_list::SessionList},
};

/// SessionPanel is a panel that displays a list of sessions.
/// include the basic functionality of a panel.
/// 1. show the list of sessions
/// 2. allow user filt session with keyword

#[derive(Debug, Clone)]
pub enum SessionPanelEvent {
    Selected(Rc<Session>),
}

pub struct SessionPanel {
    focus_handle: FocusHandle,
    tree_state: Entity<TreeState>,
    items: Vec<TreeItem>,
    session_list: Entity<ListState<SessionList>>,
    mode_panel: Entity<ModePanel>,
    selected_session: Option<Rc<Session>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SessionPanelEvent> for SessionPanel {}

const ITEM_SIZE: Size<Pixels> = size(px(100.), px(30.));

impl SessionPanel {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let items = (0..5000)
            .map(|i| {
                Rc::new(Session::Http {
                    title: format!("Item {}", i),
                })
            })
            .collect::<Vec<_>>();

        let delegate = SessionList::new(vec![], items);
        // delegate.extend_more(100);

        let session_list = cx.new(|cx| ListState::new(delegate, window, cx));
        let tree_state = cx.new(|cx| TreeState::new(cx));

        Self::load_sessions(tree_state.clone(), cx);

        Self {
            tree_state,
            items: vec![],
            focus_handle: cx.focus_handle(),
            session_list,
            mode_panel: cx.new(|cx| ModePanel::new(window, cx)),
            selected_session: None,
            _subscriptions: vec![],
        }
    }

    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }

    fn load_sessions(state: Entity<TreeState>, cx: &mut Context<Self>) {
        cx.spawn(async move |weak_self, cx| {
            let items = build_file_items(100, true);
            _ = state.update(cx, |state, cx| {
                state.set_items(items.clone(), cx);
            });

            _ = weak_self.update(cx, |this, cx| {
                this.items = items;
                cx.notify();
            })
        })
        .detach();
    }
}

impl Focusable for SessionPanel {
    fn focus_handle(&self, _: &gpui::App) -> gpui::FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for SessionPanel {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        cx: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        let view = cx.entity();
        v_flex()
            .track_focus(&self.focus_handle)
            // .on_action(cx.listener(Self::selected_session))
            .size_full()
            .child(
                tree::tree(
                    &self.tree_state,
                    move |ix, entry, _selected, _window, cx| {
                        view.update(cx, |_, cx| {
                            let item = entry.item();
                            let icon: Option<IconName> = if !entry.is_folder() {
                                // Some(IconName::Slash)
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

///构建测试数据
fn build_file_items(count: i32, with_child: bool) -> Vec<TreeItem> {
    let mut items = Vec::new();

    for index in 0..count {
        let id = format!("item_{}", index);
        let title = format!("Item {}", index);
        let item = TreeItem::new(id, title);
        let item = if with_child {
            item.children(build_file_items(50, false))
        } else {
            item
        };
        items.push(item);
    }

    items
}
