use std::rc::Rc;

use gpui::{
    px, App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement, IntoElement, ParentElement, Render, Styled, Subscription, Window,
};
use gpui_component::{
    h_flex,
    list::ListItem,
    tree::{self, TreeItem, TreeState},
    v_flex, ActiveTheme as _, IconName,
};
use proxy::TrafficRecord;
use tracing::info;

use crate::{
    model::{session_store::SessionStore, Session},
    service::proxy::ProxyService,
    ui::device_list::DevicePanel,
};

pub enum SessionPanelEvent {
    Selected(Rc<Session>),
}

pub struct SessionPanel {
    focus_handle: FocusHandle,
    tree_state: Entity<TreeState>,
    device_view: Entity<DevicePanel>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SessionPanelEvent> for SessionPanel {}

impl SessionPanel {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let tree_state = cx.new(|cx| TreeState::new(cx));

        let initial_items: Vec<TreeItem> = {
            let store = cx.global::<SessionStore>();
            store
                .sessions()
                .iter()
                .enumerate()
                .map(|(index, session)| {
                    let id = format!("session_{}", index);
                    let label = session_label(session);
                    TreeItem::new(id, label)
                })
                .collect()
        };

        tree_state.update(cx, |state, cx| {
            state.set_items(initial_items, cx);
        });

        let observe_sub = {
            let tree_state = tree_state.clone();
            cx.observe_global::<SessionStore>(move |_this: &mut SessionPanel, cx| {
                let store = cx.global::<SessionStore>();
                let items: Vec<TreeItem> = store
                    .sessions()
                    .iter()
                    .enumerate()
                    .map(|(index, session)| {
                        let id = format!("session_{}", index);
                        let label = session_label(session);
                        TreeItem::new(id, label)
                    })
                    .collect();

                tree_state.update(cx, |state, cx| {
                    state.set_items(items, cx);
                });
            })
        };

        let mut panel = Self {
            tree_state,
            focus_handle: cx.focus_handle(),
            device_view: cx.new(|cx| DevicePanel::new(window, cx)),
            _subscriptions: vec![observe_sub],
        };

        panel.start_traffic_receiver(cx);

        panel
    }

    fn start_traffic_receiver(&mut self, cx: &mut Context<Self>) {
        let receiver = ProxyService::global_mut(cx).take_traffic_receiver();
        let Some(mut receiver) = receiver else {
            info!("No traffic receiver available (already taken)");
            return;
        };

        cx.spawn(async move |this, cx| loop {
            let record = receiver.recv().await;
            let Some(record) = record else {
                info!("Traffic receiver channel closed");
                break;
            };

            let result = this.update(cx, |_panel, cx| {
                let store = SessionStore::global_mut(cx);
                store.add_traffic_record(record);
                cx.notify();
            });

            if result.is_err() {
                break;
            }
        })
        .detach();
    }

    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }
}

impl Focusable for SessionPanel {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl Render for SessionPanel {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity();
        let sessions: Vec<Rc<Session>> = SessionStore::global(cx)
            .sessions()
            .iter()
            .cloned()
            .collect();

        v_flex()
            .track_focus(&self.focus_handle)
            .size_full()
            .child(
                tree::tree(
                    &self.tree_state,
                    move |ix, entry, _selected, _window, cx| {
                        view.update(cx, |_this, cx| {
                            let item = entry.item();
                            let icon = if entry.is_folder() {
                                if entry.is_expanded() {
                                    IconName::FolderOpen
                                } else {
                                    IconName::Folder
                                }
                            } else {
                                IconName::File
                            };

                            let session_for_click = sessions.get(ix).cloned();

                            let mut list_item = ListItem::new(ix)
                                .w_full()
                                .rounded(cx.theme().radius)
                                .px_3()
                                .pl(px(16.) * entry.depth() + px(12.))
                                .child(h_flex().gap_2().child(icon).child(item.label.clone()));

                            if let Some(session) = session_for_click {
                                list_item = list_item.on_click(cx.listener({
                                    let session = session.clone();
                                    move |_this, _, _window, cx| {
                                        SessionStore::global_mut(cx).select(ix);
                                        cx.emit(SessionPanelEvent::Selected(session.clone()));
                                        cx.notify();
                                    }
                                }));
                            }

                            list_item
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

fn session_label(session: &Session) -> String {
    match session {
        Session::Traffic(record) => {
            let status = record
                .response
                .as_ref()
                .map(|r| r.status_code.to_string())
                .unwrap_or_else(|| "…".to_string());
            let host = record.request.host.as_deref().unwrap_or("-");
            format!(
                "{} {} {} [{}]",
                record.request.method, host, record.request.path, status,
            )
        }
        Session::Http { title } => title.clone(),
        Session::Tcp => "TCP".to_string(),
        Session::Udp => "UDP".to_string(),
    }
}
