use std::collections::HashMap;
use std::rc::Rc;

use gpui::{
    div, point, prelude::FluentBuilder, px, App, AppContext, ClickEvent, ClipboardItem, Context,
    Entity, EventEmitter, FocusHandle, Focusable, FontWeight, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, ParentElement, Pixels, Point, Render, SharedString,
    StatefulInteractiveElement, Styled, Subscription, Window,
};
use gpui_component::{
    button::Button,
    h_flex,
    list::{ListItem, ListState},
    tree::{self, TreeItem, TreeState},
    v_flex, ActiveTheme as _, Icon, Sizable,
};
use icons::IconName;

use crate::{
    model::traffic::TrafficStore,
    model::traffic::{record_stable_id, TrafficRecord, ViewMode},
    ui::feedback,
    ui::session_list::TrafficList,
};
use tracing::{error, info};

#[derive(Debug, Clone)]
pub enum TrafficPanelEvent {
    Selected(Rc<TrafficRecord>),
    Cleared,
}

pub struct TrafficPanel {
    focus_handle: FocusHandle,
    tree_state: Entity<TreeState>,
    sequence_tree_state: Entity<TreeState>,
    items: Vec<TreeItem>,
    sequence_items: Vec<TreeItem>,
    records: Vec<Rc<TrafficRecord>>,
    record_count: usize,
    id_to_index: HashMap<String, usize>,
    record_list: Entity<ListState<TrafficList>>,
    context_menu_pos: Option<Point<Pixels>>,
    context_menu_record: Option<Rc<TrafficRecord>>,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<TrafficPanelEvent> for TrafficPanel {}

impl TrafficPanel {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = TrafficStore::global(cx);
        let records: Vec<Rc<TrafficRecord>> = store.records().to_vec();
        let record_count = records.len();
        let id_to_index: HashMap<String, usize> = records
            .iter()
            .enumerate()
            .map(|(i, r)| (record_stable_id(r), i))
            .collect();
        let items = Self::build_items_from_records(&records, &id_to_index);
        let sequence_items = Self::build_sequence_items_from_records(&records);

        let delegate = TrafficList::new(vec![], records.clone());
        let record_list = cx.new(|cx| ListState::new(delegate, window, cx));
        let tree_state = cx.new(|cx| TreeState::new(cx).items(items.clone()));
        let sequence_tree_state = cx.new(|cx| TreeState::new(cx).items(sequence_items.clone()));

        let mut subscriptions = Vec::new();

        let store_sub = cx.observe_global::<TrafficStore>(move |this: &mut TrafficPanel, cx| {
            let store = TrafficStore::global(cx);
            let records: Vec<Rc<TrafficRecord>> = store.records().to_vec();
            // Skip full rebuild if only metadata (selection/filter) changed, not records
            if records.len() == this.record_count {
                cx.notify();
                return;
            }
            this.rebuild_from_records(records, cx);
        });
        subscriptions.push(store_sub);

        Self {
            tree_state,
            sequence_tree_state,
            items,
            sequence_items,
            records,
            record_count,
            id_to_index,
            focus_handle: cx.focus_handle(),
            record_list,
            context_menu_pos: None,
            context_menu_record: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }

    fn build_items_from_records(
        records: &[Rc<TrafficRecord>],
        id_to_index: &HashMap<String, usize>,
    ) -> Vec<TreeItem> {
        let mut ids: Vec<String> = records.iter().map(|r| record_stable_id(r)).collect();
        ids.sort_by(|a, b| {
            let dur_a = id_to_index
                .get(a)
                .and_then(|i| records.get(*i))
                .and_then(|r| r.duration_ms());
            let dur_b = id_to_index
                .get(b)
                .and_then(|i| records.get(*i))
                .and_then(|r| r.duration_ms());
            dur_b.cmp(&dur_a)
        });

        let mut host_map: std::collections::BTreeMap<String, Vec<(String, Rc<TrafficRecord>)>> =
            std::collections::BTreeMap::new();
        for id in &ids {
            if let Some(&idx) = id_to_index.get(id) {
                if let Some(record) = records.get(idx) {
                    let host = record.host().unwrap_or("unknown").to_string();
                    host_map
                        .entry(host)
                        .or_default()
                        .push((id.clone(), record.clone()));
                }
            }
        }

        let mut tree_items: Vec<TreeItem> = Vec::new();
        for (host, host_records) in &host_map {
            let host_id = format!("host_{}", host);
            let count = host_records.len();
            let host_label = if count == 1 {
                format!("{} ({} request)", host, count)
            } else {
                format!("{} ({} requests)", host, count)
            };

            let mut host_item = TreeItem::new(host_id.clone(), host_label);

            let path_items = Self::build_path_tree(host_records);
            for child in path_items {
                host_item = host_item.child(child);
            }

            tree_items.push(host_item);
        }

        tree_items
    }

