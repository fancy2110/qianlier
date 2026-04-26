use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::{
    self, div, px, App, AppContext as _, ClickEvent, Context, Entity, EventEmitter, FocusHandle,
    Focusable, Hsla, InteractiveElement, IntoElement, ParentElement, Render, SharedString, Styled,
    Subscription, Window,
};
use gpui_component::{
    button::{Button, ButtonVariants as _},
    h_flex,
    list::ListItem,
    tree::{self, TreeItem, TreeState},
    v_flex, ActiveTheme as _, IconName,
};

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
    filter_text: SharedString,
    quick_filter: Option<u16>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<SessionPanelEvent> for SessionPanel {}

impl SessionPanel {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let tree_state = cx.new(|cx| TreeState::new(cx));
        let store = SessionStore::global(cx);
        {
            let items = build_tree_items(store.sessions(), "", None, &None);
            tree_state.update(cx, |state, cx| {
                state.set_items(items, cx);
            });
        }
        let observe_sub = {
            let tree_state = tree_state.clone();
            cx.observe_global::<SessionStore>(move |this: &mut SessionPanel, cx| {
                let store = SessionStore::global(cx);
                let items = build_tree_items(
                    store.sessions(),
                    this.filter_text.as_ref(),
                    this.quick_filter,
                    &store.focus_host,
                );
                tree_state.update(cx, |state, cx| {
                    state.set_items(items, cx);
                });
            })
        };
        let mut panel = Self {
            tree_state,
            focus_handle: cx.focus_handle(),
            device_view: cx.new(|cx| DevicePanel::new(window, cx)),
            filter_text: SharedString::default(),
            quick_filter: None,
            _subscriptions: vec![observe_sub],
        };
        panel.start_traffic_receiver(cx);
        panel
    }

    fn start_traffic_receiver(&mut self, cx: &mut Context<Self>) {
        let receiver = ProxyService::global_mut(cx).take_traffic_receiver();
        let Some(mut receiver) = receiver else {
            return;
        };
        cx.spawn(async move |this, cx| loop {
            let record = receiver.recv().await;
            let Some(record) = record else {
                break;
            };
            let result = this.update(cx, |_panel, cx| {
                SessionStore::global_mut(cx).add_traffic_record(record);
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

    fn set_filter(&mut self, text: SharedString, cx: &mut Context<Self>) {
        self.filter_text = text;
        self.rebuild_tree(cx);
    }

    fn set_quick_filter(&mut self, range: Option<u16>, cx: &mut Context<Self>) {
        self.quick_filter = range;
        self.rebuild_tree(cx);
    }

    fn rebuild_tree(&mut self, cx: &mut Context<Self>) {
        let store = SessionStore::global(cx);
        let items = build_tree_items(
            store.sessions(),
            self.filter_text.as_ref(),
            self.quick_filter,
            &store.focus_host,
        );
        self.tree_state.update(cx, |state, cx| {
            state.set_items(items, cx);
        });
        cx.notify();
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
        let filter = self.filter_text.clone();
        let filter2 = filter.clone();

        v_flex()
            .track_focus(&self.focus_handle)
            .size_full()
            .child(render_toolbar(cx, session_count))
            .child(
                tree::tree(&self.tree_state, move |_ix, entry, _sel, _w, cx| {
                    let item = entry.item();
                    let id_str = item.id.clone();
                    let depth = entry.depth();
                    view.update(cx, |_panel, cx| {
                        let mut li = render_tree_row(item, depth, &sessions, &filter, cx);
                        if let Some(idx) = parse_session_idx(id_str.as_ref()) {
                            if let Some(s) = sessions.get(idx).cloned() {
                                li = li.on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                                    SessionStore::global_mut(cx).select(idx);
                                    cx.emit(SessionPanelEvent::Selected(s.clone()));
                                    cx.notify();
                                }));
                            }
                        }
                        li
                    })
                })
                .p_1()
                .border_1()
                .border_color(cx.theme().border),
            )
            .child(render_filter_bar(cx, filter2))
            .child(self.device_view.clone())
    }
}

// ── Toolbar ──
fn render_toolbar(cx: &mut Context<SessionPanel>, count: usize) -> impl IntoElement {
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
                .child(format!("{} session(s)", count)),
        )
        .child(
            h_flex()
                .gap_1()
                .child(
                    Button::new("clear-btn")
                        .ghost()
                        .child("Clear")
                        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                            SessionStore::global_mut(cx).clear();
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("copy-curl-btn")
                        .ghost()
                        .child("cURL")
                        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                            copy_curl(cx);
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("focus-host-btn")
                        .ghost()
                        .child("Focus")
                        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                            focus_selected_host(cx);
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("export-btn")
                        .ghost()
                        .child("Export")
                        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
                            export_har(cx);
                            cx.notify();
                        })),
                )
                .child(
                    Button::new("theme-btn")
                        .ghost()
                        .child("Theme")
                        .on_click(cx.listener(|_, _: &ClickEvent, _, cx| {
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

// ── Filter Bar ──
fn render_filter_bar(cx: &mut Context<SessionPanel>, filter: SharedString) -> impl IntoElement {
    h_flex()
        .p_1()
        .gap_1()
        .border_t_1()
        .border_color(cx.theme().border)
        .child(
            div()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(if filter.is_empty() {
                    SharedString::from("Filter: ")
                } else {
                    SharedString::from(format!("Filter: {}", filter))
                }),
        )
        .child(
            Button::new("filter-clear")
                .ghost()
                .child("✕")
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    this.set_filter(SharedString::default(), cx);
                    this.set_quick_filter(None, cx);
                })),
        )
        .child(div().w_4())
        .child(
            Button::new("q-2xx")
                .ghost()
                .child("2xx")
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    let cur = this.quick_filter;
                    this.set_quick_filter(if cur == Some(200) { None } else { Some(200) }, cx);
                })),
        )
        .child(
            Button::new("q-3xx")
                .ghost()
                .child("3xx")
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    let cur = this.quick_filter;
                    this.set_quick_filter(if cur == Some(300) { None } else { Some(300) }, cx);
                })),
        )
        .child(
            Button::new("q-4xx")
                .ghost()
                .child("4xx")
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    let cur = this.quick_filter;
                    this.set_quick_filter(if cur == Some(400) { None } else { Some(400) }, cx);
                })),
        )
        .child(
            Button::new("q-5xx")
                .ghost()
                .child("5xx")
                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                    let cur = this.quick_filter;
                    this.set_quick_filter(if cur == Some(500) { None } else { Some(500) }, cx);
                })),
        )
}

