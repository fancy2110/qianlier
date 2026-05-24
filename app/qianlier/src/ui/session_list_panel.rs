use std::rc::Rc;

use gpui::{
    div, point, prelude::FluentBuilder, px, App, AppContext, ClickEvent, Context, Entity,
    EventEmitter, FocusHandle, Focusable, FontWeight, InteractiveElement, IntoElement, MouseButton,
    ParentElement, Pixels, Point, Render, SharedString, Styled, Subscription, Window,
};
use gpui_component::{
    button::Button,
    h_flex,
    list::{ListItem, ListState},
    tree::{self, TreeItem, TreeState},
    v_flex, ActiveTheme as _, Icon, Selectable, Sizable,
};
use icons::IconName;

use crate::{
    model::traffic::TrafficRecord,
    model::traffic::TrafficStore,
    service::Service,
    ui::{device_list::ModePanel, session_list::TrafficList},
};
use settings::DaoSettings;

#[derive(Debug, Clone)]
pub enum TrafficPanelEvent {
    Selected(Rc<TrafficRecord>),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum ViewMode {
    Structure,
    Sequence,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum SortColumn {
    Method,
    Host,
    Path,
    Status,
    Size,
    Duration,
}

impl SortColumn {
    fn label(&self) -> &str {
        match self {
            SortColumn::Method => "Method",
            SortColumn::Host => "Host",
            SortColumn::Path => "Path",
            SortColumn::Status => "Status",
            SortColumn::Size => "Size",
            SortColumn::Duration => "Time",
        }
    }
}

pub struct TrafficPanel {
    focus_handle: FocusHandle,
    tree_state: Entity<TreeState>,
    items: Vec<TreeItem>,
    records: Vec<Rc<TrafficRecord>>,
    record_list: Entity<ListState<TrafficList>>,
    mode_panel: Entity<ModePanel>,
    selected_record: Option<Rc<TrafficRecord>>,
    view_mode: ViewMode,
    sort_column: SortColumn,
    sort_ascending: bool,
    status_filter: Option<u16>,
    host_search: Option<String>,
    tls_filter: Option<bool>,
    context_menu_pos: Option<Point<Pixels>>,
    context_menu_record: Option<Rc<TrafficRecord>>,
    _subscriptions: Vec<Subscription>,
    _traffic_task: gpui::Task<()>,
}

impl EventEmitter<TrafficPanelEvent> for TrafficPanel {}

impl TrafficPanel {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let store = TrafficStore::global(cx);
        let records: Vec<Rc<TrafficRecord>> = store.records().to_vec();
        let items = Self::build_items_from_records(&records, SortColumn::Duration, true);

        let delegate = TrafficList::new(vec![], records.clone());
        let record_list = cx.new(|cx| ListState::new(delegate, window, cx));
        let tree_state = cx.new(|cx| TreeState::new(cx).items(items.clone()));

        let mut subscriptions = Vec::new();

        let store_sub = cx.observe_global::<TrafficStore>(move |this: &mut TrafficPanel, cx| {
            let store = TrafficStore::global(cx);
            let records: Vec<Rc<TrafficRecord>> = store.records().to_vec();
            this.items =
                Self::build_items_from_records(&records, this.sort_column, this.sort_ascending);
            this.records = records;
            this.tree_state.update(cx, |state, cx| {
                state.set_items(this.items.clone(), cx);
            });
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
            records,
            focus_handle: cx.focus_handle(),
            record_list,
            mode_panel: cx.new(|cx| ModePanel::new(window, cx)),
            selected_record: None,
            view_mode: ViewMode::Sequence,
            sort_column: SortColumn::Duration,
            sort_ascending: true,
            status_filter: None,
            host_search: None,
            tls_filter: None,
            context_menu_pos: None,
            context_menu_record: None,
            _subscriptions: subscriptions,
            _traffic_task: traffic_task,
        }
    }

    pub fn view(window: &mut Window, cx: &mut App) -> Entity<Self> {
        cx.new(|cx| Self::new(window, cx))
    }

    fn sort_records(
        records: &mut [Rc<TrafficRecord>],
        sort_column: SortColumn,
        sort_ascending: bool,
    ) {
        records.sort_by(|a, b| {
            let cmp = match sort_column {
                SortColumn::Method => a.method().cmp(b.method()),
                SortColumn::Host => a.host().cmp(&b.host()),
                SortColumn::Path => a.path().cmp(b.path()),
                SortColumn::Status => a.status_code().cmp(&b.status_code()),
                SortColumn::Size => a.response_size().cmp(&b.response_size()),
                SortColumn::Duration => a.duration_ms().cmp(&b.duration_ms()),
            };
            if sort_ascending {
                cmp
            } else {
                cmp.reverse()
            }
        });
    }

    fn build_items_from_records(
        records: &[Rc<TrafficRecord>],
        sort_column: SortColumn,
        sort_ascending: bool,
    ) -> Vec<TreeItem> {
        let mut sorted: Vec<Rc<TrafficRecord>> = records.to_vec();
        Self::sort_records(&mut sorted, sort_column, sort_ascending);
        sorted
            .iter()
            .enumerate()
            .map(|(i, record)| {
                let id = format!("record_{}", i);
                let title = record.title().to_string();
                TreeItem::new(id, title)
            })
            .collect()
    }

    fn toggle_sort(&mut self, column: SortColumn, cx: &mut Context<Self>) {
        if self.sort_column == column {
            self.sort_ascending = !self.sort_ascending;
        } else {
            self.sort_column = column;
            self.sort_ascending = true;
        }
        self.items =
            Self::build_items_from_records(&self.records, self.sort_column, self.sort_ascending);
        self.tree_state.update(cx, |state, cx| {
            state.set_items(self.items.clone(), cx);
        });
        cx.notify();
    }

    fn set_view_mode(&mut self, mode: ViewMode, cx: &mut Context<Self>) {
        self.view_mode = mode;
        cx.notify();
    }

    pub fn set_host_search(&mut self, host: Option<String>, cx: &mut Context<Self>) {
        self.host_search = host;
        self.rebuild_items(cx);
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
        let view_mode = self.view_mode;
        let sort_column = self.sort_column;
        let sort_ascending = self.sort_ascending;

        v_flex()
            .track_focus(&self.focus_handle)
            .size_full()
            .on_mouse_down(MouseButton::Right, {
                let selected = self.selected_record.clone();
                cx.listener(move |this, _event: &gpui::MouseDownEvent, _window, cx| {
                    if let Some(ref rec) = selected {
                        this.show_context_menu(rec.clone(), point(px(120.), px(40.)), cx);
                    }
                })
            })
            .child(self.render_sidebar_header(cx))
            .child(self.render_filter_bar(cx))
            .child(self.render_view_toggle(cx))
            .child(match view_mode {
                ViewMode::Structure => self
                    .render_structure_view(view.clone(), cx)
                    .into_any_element(),
                ViewMode::Sequence => self
                    .render_sequence_view(view.clone(), cx)
                    .into_any_element(),
            })
            .child(self.mode_panel.clone())
            .child(self.render_sidebar_footer(cx))
            .child(self.render_context_menu(cx))
    }
}

impl TrafficPanel {
    fn filtered_records(&self) -> Vec<Rc<TrafficRecord>> {
        let filter = self.status_filter;
        self.records
            .iter()
            .filter(|r| match filter {
                None => true,
                Some(code) => r.status_code().map_or(false, |s| s / 100 == code / 100),
            })
            .cloned()
            .collect()
    }

    fn render_sidebar_header(&self, cx: &Context<Self>) -> impl IntoElement {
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
                div()
                    .text_xs()
                    .px_2()
                    .py(px(1.))
                    .rounded(cx.theme().radius)
                    .bg(cx.theme().secondary)
                    .text_color(cx.theme().muted_foreground)
                    .child(SharedString::from(format!("{}", self.records.len()))),
            )
    }

    fn render_sidebar_footer(&self, cx: &Context<Self>) -> impl IntoElement {
        let port = DaoSettings::global(cx).http_port.unwrap_or(8080);
        let total_size: u64 = self.records.iter().filter_map(|r| r.response_size()).sum();
        let traffic = format_size(total_size);
        h_flex()
            .items_center()
            .gap_2()
            .px_3()
            .py_1()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(SharedString::from(format!("Proxy :{}", port))),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("|"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(SharedString::from(format!(
                        "{} requests",
                        self.records.len()
                    ))),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child("|"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(SharedString::from(traffic)),
            )
    }

    fn render_filter_bar(&self, cx: &Context<Self>) -> impl IntoElement {
        let filter = self.status_filter;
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
                .px_2()
                .py(px(1.))
                .text_xs()
                .rounded_full();
            if active {
                chip = chip
                    .bg(cx.theme().accent)
                    .text_color(cx.theme().foreground)
                    .font_weight(FontWeight::BOLD);
            } else {
                chip = chip
                    .bg(cx.theme().secondary)
                    .text_color(cx.theme().muted_foreground)
                    .font_weight(FontWeight::NORMAL);
            }
            chip.on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                this.status_filter = code;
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
            let active = self.tls_filter == Some(true);
            let mut chip = Button::new("filter-https")
                .px_2()
                .py(px(1.))
                .text_xs()
                .rounded_full()
                .child("HTTPS");
            if active {
                chip = chip
                    .bg(cx.theme().accent)
                    .text_color(cx.theme().foreground)
                    .font_weight(FontWeight::BOLD);
            } else {
                chip = chip
                    .bg(cx.theme().secondary)
                    .text_color(cx.theme().muted_foreground)
                    .font_weight(FontWeight::NORMAL);
            }
            children.push(
                chip.on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                    this.tls_filter = if this.tls_filter == Some(true) {
                        None
                    } else {
                        Some(true)
                    };
                    this.rebuild_items(cx);
                    cx.notify();
                }))
                .into_any_element(),
            );
        }

        if let Some(ref host) = self.host_search {
            let h = host.clone();
            children.push(
                h_flex()
                    .gap_1()
                    .items_center()
                    .px_1()
                    .rounded(cx.theme().radius)
                    .bg(cx.theme().info)
                    .child(
                        div()
                            .text_xs()
                            .px_1()
                            .child(SharedString::from(format!("Host: {}", h))),
                    )
                    .child(
                        Button::new("clear-host-filter")
                            .small()
                            .child("✕")
                            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                this.host_search = None;
                                this.rebuild_items(cx);
                                cx.notify();
                            })),
                    )
                    .into_any_element(),
            );
        }

        h_flex().gap_1().p_1().items_center().children(children)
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
        let r3 = record.clone();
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
                        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                            let _ = crate::util::clipboard::copy_url(&r1);
                            this.dismiss_context_menu(cx);
                        }))
                        .into_any_element(),
                    Button::new("ctx-copy-curl")
                        .w_full()
                        .small()
                        .icon(IconName::Terminal)
                        .child(div().text_xs().child("Copy as cURL"))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                            let _ = crate::util::clipboard::copy_as_curl(&r2);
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
                                this.host_search = Some(h.clone());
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
                        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                            let flat: Vec<&proxy::TrafficRecord> =
                                this.records.iter().filter_map(|r| r.as_proxy()).collect();
                            if !flat.is_empty() {
                                let _ = proxy::har::export_har(&flat);
                            }
                            this.dismiss_context_menu(cx);
                        }))
                        .into_any_element(),
                ]))
            .into_any_element()
    }

    fn rebuild_items(&mut self, cx: &mut Context<Self>) {
        let store = TrafficStore::global(cx);
        let mut all: Vec<Rc<TrafficRecord>> = store.records().to_vec();
        if let Some(code) = self.status_filter {
            all.retain(|r| r.status_code().map_or(false, |s| s / 100 == code / 100));
        }
        if let Some(ref host) = self.host_search {
            let h = host.to_lowercase();
            all.retain(|r| {
                r.as_proxy().map_or(false, |p| {
                    p.request
                        .host
                        .as_deref()
                        .unwrap_or("")
                        .to_lowercase()
                        .contains(&h)
                })
            });
        }
        if self.tls_filter == Some(true) {
            all.retain(|r| r.as_proxy().map_or(false, |p| p.metadata.tls_enabled));
        }
        self.records = all;
        self.items =
            Self::build_items_from_records(&self.records, self.sort_column, self.sort_ascending);
        self.tree_state.update(cx, |state, cx| {
            state.set_items(self.items.clone(), cx);
        });
    }

    fn render_view_toggle(&self, cx: &Context<Self>) -> impl IntoElement {
        h_flex()
            .gap_1()
            .px_1()
            .py_1()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(self.view_button("Structure", ViewMode::Structure, cx))
            .child(self.view_button("Sequence", ViewMode::Sequence, cx))
    }

    fn view_button(&self, label: &str, mode: ViewMode, cx: &Context<Self>) -> gpui::AnyElement {
        let is_active = self.view_mode == mode;
        let id = if label == "Structure" {
            "view-toggle-structure"
        } else {
            "view-toggle-sequence"
        };
        Button::new(id)
            .px_2()
            .py(px(2.))
            .text_xs()
            .font_weight(if is_active {
                FontWeight::BOLD
            } else {
                FontWeight::NORMAL
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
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
                    let icon: Option<IconName> = if !entry.is_folder() {
                        None
                    } else if entry.depth() == 0 {
                        Some(IconName::Globe)
                    } else {
                        None
                    };

                    let record = this.records.get(ix);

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
                        .on_click({
                            let record = record.cloned();
                            let view = view.clone();
                            cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                if let Some(ref r) = record {
                                    this.selected_record = Some(r.clone());
                                    cx.emit(TrafficPanelEvent::Selected(r.clone()));
                                }
                            })
                        })
                })
            },
        )
        .border_b_1()
        .border_color(cx.theme().border)
    }

    fn render_sequence_view(&self, view: Entity<Self>, cx: &Context<Self>) -> impl IntoElement {
        let sort_column = self.sort_column;
        let sort_ascending = self.sort_ascending;

        v_flex()
            .size_full()
            .child(self.render_column_headers(cx))
            .child(
                tree::tree(
                    &self.tree_state,
                    move |ix, entry, _selected, _window, cx| {
                        view.update(cx, |this, cx| {
                            let record = this.records.get(ix);

                            let method = record.map(|r| r.method().to_string()).unwrap_or_default();
                            let host = record
                                .and_then(|r| r.host().map(|h| h.to_string()))
                                .unwrap_or_else(|| "-".to_string());
                            let path = record.map(|r| r.path().to_string()).unwrap_or_default();
                            let status = record
                                .and_then(|r| r.status_code())
                                .map(|c| c.to_string())
                                .unwrap_or_else(|| "-".to_string());
                            let size = record
                                .and_then(|r| r.response_size())
                                .map(|s| format_size(s))
                                .unwrap_or_else(|| "-".to_string());
                            let duration = record
                                .and_then(|r| r.duration_ms())
                                .map(|d| format!("{}ms", d))
                                .unwrap_or_else(|| "-".to_string());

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

                            ListItem::new(ix)
                                .w_full()
                                .px_2()
                                .child(
                                    h_flex()
                                        .w_full()
                                        .gap_1()
                                        .items_center()
                                        .child(
                                            div()
                                                .w(px(52.))
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(method_color)
                                                .child(SharedString::from(method)),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .text_xs()
                                                .truncate()
                                                .text_color(cx.theme().foreground)
                                                .child(SharedString::from(host)),
                                        )
                                        .child(
                                            div()
                                                .flex_1()
                                                .text_xs()
                                                .font_family("monospace")
                                                .truncate()
                                                .text_color(cx.theme().muted_foreground)
                                                .child(SharedString::from(path)),
                                        )
                                        .child(
                                            div()
                                                .w(px(40.))
                                                .text_xs()
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(status_color)
                                                .child(SharedString::from(status)),
                                        )
                                        .child(
                                            div()
                                                .w(px(48.))
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .child(SharedString::from(size)),
                                        )
                                        .child(
                                            div()
                                                .w(px(52.))
                                                .text_xs()
                                                .font_family("monospace")
                                                .text_color(cx.theme().muted_foreground)
                                                .child(SharedString::from(duration)),
                                        )
                                        .child(
                                            if record.map_or(false, |r| {
                                                r.as_proxy()
                                                    .map_or(false, |p| p.metadata.tls_enabled)
                                            }) {
                                                div()
                                                    .w(px(18.))
                                                    .text_xs()
                                                    .text_color(cx.theme().success)
                                                    .child("TLS")
                                                    .into_any_element()
                                            } else {
                                                div().w(px(18.)).into_any_element()
                                            },
                                        ),
                                )
                                .on_click({
                                    let record = record.cloned();
                                    let view = view.clone();
                                    cx.listener(move |this, _: &ClickEvent, _window, cx| {
                                        if let Some(ref r) = record {
                                            this.selected_record = Some(r.clone());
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

    fn render_column_headers(&self, cx: &Context<Self>) -> impl IntoElement {
        let columns = [
            SortColumn::Method,
            SortColumn::Host,
            SortColumn::Path,
            SortColumn::Status,
            SortColumn::Size,
            SortColumn::Duration,
        ];

        let sort_arrow = if self.sort_ascending { " ▲" } else { " ▼" };

        let mut row = h_flex()
            .w_full()
            .px_2()
            .py(px(4.))
            .gap_1()
            .bg(cx.theme().muted)
            .border_b_1()
            .border_color(cx.theme().border);

        for col in &columns {
            let is_active = self.sort_column == *col;
            let label_text = if is_active {
                format!("{}{}", col.label(), sort_arrow)
            } else {
                col.label().to_string()
            };
            let col_val = *col;

            let btn = match col {
                SortColumn::Method => {
                    let mut b = Button::new("col-method")
                        .w(px(52.))
                        .text_xs()
                        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                            this.toggle_sort(col_val, cx);
                        }))
                        .child(SharedString::from(label_text));
                    if is_active {
                        b = b.font_weight(FontWeight::BOLD);
                    }
                    b.into_any_element()
                }
                SortColumn::Host => {
                    let mut b = Button::new("col-host")
                        .flex_1()
                        .text_xs()
                        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                            this.toggle_sort(col_val, cx);
                        }))
                        .child(SharedString::from(label_text));
                    if is_active {
                        b = b.font_weight(FontWeight::BOLD);
                    }
                    b.into_any_element()
                }
                SortColumn::Path => {
                    let mut b = Button::new("col-path")
                        .flex_1()
                        .text_xs()
                        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                            this.toggle_sort(col_val, cx);
                        }))
                        .child(SharedString::from(label_text));
                    if is_active {
                        b = b.font_weight(FontWeight::BOLD);
                    }
                    b.into_any_element()
                }
                SortColumn::Status => {
                    let mut b = Button::new("col-status")
                        .w(px(40.))
                        .text_xs()
                        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                            this.toggle_sort(col_val, cx);
                        }))
                        .child(SharedString::from(label_text));
                    if is_active {
                        b = b.font_weight(FontWeight::BOLD);
                    }
                    b.into_any_element()
                }
                SortColumn::Size => {
                    let mut b = Button::new("col-size")
                        .w(px(48.))
                        .text_xs()
                        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                            this.toggle_sort(col_val, cx);
                        }))
                        .child(SharedString::from(label_text));
                    if is_active {
                        b = b.font_weight(FontWeight::BOLD);
                    }
                    b.into_any_element()
                }
                SortColumn::Duration => {
                    let mut b = Button::new("col-duration")
                        .w(px(52.))
                        .text_xs()
                        .on_click(cx.listener(move |this, _: &ClickEvent, _window, cx| {
                            this.toggle_sort(col_val, cx);
                        }))
                        .child(SharedString::from(label_text));
                    if is_active {
                        b = b.font_weight(FontWeight::BOLD);
                    }
                    b.into_any_element()
                }
            };

            row = row.child(btn);
        }

        row
    }
}

fn format_size(bytes: u64) -> String {
    if bytes >= 1_048_576 {
        format!("{:.1}MB", bytes as f64 / 1_048_576.0)
    } else if bytes >= 1024 {
        format!("{:.1}KB", bytes as f64 / 1024.0)
    } else {
        format!("{}B", bytes)
    }
}