    fn build_sequence_items_from_records(records: &[Rc<TrafficRecord>]) -> Vec<TreeItem> {
        records
            .iter()
            .map(|record| {
                TreeItem::new(
                    format!("record_{}", record_stable_id(record)),
                    SharedString::from(record.title().to_string()),
                )
            })
            .collect()
    }

    fn build_path_tree(records: &[(String, Rc<TrafficRecord>)]) -> Vec<TreeItem> {
        let mut root_children: std::collections::BTreeMap<String, PathTreeNode> =
            std::collections::BTreeMap::new();

        for (stable_id, record) in records {
            let path = record.path();
            let segments: Vec<&str> = path
                .trim_start_matches('/')
                .split('/')
                .filter(|s| !s.is_empty())
                .collect();

            if segments.is_empty() {
                let node = root_children
                    .entry("/".to_string())
                    .or_insert_with(PathTreeNode::new);
                node.leaves
                    .push((stable_id.clone(), record.title().to_string()));
                continue;
            }

            let last_idx = segments.len() - 1;
            let mut current = &mut root_children;
            for (i, seg) in segments.iter().enumerate() {
                if i == last_idx {
                    let node = current
                        .entry(seg.to_string())
                        .or_insert_with(PathTreeNode::new);
                    node.leaves
                        .push((stable_id.clone(), record.title().to_string()));
                } else {
                    current = &mut current
                        .entry(seg.to_string())
                        .or_insert_with(PathTreeNode::new)
                        .children;
                }
            }
        }

        build_tree_items_from_node(&root_children)
    }
}

struct PathTreeNode {
    children: std::collections::BTreeMap<String, PathTreeNode>,
    leaves: Vec<(String, String)>,
}

impl PathTreeNode {
    fn new() -> Self {
        Self {
            children: std::collections::BTreeMap::new(),
            leaves: Vec::new(),
        }
    }
}

fn build_tree_items_from_node(
    node: &std::collections::BTreeMap<String, PathTreeNode>,
) -> Vec<TreeItem> {
    let mut items = Vec::new();
    for (name, subnode) in node {
        let child_items = if !subnode.children.is_empty() {
            build_tree_items_from_node(&subnode.children)
        } else {
            Vec::new()
        };

        if subnode.children.is_empty() && subnode.leaves.len() == 1 {
            for (stable_id, label) in &subnode.leaves {
                let leaf_id = format!("leaf_{}", stable_id);
                items.push(TreeItem::new(leaf_id, SharedString::from(label.clone())));
            }
        } else {
            let folder_id = format!("dir_{}", name);
            let mut dir_item = TreeItem::new(folder_id, SharedString::from(name.clone()));

            for child in child_items {
                dir_item = dir_item.child(child);
            }

            for (stable_id, label) in &subnode.leaves {
                let leaf_id = format!("leaf_{}", stable_id);
                dir_item =
                    dir_item.child(TreeItem::new(leaf_id, SharedString::from(label.clone())));
            }

            items.push(dir_item);
        }
    }
    items
}

impl TrafficPanel {
    fn set_view_mode(&mut self, mode: ViewMode, cx: &mut Context<Self>) {
        TrafficStore::global_mut(cx).set_view(mode);
        cx.notify();
    }

    pub fn set_host_search(&mut self, host: Option<String>, cx: &mut Context<Self>) {
        TrafficStore::global_mut(cx).set_filter_search(host);
        self.rebuild_items(cx);
        cx.notify();
    }