// ── Tree Row ──
fn render_tree_row(
    item: &TreeItem,
    depth: usize,
    sessions: &[Rc<Session>],
    filter: &str,
    cx: &mut gpui::App,
) -> ListItem {
    if item.is_folder() {
        let icon = if item.is_expanded() {
            IconName::FolderOpen
        } else {
            IconName::Folder
        };
        return ListItem::new(item.id.clone())
            .w_full()
            .rounded(cx.theme().radius)
            .px_3()
            .pl(px(16.) * depth + px(12.))
            .child(h_flex().gap_2().child(icon).child(format!(
                "{}  ({})",
                item.label,
                item.children.len()
            )));
    }
    let id_str = item.id.as_ref();
    let session = parse_session_idx(id_str).and_then(|i| sessions.get(i));

    let mut row = ListItem::new(item.id.clone())
        .w_full()
        .rounded(cx.theme().radius)
        .px_3()
        .pl(px(16.) * depth + px(12.));
    if let Some(s) = session {
        let s_ref = s.as_ref();
        let method = s_ref.method().to_uppercase();
        let code = s_ref.status_code();
        let code_str = code
            .map(|c| c.to_string())
            .unwrap_or_else(|| "…".to_string());
        let mc = status_code_color(code.unwrap_or(0), cx);
        let label = session_label_with_highlight(s_ref, filter);
        let ssl = session_ssl_icon(s_ref);
        let size = session_size_label(s_ref);

        let mut content = h_flex().gap_2().items_center();
        content = content.child(
            div()
                .px_1()
                .text_xs()
                .font_weight(gpui::FontWeight::BOLD)
                .text_color(method_color(method.as_str(), cx))
                .child(SharedString::from(method)),
        );
        content = content.child(ssl);
        let row_label = label.clone();
        content = content.child(div().text_xs().flex_1().child(row_label));
        if !size.is_empty() {
            content = content.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(SharedString::from(size)),
            );
        }
        if code.is_some() {
            content = content.child(
                div()
                    .px_2()
                    .text_xs()
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(mc)
                    .child(SharedString::from(code_str)),
            );
        }
        row = row.child(content);
    } else {
        row = row.child(SharedString::from(&item.label));
    }
    row
}

fn method_color(method: &str, cx: &gpui::App) -> Hsla {
    match method {
        "GET" => cx.theme().info,
        "POST" => cx.theme().success,
        "DELETE" => cx.theme().danger,
        "PUT" | "PATCH" => cx.theme().warning,
        "CONNECT" => cx.theme().danger_active,
        _ => cx.theme().muted_foreground,
    }
}

