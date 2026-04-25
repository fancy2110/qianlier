use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::{
    div, px, App, AppContext as _, ClickEvent, Context, Entity, EventEmitter, FocusHandle,
    Focusable, InteractiveElement, IntoElement, ParentElement, Render, Styled, Subscription,
    Window,
};
use gpui_component::{
    button::{Button, ButtonVariants as _},
    h_flex,
    list::ListItem,
    tree::{self, TreeItem, TreeState},
    v_flex, ActiveTheme as _, IconName, Sizable as _,
};
use tracing::info;

use crate::{
    model::{session_store::SessionStore, Session},
    service::proxy::ProxyService,
    themes::SwitchThemeMode,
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

        let store = cx.global::<SessionStore>();
        let items = build_tree_items(store.sessions());
        tree_state.update(cx, |state, cx| {
            state.set_items(items, cx);
        });

        let observe_sub = {
            let tree_state = tree_state.clone();
            cx.observe_global::<SessionStore>(move |_this: &mut SessionPanel, cx| {
                let store = cx.global::<SessionStore>();
                let items = build_tree_items(store.sessions());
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

        let session_count = SessionStore::global(cx).len();

        v_flex()
            .track_focus(&self.focus_handle)
            .size_full()
            .child(
                h_flex()
                    .p_1()
                    .gap_1()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .px_2()
                            .text_color(cx.theme().muted_foreground)
                            .child(format!("{} session(s)", session_count)),
                    )
                    .child(
                        h_flex()
                            .gap_1()
                            .child(Button::new("clear-btn").ghost().child("Clear").on_click(
                                cx.listener(|_this, _: &ClickEvent, _window, cx| {
                                    SessionStore::global_mut(cx).clear();
                                    cx.notify();
                                }),
                            ))
                            .child(Button::new("theme-btn").ghost().child("Theme").on_click(
                                cx.listener(|_this, _: &ClickEvent, _window, cx| {
                                    let mode = if cx.theme().mode.is_dark() {
                                        gpui_component::ThemeMode::Light
                                    } else {
                                        gpui_component::ThemeMode::Dark
                                    };
                                    let action: Box<dyn gpui::Action> =
                                        Box::new(SwitchThemeMode(mode));
                                    cx.dispatch_action(action.as_ref());
                                }),
                            )),
                    ),
            )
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
                                session_icon(&sessions, ix)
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
                                    move |_this, _: &ClickEvent, _window, cx| {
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

fn session_icon(sessions: &[Rc<Session>], ix: usize) -> IconName {
    let Some(ref session) = sessions.get(ix) else {
        return IconName::File;
    };
    match session.as_ref() {
        Session::Traffic(record) => {
            let code = record.response.as_ref().map(|r| r.status_code).unwrap_or(0);
            match code {
                0 => IconName::Loader,
                200..=299 => IconName::Check,
                300..=399 => IconName::ArrowRight,
                _ => IconName::File,
            }
        }
        _ => IconName::File,
    }
}

fn build_tree_items(sessions: &[Rc<Session>]) -> Vec<TreeItem> {
    if sessions.is_empty() {
        return vec![TreeItem::new("empty", "No sessions".to_string())];
    }

    let mut host_groups: BTreeMap<String, Vec<(usize, &Rc<Session>)>> = BTreeMap::new();
    for (ix, session) in sessions.iter().enumerate() {
        let host = session_host(session);
        host_groups.entry(host).or_default().push((ix, session));
    }

    if host_groups.len() == 1 {
        return host_groups
            .values()
            .flatten()
            .map(|(ix, session)| {
                let label = session_label(session);
                let id = format!("session_{}", ix);
                TreeItem::new(id, label)
            })
            .collect();
    }

    let mut tree = Vec::new();
    for (host, group) in &host_groups {
        let host_id = format!("host_{}", host.replace('.', "_"));
        let count = group.len();
        tree.push(TreeItem::new(
            host_id,
            format!("{} ({} session(s))", host, count),
        ));

        for (ix, session) in group {
            let label = session_label(session);
            let id = format!("session_{}", ix);
            tree.push(TreeItem::new(id, format!("    {}", label)));
        }
    }

    tree
}

fn session_host(session: &Session) -> String {
    match session {
        Session::Traffic(record) => record
            .request
            .host
            .clone()
            .unwrap_or_else(|| "unknown".to_string()),
        Session::Http { title: _ } => "HTTP".to_string(),
        Session::Tcp => "TCP".to_string(),
        Session::Udp => "UDP".to_string(),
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
            format!(
                "{} {} {} {}ms",
                record.request.method,
                record.request.path,
                status,
                record.timing.total_duration_ms.unwrap_or(0),
            )
        }
        Session::Http { title } => title.clone(),
        Session::Tcp => "TCP".to_string(),
        Session::Udp => "UDP".to_string(),
    }
}