    pub fn clear_selection(&mut self, cx: &mut Context<Self>) {
        let store = TrafficStore::global_mut(cx);
        if store.selected_id.take().is_some() {
            cx.emit(TrafficPanelEvent::Cleared);
        }
        cx.notify();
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
        let view_mode = TrafficStore::global(cx).view_mode;
        let selected_record = TrafficStore::global(cx).selected_record();

        v_flex()
            .track_focus(&self.focus_handle)
            .size_full()
            .on_mouse_down(MouseButton::Right, {
                let selected = selected_record;
                cx.listener(move |this, _event: &gpui::MouseDownEvent, _window, cx| {
                    if let Some(ref rec) = selected {
                        this.show_context_menu(rec.clone(), point(px(120.), px(40.)), cx);
                    }
                })
            })
            .child(self.render_sidebar_header(cx))
            .child(self.render_search(cx))
            .child(self.render_filter_bar(cx))
            .child(self.render_view_toggle(cx))
            .child(match view_mode {
                ViewMode::Tree => self
                    .render_structure_view(view.clone(), cx)
                    .into_any_element(),
                ViewMode::List => self
                    .render_sequence_view(view.clone(), cx)
                    .into_any_element(),
            })
            .child(self.render_context_menu(cx))
    }
}

impl TrafficPanel {
    fn render_sidebar_header(&self, cx: &Context<Self>) -> impl IntoElement {
        let store = TrafficStore::global(cx);
        let count = store.records().len();
        h_flex()
            .items_center()
            .justify_between()
            .px_3()
            .py_2()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(cx.theme().muted_foreground)
                    .child("REQUESTS"),
            )
            .child(
                h_flex()
                    .gap_2()
                    .items_center()
                    .child(
                        div()
                            .text_xs()
                            .px_2()
                            .py(px(1.))
                            .rounded(cx.theme().radius)
                            .bg(cx.theme().secondary)
                            .text_color(cx.theme().muted_foreground)
                            .child(SharedString::from(format!("{}", count))),
                    )
                    .child(
                        Button::new("clear-all")
                            .small()
                            .child("✕ Clear")
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                TrafficStore::global_mut(cx).clear_all();
                                this.rebuild_from_records(Vec::new(), cx);
                                cx.emit(TrafficPanelEvent::Cleared);
                                cx.notify();
                            })),
                    ),
            )
    }

    fn render_search(&self, cx: &Context<Self>) -> impl IntoElement {
        let store = TrafficStore::global(cx);
        let search_value = store.filter.search.clone().unwrap_or_default();
        let has_search = !search_value.is_empty();
        let search_focus = self.focus_handle.clone();

        h_flex()
            .px_1()
            .py_1()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                h_flex()
                    .w_full()
                    .h(px(28.))
                    .mx(px(7.))
                    .px_2()
                    .items_center()
                    .gap_1()
                    .bg(cx.theme().muted)
                    .border_1()
                    .border_color(cx.theme().border)
                    .rounded(cx.theme().radius)
                    .track_focus(&search_focus)
                    .on_key_down(cx.listener(
                        move |this, event: &KeyDownEvent, _window, cx| {
                            let store = TrafficStore::global_mut(cx);
                            let mut text = store.filter.search.clone().unwrap_or_default();
                            match event.keystroke.key.as_str() {
                                "backspace" => { text.pop(); }
                                "escape" => { text.clear(); }
                                _ => {
                                    if let Some(ref ch) = event.keystroke.key_char {
                                        if !ch.is_empty() { text.push_str(ch); }
                                    }
                                }
                            }
                            let query = if text.is_empty() { None } else { Some(text) };
                            store.set_filter_search(query);
                            this.rebuild_items(cx);
                            cx.notify();
                        },
                    ))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("⌕"),
                    )
                    .child(if has_search {
                        div()
                            .flex_1()
                            .text_xs()
                            .text_color(cx.theme().foreground)
                            .child(SharedString::from(search_value))
                            .into_any_element()
                    } else {
                        div()
                            .flex_1()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child("Filter host, path, status...")
                            .into_any_element()
                    })
                    .child(if has_search {
                        Button::new("search-clear")
                            .small()
                            .child("✕")
                            .on_click(cx.listener(
                                move |this, _: &ClickEvent, _window, cx| {
                                    TrafficStore::global_mut(cx).set_filter_search(None);
                                    this.rebuild_items(cx);
                                    cx.notify();
                                },
                            ))
                            .into_any_element()
                    } else {
                        div().into_any_element()
                    }),
            )
    }

    fn render_filter_bar(&self, cx: &Context<Self>) -> impl IntoElement {
        let filter = TrafficStore::global(cx).filter.status_filter;
        let filter_chips: Vec<_> = [
            (None, "All"),
            (Some(200), "2xx"),
            (Some(300), "3xx"),
            (Some(400), "4xx"),
            (Some(500), "5xx"),
        ]
        .iter()
        .map(|(code, label)| {
            let active = filter == *code;
            let code = *code;
            let mut chip = Button::new(SharedString::from(*label))
                .label(*label)
                .px_2()
                .py(px(1.))
                .text_xs()
                .rounded(cx.theme().radius);
            if active {
                chip = chip
                    .bg(cx.theme().accent)
                    .text_color(cx.theme().foreground)
                    .font_weight(FontWeight::BOLD);
            } else {
                chip = chip
                    .text_color(cx.theme().muted_foreground)
                    .font_weight(FontWeight::NORMAL);
            }
            chip.on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                TrafficStore::global_mut(cx).set_filter_status(code);
                this.rebuild_items(cx);
                cx.notify();
            }))
        })
        .collect();

        let mut children: Vec<gpui::AnyElement> = filter_chips
            .into_iter()
            .map(|b| b.into_any_element())
            .collect();

        // HTTPS filter
        {
            let tls_active = TrafficStore::global(cx).filter.tls_filter == Some(true);
            let mut chip = Button::new("filter-https")
                .px_2()
                .py(px(1.))
                .text_xs()
                .rounded(cx.theme().radius)
                .child("HTTPS");
            if tls_active {
                chip = chip
                    .bg(cx.theme().accent)
                    .text_color(cx.theme().foreground)
                    .font_weight(FontWeight::BOLD);
            } else {
                chip = chip
                    .text_color(cx.theme().muted_foreground)
                    .font_weight(FontWeight::NORMAL);
            }
            children.push(
                chip.on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    let store = TrafficStore::global_mut(cx);
                    let current = store.filter.tls_filter;
                    store.set_filter_tls(if current == Some(true) {
                        None
                    } else {
                        Some(true)
                    });
                    drop(store);
                    this.rebuild_items(cx);
                    cx.notify();
                }))
                .into_any_element(),
            );
        }

        let host_search = TrafficStore::global(cx).filter.search.clone();
        if let Some(ref host) = host_search {
            let h = host.clone();
            children.push(
                h_flex()
                    .gap_1()
                    .items_center()
                    .px_1()
                    .rounded(cx.theme().radius)
                    .bg(cx.theme().accent)
                    .child(
                        div()
                            .text_xs()
                            .px_1()
                            .text_color(cx.theme().foreground)
                            .child(SharedString::from(format!("Host: {}", h))),
                    )
                    .child(
                        Button::new("clear-host-filter")
                            .small()
                            .child("✕")
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                TrafficStore::global_mut(cx).set_filter_search(None);
                                this.rebuild_items(cx);
                                cx.notify();
                            })),
                    )
                    .into_any_element(),
            );
        }

        div()
            .id("filter-bar-container")
            .overflow_x_scroll()
            .child(
                h_flex()
                    .gap_1()
                    .p_1()
                    .items_center()
                    .flex_shrink_0()
                    .children(children),
            )
    }

    fn show_context_menu(
        &mut self,
        record: Rc<TrafficRecord>,
        position: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        self.context_menu_record = Some(record);
        self.context_menu_pos = Some(position);
        cx.notify();
    }

    fn dismiss_context_menu(&mut self, cx: &mut Context<Self>) {
        self.context_menu_pos = None;
        self.context_menu_record = None;
        cx.notify();
    }

    fn render_context_menu(&self, cx: &Context<Self>) -> impl IntoElement {
        let pos = match self.context_menu_pos {
            Some(p) => p,
            None => return div().into_any_element(),
        };
        let record = match &self.context_menu_record {
            Some(r) => r.clone(),
            None => return div().into_any_element(),
        };

        let r1 = record.clone();
        let r2 = record.clone();
        let _r3 = record.clone();
        let host = record.as_proxy().and_then(|p| p.request.host.clone());

        div()
            .absolute()
            .left(pos.x)
            .top(pos.y)
            .bg(cx.theme().background)
            .border_1()
            .border_color(cx.theme().border)
            .rounded(cx.theme().radius)
            .shadow_lg()
            .w(px(200.))
            .child(v_flex().children(vec![
                    Button::new("ctx-copy-url")
                        .w_full()
                        .small()
                        .icon(IconName::Copy)
                        .child(div().text_xs().child("Copy URL"))
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            if let Some(url) = crate::util::clipboard::copy_url(&r1) {
                                cx.write_to_clipboard(ClipboardItem::new_string(url.clone()));
                                feedback::success(window, cx, SharedString::from("URL copied to clipboard"));
                            }
                            this.dismiss_context_menu(cx);
                        }))
                        .into_any_element(),
                    Button::new("ctx-copy-curl")
                        .w_full()
                        .small()
                        .icon(IconName::Terminal)
                        .child(div().text_xs().child("Copy as cURL"))
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            if let Some(cmd) = crate::util::clipboard::copy_as_curl(&r2) {
                                cx.write_to_clipboard(ClipboardItem::new_string(cmd));
                                feedback::success(window, cx, SharedString::from("cURL command copied to clipboard"));
                            }
                            this.dismiss_context_menu(cx);
                        }))
                        .into_any_element(),
                    Button::new("ctx-focus-host")
                        .w_full()
                        .small()
                        .icon(IconName::Filter)
                        .child(div().text_xs().child("Focus Host"))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                            if let Some(ref h) = host {
                                TrafficStore::global_mut(cx).set_filter_search(Some(h.clone()));
                                this.rebuild_items(cx);
                            }
                            this.dismiss_context_menu(cx);
                        }))
                        .into_any_element(),
                    Button::new("ctx-export-har")
                        .w_full()
                        .small()
                        .icon(IconName::Download)
                        .child(div().text_xs().child("Export as HAR"))
                        .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                            let flat: Vec<&proxy::TrafficRecord> =
                                this.records.iter().filter_map(|r| r.as_proxy()).collect();
                            if !flat.is_empty() {
                                match proxy::har::export_har(&flat) {
                                    Ok(har_json) => {
                                        let export_dir = paths::config_dir().join("exports");
                                        if let Err(e) = std::fs::create_dir_all(&export_dir) {
                                            feedback::error(
                                                window,
                                                cx,
                                                SharedString::from(format!(
                                                    "HAR export failed: {}",
                                                    e
                                                )),
                                            );
                                            error!("Failed to create HAR export dir: {}", e);
                                        } else {
                                            let timestamp =
                                                chrono::Utc::now().format("%Y%m%d_%H%M%S");
                                            let filename = format!("qianlier_{}.har", timestamp);
                                            let path = export_dir.join(&filename);
                                            if let Err(e) = std::fs::write(&path, &har_json) {
                                                feedback::error(
                                                    window,
                                                    cx,
                                                    SharedString::from(format!(
                                                        "HAR export failed: {}",
                                                        e
                                                    )),
                                                );
                                                error!("Failed to save HAR: {}", e);
                                            } else {
                                                feedback::success(
                                                    window,
                                                    cx,
                                                    SharedString::from(format!(
                                                        "HAR exported: {}",
                                                        filename
                                                    )),
                                                );
                                                info!("HAR exported to {:?}", path);
                                            }
                                        }
                                    }
                                    Err(e) => {
                                        feedback::error(
                                            window,
                                            cx,
                                            SharedString::from(format!("HAR export failed: {}", e)),
                                        );
                                        error!("HAR export failed: {}", e);
                                    }
                                }
                            } else {
                                feedback::error(window, cx, "No proxy records to export");
                            }
                            this.dismiss_context_menu(cx);
                        }))
                        .into_any_element(),
                ]))
            .into_any_element()
    }

    fn rebuild_items(&mut self, cx: &mut Context<Self>) {
        let store = TrafficStore::global(cx);
        let all = store.filter.apply_to_records(store.records());
        self.rebuild_from_records(all, cx);
    }

    fn rebuild_from_records(&mut self, records: Vec<Rc<TrafficRecord>>, cx: &mut Context<Self>) {
        let selected_id = TrafficStore::global(cx).selected_id.clone();
        let id_to_index: HashMap<String, usize> = records
            .iter()
            .enumerate()
            .map(|(i, r)| (record_stable_id(r), i))
            .collect();
        let items = Self::build_items_from_records(&records, &id_to_index);
        let sequence_items = Self::build_sequence_items_from_records(&records);

        self.records = records;
        self.id_to_index = id_to_index;
        self.items = items;
        self.sequence_items = sequence_items;

        let selection_still_valid = selected_id
            .as_ref()
            .and_then(|id| self.id_to_index.get(id))
            .is_some();
        if !selection_still_valid {
            cx.emit(TrafficPanelEvent::Cleared);
        }

        self.tree_state.update(cx, |state, cx| {
            state.set_items(self.items.clone(), cx);
        });
        self.sequence_tree_state.update(cx, |state, cx| {
            state.set_items(self.sequence_items.clone(), cx);
        });
        cx.notify();
    }

    fn render_view_toggle(&self, cx: &Context<Self>) -> impl IntoElement {
        h_flex()
            .gap(px(0.))
            .px_1()
            .py_1()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(self.view_button("⊞ Tree", ViewMode::Tree, cx))
            .child(self.view_button("☰ List", ViewMode::List, cx))
    }

    fn view_button(&self, label: &str, mode: ViewMode, cx: &Context<Self>) -> gpui::AnyElement {
        let is_active = TrafficStore::global(cx).view_mode == mode;
        let id = if matches!(mode, ViewMode::Tree) {
            "view-toggle-tree"
        } else {
            "view-toggle-list"
        };
        let mut btn = Button::new(id).px_2().py(px(1.)).text_xs();
        if is_active {
            btn = btn
                .font_weight(FontWeight::BOLD)
                .bg(cx.theme().accent)
                .text_color(cx.theme().foreground);
        } else {
            btn = btn
                .font_weight(FontWeight::NORMAL)
                .text_color(cx.theme().muted_foreground);
        }
        btn.on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
            this.set_view_mode(mode, cx);
        }))
        .child(SharedString::from(label.to_string()))
        .into_any_element()
    }

    fn render_structure_view(&self, view: Entity<Self>, cx: &Context<Self>) -> impl IntoElement {
        tree::tree(
            &self.tree_state,
            move |ix, entry, _selected, _window, cx| {
                view.update(cx, |this, cx| {
                    let item = entry.item();
                    let depth = entry.depth();
                    let is_folder = entry.is_folder();

                    if is_folder && depth == 0 {
                        let icon_color = cx.theme().muted_foreground;
                        ListItem::new(ix).w_full().px_3().py_1().child(
                            h_flex()
                                .w_full()
                                .gap_2()
                                .items_center()
                                .child(Icon::new(IconName::Globe).text_color(icon_color))
                                .child(
                                    div()
                                        .flex_1()
                                        .font_weight(FontWeight::BOLD)
                                        .text_xs()
                                        .truncate()
                                        .text_color(cx.theme().foreground)
                                        .child(item.label.clone()),
                                ),
                        )
                    } else if is_folder {
                        ListItem::new(ix)
                            .w_full()
                            .pl(px(16.) * depth as f32 + px(12.))
                            .child(
                                div()
                                    .text_xs()
                                    .font_family("monospace")
                                    .text_color(cx.theme().muted_foreground)
                                    .child(item.label.clone()),
                            )
                    } else {
                        let stable_id = item.id.strip_prefix("leaf_");
                        let record_idx = stable_id.and_then(|id| this.id_to_index.get(id));
                        let record = record_idx.and_then(|&i| this.records.get(i));

                        let is_selected = match (&TrafficStore::global(cx).selected_record(), record) {
                            (Some(sel), Some(rec)) => Rc::ptr_eq(&sel, rec),
                            _ => false,
                        };

                        let method = record.map(|r| r.method().to_string()).unwrap_or_default();
                        let _path = record.map(|r| r.path().to_string()).unwrap_or_default();
                        let status = record
                            .and_then(|r| r.status_code())
                            .map(|c| c.to_string())
                            .unwrap_or_else(|| "-".to_string());
                        let duration = record
                            .and_then(|r| r.duration_ms())
                            .map(|d| format!("{}ms", d))
                            .unwrap_or_else(|| "-".to_string());
                        let is_tls = record.map_or(false, |r| {
                            r.as_proxy().map_or(false, |p| p.metadata.tls_enabled)
                        });

                        let method_color = match method.as_str() {
                            "GET" => cx.theme().info,
                            "POST" => cx.theme().success,
                            "DEL" => cx.theme().danger,
                            "PUT" | "PATCH" => cx.theme().warning,
                            _ => cx.theme().muted_foreground,
                        };

                        let status_color = match status.parse::<u16>() {
                            Ok(c) if (200..=299).contains(&c) => cx.theme().success,
                            Ok(c) if (300..=399).contains(&c) => cx.theme().info,
                            Ok(c) if (400..=499).contains(&c) => cx.theme().warning,
                            Ok(_) => cx.theme().danger,
                            Err(_) => cx.theme().muted_foreground,
                        };

                        let leaf_name = item.label.clone();
                        let indent = px(16.) * depth as f32 + px(12.);

                        let mut list_item = ListItem::new(ix).w_full().pl(indent);

                        if is_selected {
                            list_item = list_item
                                .border_l_2()
                                .border_color(cx.theme().accent)
                                .bg(cx.theme().accent);
                        }

                        list_item
                            .child(
                                h_flex()
                                    .w_full()
                                    .gap_1()
                                    .items_center()
                                    .child(
                                        div()
                                            .min_w(px(38.))
                                            .text_center()
                                            .px(px(2.))
                                            .py(px(1.))
                                            .rounded(cx.theme().radius)
                                            .bg(method_color.opacity(0.15))
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(method_color)
                                            .child(SharedString::from(method)),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w(px(0.))
                                            .text_xs()
                                            .font_family("monospace")
                                            .truncate()
                                            .text_color(cx.theme().foreground)
                                            .child(leaf_name),
                                    )
                                    .child(
                                        h_flex()
                                            .gap(px(2.))
                                            .items_center()
                                            .child(
                                                div()
                                                    .font_weight(FontWeight(600.0))
                                                    .text_xs()
                                                    .text_color(status_color)
                                                    .child(SharedString::from(status)),
                                            )
                                            .child(if is_tls {
                                                div()
                                                    .text_xs()
                                                    .text_color(cx.theme().success)
                                                    .child("\u{1F512}")
                                                    .into_any_element()
                                            } else {
                                                div().into_any_element()
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .text_color(cx.theme().muted_foreground)
                                            .child(SharedString::from(duration)),
                                    ),
                            )
                            .on_click({
                                let record = record.cloned();
                                cx.listener(move |_this, _: &ClickEvent, _window, cx| {
                                    if let Some(ref r) = record {
                                        TrafficStore::global_mut(cx).select(Some(record_stable_id(r)));
                                        cx.emit(TrafficPanelEvent::Selected(r.clone()));
                                    }
                                })
                            })
                    }
                })
            },
        )
        .border_b_1()
        .border_color(cx.theme().border)
    }

    fn render_sequence_view(&self, view: Entity<Self>, cx: &Context<Self>) -> impl IntoElement {
        v_flex().size_full().child(
            tree::tree(
                &self.sequence_tree_state,
                move |ix, entry, _selected, _window, cx| {
                    view.update(cx, |this, cx| {
                        let item = entry.item();
                        let stable_id = item.id.strip_prefix("record_");
                        let record_idx = stable_id.and_then(|id| this.id_to_index.get(id));
                        let record = record_idx.and_then(|&i| this.records.get(i));
                        let is_selected = match (&TrafficStore::global(cx).selected_record(), record) {
                            (Some(sel), Some(rec)) => Rc::ptr_eq(&sel, rec),
                            _ => false,
                        };

                        let method = record.map(|r| r.method().to_string()).unwrap_or_default();
                        let host = record
                            .and_then(|r| r.host().map(|h| h.to_string()))
                            .unwrap_or_else(|| "-".to_string());
                        let path = record.map(|r| r.path().to_string()).unwrap_or_default();
                        let status = record
                            .and_then(|r| r.status_code())
                            .map(|c| c.to_string())
                            .unwrap_or_else(|| "-".to_string());
                        let duration = record
                            .and_then(|r| r.duration_ms())
                            .map(|d| format!("{}ms", d))
                            .unwrap_or_else(|| "-".to_string());
                        let is_tls = record.map_or(false, |r| {
                            r.as_proxy().map_or(false, |p| p.metadata.tls_enabled)
                        });

                        let method_color = match method.as_str() {
                            "GET" => cx.theme().info,
                            "POST" => cx.theme().success,
                            "DELETE" => cx.theme().danger,
                            "PUT" | "PATCH" => cx.theme().warning,
                            _ => cx.theme().muted_foreground,
                        };

                        let status_color = match status.parse::<u16>() {
                            Ok(c) if (200..=299).contains(&c) => cx.theme().success,
                            Ok(c) if (300..=399).contains(&c) => cx.theme().info,
                            Ok(c) if (400..=499).contains(&c) => cx.theme().warning,
                            Ok(_) => cx.theme().danger,
                            Err(_) => cx.theme().muted_foreground,
                        };

                        let mut item = ListItem::new(ix).w_full().px_2();

                        if is_selected {
                            item = item
                                .border_l_2()
                                .border_color(cx.theme().accent)
                                .bg(cx.theme().accent);
                        }

                        item.child(
                            h_flex()
                                .w_full()
                                .gap_1()
                                .items_center()
                                .child(
                                    div()
                                        .min_w(px(38.))
                                        .text_center()
                                        .px(px(2.))
                                        .py(px(1.))
                                        .rounded(cx.theme().radius)
                                        .bg(method_color.opacity(0.15))
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(method_color)
                                        .child(SharedString::from(method)),
                                )
                                .child(
                                    v_flex()
                                        .flex_1()
                                        .min_w(px(0.))
                                        .child(
                                            div()
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_xs()
                                                .truncate()
                                                .text_color(cx.theme().foreground)
                                                .child(SharedString::from(host)),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .font_family("monospace")
                                                .truncate()
                                                .text_color(cx.theme().muted_foreground)
                                                .child(SharedString::from(path)),
                                        ),
                                )
                                .child(
                                    v_flex()
                                        .min_w(px(60.))
                                        .items_end()
                                        .child(
                                            h_flex()
                                                .gap(px(2.))
                                                .items_center()
                                                .child(
                                                    div()
                                                        .font_weight(FontWeight(600.0))
                                                        .text_xs()
                                                        .text_color(status_color)
                                                        .child(SharedString::from(status)),
                                                )
                                                .child(if is_tls {
                                                    div()
                                                        .text_xs()
                                                        .text_color(cx.theme().success)
                                                        .child("\u{1F512}")
                                                        .into_any_element()
                                                } else {
                                                    div().into_any_element()
                                                }),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .child(SharedString::from(duration)),
                                        ),
                                ),
                        )
                        .on_click({
                            let record = record.cloned();
                            cx.listener(move |_this, _: &ClickEvent, _window, cx| {
                                if let Some(ref r) = record {
                                    TrafficStore::global_mut(cx).select(Some(record_stable_id(r)));
                                    cx.emit(TrafficPanelEvent::Selected(r.clone()));
                                }
                            })
                        })
                    })
                },
            )
            .border_b_1()
            .border_color(cx.theme().border),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn proxy_record(id: &str, host: &str, path: &str, duration_ms: u64) -> Rc<TrafficRecord> {
        Rc::new(TrafficRecord::Proxy(proxy::TrafficRecord {
            id: id.to_string(),
            request: proxy::RequestRecord {
                method: "GET".to_string(),
                uri: format!("https://{}{}", host, path),
                scheme: Some("https".to_string()),
                host: Some(host.to_string()),
                path: path.to_string(),
                query: None,
                headers: std::collections::HashMap::new(),
                body: None,
                content_type: None,
                content_length: None,
            },
            response: Some(proxy::ResponseRecord {
                status_code: 200,
                status_text: String::new(),
                headers: std::collections::HashMap::new(),
                body: None,
                content_type: None,
                content_length: None,
            }),
            timing: proxy::TimingRecord {
                start_time: 0,
                dns_end: None,
                connect_end: None,
                tls_end: None,
                request_time: None,
                ttfb: None,
                response_time: None,
                end_time: None,
                total_duration_ms: Some(duration_ms),
            },
            metadata: proxy::MetadataRecord {
                client_addr: String::new(),
                server_addr: String::new(),
                tls_enabled: true,
                tls_version: None,
                cipher_suite: None,
                http_version: "HTTP/1.1".to_string(),
                tags: Vec::new(),
                notes: None,
            },
        }))
    }

    fn collect_leaf_ids(items: &[TreeItem], ids: &mut Vec<String>) {
        for item in items {
            let id = item.id.to_string();
            if id.starts_with("leaf_") {
                ids.push(id);
            }
            collect_leaf_ids(&item.children, ids);
        }
    }

    #[test]
    fn tree_leaf_ids_resolve_to_records_after_sorting() {
        let records = vec![
            proxy_record("short", "api.example.test", "/v1/users", 10),
            proxy_record("long", "api.example.test", "/v1/projects", 50),
        ];
        let id_to_index: HashMap<String, usize> = records
            .iter()
            .enumerate()
            .map(|(index, record)| (record_stable_id(record), index))
            .collect();

        let items = TrafficPanel::build_items_from_records(&records, &id_to_index);
        let mut leaf_ids = Vec::new();
        collect_leaf_ids(&items, &mut leaf_ids);

        assert_eq!(leaf_ids.len(), 2);
        for leaf_id in leaf_ids {
            let stable_id = leaf_id.trim_start_matches("leaf_");
            let Some(record_index) = id_to_index.get(stable_id) else {
                panic!("leaf id did not map to a record: {}", leaf_id);
            };
            assert_eq!(record_stable_id(&records[*record_index]), stable_id);
        }
    }
}