fn status_code_color(code: u16, cx: &gpui::App) -> Hsla {
    match code {
        200..=299 => cx.theme().success,
        300..=399 => cx.theme().info,
        400..=499 => cx.theme().warning,
        _ => cx.theme().danger,
    }
}

fn parse_session_idx(id: &str) -> Option<usize> {
    id.strip_prefix("session_")?.parse().ok()
}

fn session_ssl_icon(session: &Session) -> impl IntoElement {
    let is_tls = match session {
        Session::Traffic(r) => r.metadata.tls_enabled,
        _ => false,
    };
    if is_tls {
        div().text_xs().child("S")
    } else {
        div().child("")
    }
}

fn session_label_with_highlight(session: &Session, filter: &str) -> SharedString {
    let label = match session {
        Session::Traffic(r) => {
            let method = if r.request.method == "CONNECT" {
                "↑".to_string()
            } else {
                r.request.method.clone()
            };
            format!(
                "{} {} — {}ms",
                method,
                r.request.path,
                r.timing.total_duration_ms.unwrap_or(0)
            )
        }
        Session::Http { title } => title.clone(),
        _ => session.title().to_string(),
    };
    if filter.is_empty() {
        SharedString::from(label)
    } else {
        let lo = label.to_lowercase();
        let lf = filter.to_lowercase();
        if let Some(pos) = lo.find(&lf) {
            SharedString::from(format!(
                "{}【{}】{}",
                &label[..pos],
                &label[pos..pos + filter.len()],
                &label[pos + filter.len()..]
            ))
        } else {
            SharedString::from(label)
        }
    }
}

fn session_size_label(session: &Session) -> String {
    match session {
        Session::Traffic(r) => {
            let req = r.request.body.as_ref().map(|b| b.size).unwrap_or(0);
            let resp = r
                .response
                .as_ref()
                .and_then(|rsp| rsp.body.as_ref().map(|b| b.size))
                .unwrap_or(0);
            if req == 0 && resp == 0 {
                String::new()
            } else {
                format!("{} / {}", fmt_size(req as u64), fmt_size(resp as u64))
            }
        }
        _ => String::new(),
    }
}

fn fmt_size(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{}B", bytes)
    } else if bytes < 1048576 {
        format!("{:.1}K", bytes as f64 / 1024.0)
    } else {
        format!("{:.1}M", bytes as f64 / 1048576.0)
    }
}

// ── Tree ──
fn build_tree_items(
    sessions: &[Rc<Session>],
    filter: &str,
    quick: Option<u16>,
    focus_host: &Option<String>,
) -> Vec<TreeItem> {
    let filtered: Vec<(usize, &Rc<Session>)> = sessions
        .iter()
        .enumerate()
        .filter(|(_, s)| {
            matches_filter(s, filter)
                && matches_quick_filter(s, quick)
                && matches_focus_host(s, focus_host)
        })
        .collect();
    if filtered.is_empty() {
        return if sessions.is_empty() {
            vec![TreeItem::new("empty", "No sessions")]
        } else {
            vec![TreeItem::new("no-match", "No matching sessions")]
        };
    }
    let mut host_groups: BTreeMap<String, Vec<(usize, &Rc<Session>)>> = BTreeMap::new();
    for (ix, s) in filtered {
        host_groups
            .entry(session_host(s))
            .or_default()
            .push((ix, s));
    }
    if host_groups.len() == 1 {
        return build_session_children(&host_groups.values().next().unwrap()[..]);
    }
    host_groups
        .into_iter()
        .map(|(host, group)| {
            TreeItem::new(sanitize_host_id(&host), host)
                .expanded(true)
                .children(build_session_children(&group))
        })
        .collect()
}

fn matches_filter(session: &Session, filter: &str) -> bool {
    if filter.is_empty() {
        return true;
    }
    let f = filter.to_lowercase();
    let label = match session {
        Session::Traffic(r) => format!(
            "{} {} {} {}",
            r.request.method,
            r.request.path,
            r.request.host.as_deref().unwrap_or(""),
            r.response
                .as_ref()
                .map(|rsp| rsp.status_code.to_string())
                .unwrap_or_default()
        ),
        _ => session.title().to_string(),
    };
    label.to_lowercase().contains(&f)
}

fn matches_quick_filter(session: &Session, range: Option<u16>) -> bool {
    let Some(range) = range else { return true };
    let code = match session {
        Session::Traffic(r) => r.response.as_ref().map(|rsp| rsp.status_code).unwrap_or(0),
        _ => return false,
    };
    if code == 0 {
        return false;
    }
    let lower = (code / 100) * 100;
    lower == range
}

