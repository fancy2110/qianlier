use std::rc::Rc;

use gpui::{
    App, AppContext as _, Context, Entity, EventEmitter, FocusHandle, Focusable,
    InteractiveElement, IntoElement, ParentElement, Render, Styled, Subscription, Window, px,
};
use gpui_component::{
    ActiveTheme as _, IconName, h_flex,
    list::ListItem,
    tree::{self, TreeItem, TreeState},
    v_flex,
};
use proxy::TrafficRecord;
use tracing::{debug, info};

use crate::{model::Session, service::proxy::ProxyService, ui::device_list::DevicePanel};

/// Events emitted by SessionPanel to notify other components about user interactions.
pub enum SessionPanelEvent {
    Selected(Rc<Session>),
}

/// SessionPanel displays a list of captured traffic sessions.
///
/// It polls a `tokio::sync::mpsc::UnboundedReceiver<TrafficRecord>` taken from
/// `ProxyService` and converts each record into a `Session::Traffic` that is
/// appended to an internal list.  When the user clicks an entry the panel emits
/// `SessionPanelEvent::Selected` so that `Home` can forward it to
/// `ContentPanel`.
pub struct SessionPanel {
    focus_handle: FocusHandle,
    tree_state: Entity<TreeState>,
    device_view: Entity<DevicePanel>,

    /// All sessions captured so far, newest first.
    sessions: Vec<Rc<Session>>,
    selected_session: Option<Rc<Session>>,

    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SessionPanelEvent> for SessionPanel {}

const MAX_SESSIONS: usize = 5000;

impl SessionPanel {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let tree_state = cx.new(|cx| TreeState::new(cx));

        let mut panel = Self {
            tree_state,
            focus_handle: cx.focus_handle(),
            device_view: cx.new(|cx| DevicePanel::new(window, cx)),
            sessions: Vec::new(),
            selected_session: None,
            _subscriptions: vec![],
        };

        panel.start_traffic_receiver(cx);

        panel
    }

    /// Take the traffic receiver from `ProxyService` and spawn an async task
    /// that polls it on the foreground thread, pushing records into the session
    /// list.
    fn start_traffic_receiver(&mut self, cx: &mut Context<Self>) {
        let receiver = ProxyService::global_mut(cx).take_traffic_receiver();
        let Some(mut receiver) = receiver else {
            info!("No traffic receiver available (already taken)");
            return;
        };

        cx.spawn(async move |this, cx| {
            loop {
                // `recv` is cancel-safe so we can just loop.
                let record = receiver.recv().await;
                let Some(record) = record else {
                    info!("Traffic receiver channel closed");
                    break;
                };

                let result = this.update(cx, |panel, cx| {
                    panel.on_traffic_record(record, cx);
                });

                if result.is_err() {
                    // Entity was dropped.
                    break;
                }
            }
        })
        .detach();
    }

    /// Called on the foreground thread for every incoming `TrafficRecord`.
    fn on_traffic_record(&mut self, record: TrafficRecord, cx: &mut Context<Self>) {
        let label = format!(
            "{} {} {}",
            record.request.method,
            record.request.host.as_deref().unwrap_or("-"),
            record.request.path,
        );
        debug!("SessionPanel received traffic: {}", label);

        let session = Rc::new(Session::Traffic(record));
        self.sessions.insert(0, session);

        // Cap the list to avoid unbounded memory growth.
        if self.sessions.len() > MAX_SESSIONS {
            self.sessions.truncate(MAX_SESSIONS);
        }

        self.rebuild_tree(cx);
        cx.notify();
    }

    /// Rebuild the `TreeState` items from the current session list.
    fn rebuild_tree(&self, cx: &mut Context<Self>) {
        let items: Vec<TreeItem> = self
            .sessions
            .iter()
            .enumerate()
            .map(|(index, session)| {
                let id = format!("session_{}", index);
                let label = session_label(session);
                TreeItem::new(id, label)
            })
            .collect();

        self.tree_state.update(cx, |state, cx| {
            state.set_items(items, cx);
        });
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
        let sessions = self.sessions.clone();

        v_flex()
            .track_focus(&self.focus_handle)
            .size_full()
            .child(
                tree::tree(
                    &self.tree_state,
                    move |ix, entry, _selected, _window, cx| {
                        view.update(cx, |_, cx| {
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

                            ListItem::new(ix)
                                .w_full()
                                .rounded(cx.theme().radius)
                                .px_3()
                                .pl(px(16.) * entry.depth() + px(12.))
                                .child(h_flex().gap_2().child(icon).child(item.label.clone()))
                                .on_click(cx.listener({
                                    let session_for_click = session_for_click.clone();
                                    move |this, _, _window, cx| {
                                        if let Some(session) = &session_for_click {
                                            this.selected_session = Some(session.clone());
                                            cx.emit(SessionPanelEvent::Selected(session.clone()));
                                            cx.notify();
                                        }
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

/// Build a short one-line label for a session, suitable for the tree view.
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
