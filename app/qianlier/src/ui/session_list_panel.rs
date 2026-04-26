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
        {
            let items = build_tree_items(store.sessions());
            tree_state.update(cx, |state, cx| {
                state.set_items(items, cx);
            });
        }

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
            .child(render_toolbar(cx, session_count))
            .child(
                tree::tree(
                    &self.tree_state,
                    move |_tree_ix, entry, _selected, _window, cx| {
                        let item = entry.item();
                        let id_str = item.id.clone();
                        let depth = entry.depth();

                        view.update(cx, |panel, cx| {
                            let mut list_item = render_tree_row(item, depth, &sessions, cx);

                            if let Some(idx) = parse_session_idx(id_str.as_ref()) {
                                if let Some(session) = sessions.get(idx).cloned() {
                                    list_item = list_item.on_click(cx.listener(
                                        move |_this, _: &ClickEvent, _window, cx| {
                                            SessionStore::global_mut(cx).select(idx);
                                            cx.emit(SessionPanelEvent::Selected(session.clone()));
                                            cx.notify();
                                        },
                                    ));
                                }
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

fn render_toolbar(cx: &mut Context<SessionPanel>, session_count: usize) -> impl IntoElement {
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
                .child(
                    Button::new("clear-btn")
                        .ghost()
                        .child("Clear")
                        .on_click(cx.listener(|_this, _: &ClickEvent, _window, cx| {
                            SessionStore::global_mut(cx).clear();
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("theme-btn")
                        .ghost()
                        .child("Theme")
                        .on_click(cx.listener(|_this, _: &ClickEvent, _window, cx| {
                            let mode = if cx.theme().mode.is_dark() {
                                gpui_component::ThemeMode::Light
                            } else {
                                gpui_component::ThemeMode::Dark
                            };
                            let action: Box<dyn gpui::Action> = Box::new(SwitchThemeMode(mode));
                            cx.dispatch_action(action.as_ref());
                        })),
                ),
        )
}

fn render_tree_row(
    item: &TreeItem,
    depth: usize,
    sessions: &[Rc<Session>],
    cx: &mut gpui::App,
) -> ListItem {
    if item.is_folder() {
        let icon = if item.is_expanded() {
            IconName::FolderOpen
        } else {
            IconName::Folder
        };
        let count = item.children.len();
        let label = format!("{}  ({})", item.label, count);

        return ListItem::new(item.id.clone())
            .w_full()
            .rounded(cx.theme().radius)
            .px_3()
            .pl(px(16.) * depth + px(12.))
            .child(h_flex().gap_2().child(icon).child(label));
    }

    let id_str = item.id.as_ref();
    let session = parse_session_idx(id_str).and_then(|i| sessions.get(i));

    let icon = session
        .map(|s| session_icon(s.as_ref()))
        .unwrap_or(IconName::File);
    let label = session
        .map(|s| session_label(s.as_ref()))
        .unwrap_or_else(|| item.label.to_string());

    ListItem::new(item.id.clone())
        .w_full()
        .rounded(cx.theme().radius)
        .px_3()
        .pl(px(16.) * depth + px(12.))
        .child(h_flex().gap_2().child(icon).child(label))
}

fn parse_session_idx(id: &str) -> Option<usize> {
    id.strip_prefix("session_")?.parse().ok()
}

fn session_icon(session: &Session) -> IconName {
    match session {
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
        return vec![TreeItem::new("empty", "No sessions")];
    }

    let mut host_groups: BTreeMap<String, Vec<(usize, &Rc<Session>)>> = BTreeMap::new();
    for (ix, session) in sessions.iter().enumerate() {
        let host = session_host(session);
        host_groups.entry(host).or_default().push((ix, session));
    }

    if host_groups.len() == 1 {
        let group = host_groups.values().next().unwrap();
        return build_session_children(group);
    }

    host_groups
        .into_iter()
        .map(|(host, group)| {
            let host_id = sanitize_host_id(&host);
            let children = build_session_children(&group);
            TreeItem::new(host_id, host)
                .expanded(true)
                .children(children)
        })
        .collect()
}

fn build_session_children(sessions: &[(usize, &Rc<Session>)]) -> Vec<TreeItem> {
    let mut dir_groups: BTreeMap<String, Vec<(usize, &Rc<Session>)>> = BTreeMap::new();
    for (ix, session) in sessions {
        let dir = path_top_dir(session);
        dir_groups.entry(dir).or_default().push((*ix, session));
    }

    if dir_groups.len() == 1 {
        return dir_groups
            .values()
            .flatten()
            .map(|(ix, s)| leaf(*ix, s))
            .collect();
    }

    dir_groups
        .into_iter()
        .map(|(dir, group)| {
            if group.len() == 1 {
                let (ix, s) = group[0];
                leaf(ix, s)
            } else {
                let seg_id = sanitize_dir_id(&dir);
                let children: Vec<TreeItem> = group.iter().map(|(ix, s)| leaf(*ix, s)).collect();
                TreeItem::new(seg_id, dir).expanded(true).children(children)
            }
        })
        .collect()
}

fn path_top_dir(session: &Session) -> String {
    match session {
        Session::Traffic(record) => {
            let path = &record.request.path;
            let seg = path.trim_start_matches('/').split('/').next().unwrap_or("");
            if seg.is_empty() {
                "/".to_string()
            } else {
                format!("/{}/", seg)
            }
        }
        _ => "/".to_string(),
    }
}

fn leaf(ix: usize, session: &Session) -> TreeItem {
    TreeItem::new(format!("session_{}", ix), session_label(session))
}

fn sanitize_host_id(host: &str) -> String {
    format!("host_{}", host.replace(['.', ':'], "_"))
}

fn sanitize_dir_id(dir: &str) -> String {
    format!("dir_{}", dir.replace(['/', '.'], "_"))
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