fn matches_focus_host(session: &Session, focus_host: &Option<String>) -> bool {
    let Some(fh) = focus_host else { return true };
    let host = match session {
        Session::Traffic(r) => r.request.host.as_deref().unwrap_or(""),
        _ => "",
    };
    host == fh.as_str()
}

fn build_session_children(sessions: &[(usize, &Rc<Session>)]) -> Vec<TreeItem> {
    let mut dir_groups: BTreeMap<String, Vec<(usize, &Rc<Session>)>> = BTreeMap::new();
    for (ix, s) in sessions {
        dir_groups
            .entry(path_top_dir(s))
            .or_default()
            .push((*ix, s));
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
                leaf(group[0].0, group[0].1)
            } else {
                TreeItem::new(sanitize_dir_id(&dir), dir)
                    .expanded(true)
                    .children(group.iter().map(|(ix, s)| leaf(*ix, s)).collect::<Vec<_>>())
            }
        })
        .collect()
}

fn path_top_dir(session: &Session) -> String {
    match session {
        Session::Traffic(r) => {
            let seg = r
                .request
                .path
                .trim_start_matches('/')
                .split('/')
                .next()
                .unwrap_or("");
            if seg.is_empty() {
                "/".into()
            } else {
                format!("/{}/", seg)
            }
        }
        _ => "/".into(),
    }
}

fn leaf(ix: usize, s: &Session) -> TreeItem {
    TreeItem::new(
        format!("session_{}", ix),
        match s {
            Session::Traffic(r) => r
                .request
                .path
                .split('/')
                .next_back()
                .map(|s| if s.is_empty() { "/" } else { s })
                .unwrap_or("/")
                .to_string(),
            _ => s.title().to_string(),
        },
    )
}

fn sanitize_host_id(host: &str) -> String {
    format!("host_{}", host.replace(['.', ':'], "_"))
}
fn sanitize_dir_id(dir: &str) -> String {
    format!("dir_{}", dir.replace(['/', '.'], "_"))
}

fn session_host(session: &Session) -> String {
    match session {
        Session::Traffic(r) => r.request.host.clone().unwrap_or_else(|| "unknown".into()),
        _ => session.title().to_string(),
    }
}

// ── cURL Copy ──
fn copy_curl(cx: &mut App) {
    let store = SessionStore::global(cx);
    let sessions = store.sessions();

    let record = store
        .selected_index()
        .and_then(|i| sessions.get(i).cloned())
        .and_then(|s| match s.as_ref() {
            Session::Traffic(r) => Some(r.clone()),
            _ => None,
        });

    let Some(r) = record else { return };

    let mut cmd = format!("curl -X {}", r.request.method);
    if r.request.method == "HEAD" {
        cmd.push_str(" --head");
    }
    for (name, values) in &r.request.headers {
        for val in values {
            cmd.push_str(&format!(" -H '{}: {}'", name, val));
        }
    }
    if let Some(body) = &r.request.body {
        let body_str = match &body.content {
            proxy::BodyContent::Text(t) => t.clone(),
            proxy::BodyContent::Base64(s) => String::from_utf8_lossy(s.as_bytes()).to_string(),
            proxy::BodyContent::Binary(_) => "[binary]".to_string(),
            proxy::BodyContent::Empty => String::new(),
        };
        if !body_str.is_empty() {
            cmd.push_str(&format!(" -d '{}'", body_str.replace('\'', "'\\''")));
        }
    }
    cmd.push_str(&format!(" '{}'", r.request.uri));

    if let Ok(home) = std::env::var("HOME") {
        let _ = std::fs::write(format!("{}/qianlier_curl.sh", home), &cmd);
    }
}

fn focus_selected_host(cx: &mut App) {
    let store = SessionStore::global(cx);
    let idx = store.selected_index();
    let host = idx
        .and_then(|i| store.sessions().get(i).cloned())
        .and_then(|s| match s.as_ref() {
            Session::Traffic(r) => r.request.host.clone(),
            _ => None,
        });

    let store = SessionStore::global_mut(cx);
    store.focus_host = if store.focus_host == host { None } else { host };
}

