use std::{ops::Range, rc::Rc};

use autocorrect::ignorer::Ignorer;
use gpui::{
    App, AppContext, ClickEvent, Context, Div, Edges, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement, IntoElement, ParentElement, Pixels, Render, ScrollStrategy, Size, Styled,
    Subscription, Window, div, px, size,
};
use gpui_component::{
    ActiveTheme as _, Icon, IconName, Selectable, Sizable, StyledExt, VirtualListScrollHandle,
    button::{Button, ButtonGroup, ButtonVariants},
    divider::Divider,
    h_flex,
    list::{List, ListItem, ListState},
    scroll::{Scrollbar, ScrollbarAxis},
    tree::{self, TreeItem, TreeState},
    v_flex, v_virtual_list,
};
use proxy::TrafficRecord;

use crate::{
    model::Session,
    service::proxy::ProxyService,
    ui::{device_list::DevicePanel, session_list::SessionList},
};

/// Events emitted by SessionPanel to notify other components about user interactions.
pub enum SessionPanelEvent {
    Selected(Rc<Session>),
}

/// SessionPanel is a panel that displays a list of sessions.
/// include the basic functionality of a panel.
/// 1. show the list of sessions
/// 2. allow user filt session with keyword
/// 3. show HTTP proxy traffic records
pub struct SessionPanel {
    focus_handle: FocusHandle,
    tree_state: Entity<TreeState>,
    items: Vec<TreeItem>,
    device_view: Entity<DevicePanel>,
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

        let mut session_panel = Self {
            tree_state,
            items: vec![],
            focus_handle: cx.focus_handle(),
            device_view: cx.new(|cx| DevicePanel::new(window, cx)),
            selected_session: None,
            _subscriptions: vec![],
        };

        // Start receiving traffic records
        session_panel.start_traffic_receiver(cx);

        session_panel
    }

    fn start_traffic_receiver(&mut self, cx: &mut Context<Self>) {
        let proxy_service = ProxyService::global_mut(cx);
        if let Some(mut receiver) = proxy_service.traffic_receiver() {
            let weak_self = cx.weak_entity();

            // tokio::spawn(async move {
            //     while let Some(record) = receiver.recv().await {
            //         if let Some(self_entity) = weak_self.upgrade() {
            //             tokio::task::spawn_blocking(move || {
            //                 self_entity.update( cx,
            //                     |this: &mut SessionPanel, cx: &mut Context<SessionPanel>| {
            //                         this.traffic_records.insert(0, record);
            //                         // Limit the number of records to avoid memory issues
            //                         if this.traffic_records.len() > 1000 {
            //                             this.traffic_records.truncate(1000);
            //                         }
            //                         cx.notify();
            //                     },
            //                 );
            //             })
            //             .await
            //             .ok();
            //         }
            //     }
            // });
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
                            let icon = if !entry.is_folder() {
                                IconName::File
                            } else if entry.is_expanded() {
                                IconName::FolderOpen
                            } else {
                                IconName::Folder
                            };

                            ListItem::new(ix)
                                .w_full()
                                .rounded(cx.theme().radius)
                                .px_3()
                                .pl(px(16.) * entry.depth() + px(12.))
                                .child(h_flex().gap_2().child(icon).child(item.label.clone()))
                                .on_click(cx.listener({
                                    let item = item.clone();
                                    move |this, _, _window, cx| {
                                        let session = Rc::new(Session::Http {
                                            title: item.label.to_string(),
                                        });
                                        this.selected_session = Some(session.clone());
                                        cx.emit(SessionPanelEvent::Selected(session));
                                        cx.notify();
                                    }
                                }))
                        })
                    },
                )
                .p_1()
                .border_1()
                .border_color(cx.theme().border),
            )
            .child(self.device_view.clone())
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