// ── HAR Export ──
fn export_har(cx: &mut App) {
    let store = SessionStore::global(cx);
    let sessions = store.sessions();
    let mut entries = String::new();

    for s in sessions.iter() {
        if let Session::Traffic(r) = s.as_ref() {
            let req_headers: Vec<String> = r
                .request
                .headers
                .iter()
                .flat_map(|(n, vs)| {
                    vs.iter()
                        .map(move |v| format!("{{\"name\":\"{}\",\"value\":\"{}\"}}", n, v))
                })
                .collect();

            let qs_pairs: Vec<String> = r
                .request
                .uri
                .split('?')
                .nth(1)
                .map(|qs| {
                    qs.split('&')
                        .map(|p| {
                            let mut parts = p.splitn(2, '=');
                            format!(
                                "{{\"name\":\"{}\",\"value\":\"{}\"}}",
                                parts.next().unwrap_or(""),
                                parts.next().unwrap_or("")
                            )
                        })
                        .collect()
                })
                .unwrap_or_default();

            let post = match &r.request.body {
                Some(b) => {
                    let t = match &b.content {
                        proxy::BodyContent::Text(t) => t.clone(),
                        proxy::BodyContent::Base64(s) => {
                            String::from_utf8_lossy(s.as_bytes()).to_string()
                        }
                        _ => String::new(),
                    };
                    if t.is_empty() {
                        String::new()
                    } else {
                        format!(
                            ",\"postData\":{{\"mimeType\":\"{}\",\"text\":\"{}\"}}",
                            r.request.content_type.as_deref().unwrap_or("text/plain"),
                            t.replace('\\', "\\\\").replace('"', "\\\"")
                        )
                    }
                }
                None => String::new(),
            };

            let resp_headers: Vec<String> = r
                .response
                .as_ref()
                .map(|rsp| {
                    rsp.headers
                        .iter()
                        .flat_map(|(n, vs)| {
                            vs.iter()
                                .map(move |v| format!("{{\"name\":\"{}\",\"value\":\"{}\"}}", n, v))
                        })
                        .collect()
                })
                .unwrap_or_default();

            let resp_body = r
                .response
                .as_ref()
                .and_then(|rsp| {
                    rsp.body.as_ref().map(|b| match &b.content {
                        proxy::BodyContent::Text(t) => t.clone(),
                        proxy::BodyContent::Base64(s) => {
                            String::from_utf8_lossy(s.as_bytes()).to_string()
                        }
                        _ => String::new(),
                    })
                })
                .unwrap_or_default();

            let entry = format!(
                r#"    {{
      "startedDateTime":"",
      "time":{time},
      "request":{{
        "method":"{method}",
        "url":"{url}",
        "httpVersion":"{http_ver}",
        "headers":[{req_hdrs}],
        "queryString":[{qs}],
        "headersSize":-1,
        "bodySize":{req_size}
        {post}
      }},
      "response":{{
        "status":{status},
        "statusText":"{status_text}",
        "httpVersion":"{http_ver}",
        "headers":[{resp_hdrs}],
        "content":{{"size":{resp_size},"mimeType":"{mime}","text":"{resp_body}"}},
        "redirectURL":"",
        "headersSize":-1,
        "bodySize":{resp_size}
      }},
      "cache":{{}},
      "timings":{{"send":0,"wait":{time},"receive":0}}
    }}"#,
                time = r.timing.total_duration_ms.unwrap_or(0),
                method = r.request.method,
                url = r.request.uri,
                http_ver = r.metadata.http_version,
                req_hdrs = req_headers.join(","),
                qs = qs_pairs.join(","),
                req_size = r.request.body.as_ref().map(|b| b.size).unwrap_or(0),
                post = post,
                status = r.response.as_ref().map(|rsp| rsp.status_code).unwrap_or(0),
                status_text = r
                    .response
                    .as_ref()
                    .map(|rsp| rsp.status_text.as_str())
                    .unwrap_or(""),
                resp_hdrs = resp_headers.join(","),
                resp_size = r
                    .response
                    .as_ref()
                    .and_then(|rsp| rsp.body.as_ref().map(|b| b.size))
                    .unwrap_or(0),
                mime = r
                    .response
                    .as_ref()
                    .and_then(|rsp| rsp.content_type.as_deref())
                    .unwrap_or("text/plain"),
                resp_body = resp_body
                    .replace('\\', "\\\\")
                    .replace('"', "\\\"")
                    .replace('\n', "\\n")
                    .replace('\r', "\\r"),
            );
            if !entries.is_empty() {
                entries.push_str(",\n");
            }
            entries.push_str(&entry);
        }
    }

    let har = format!(
        r#"{{
  "log": {{
    "version":"1.2",
    "creator":{{"name":"Qianlier","version":"0.1.0"}},
    "entries":[\n{}\n]
  }}
}}"#,
        entries
    );

    if let Ok(home) = std::env::var("HOME") {
        let path = format!("{}/qianlier_export.har", home);
        let _ = std::fs::write(&path, &har);
    }
}
