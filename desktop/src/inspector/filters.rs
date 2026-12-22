//! Window-local display filters. Never change what the proxy captures.
use super::*;
use gpui_kit::component::{checkbox::Checkbox, popover::Popover};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Field {
    Source,
    Device,
    App,
    Method,
    Status,
    Protocol,
    Tag,
}

impl Field {
    fn value(self, row: &Row) -> &str {
        match self {
            Self::Source => {
                if row.tunnel {
                    "Tunnel"
                } else {
                    "Local"
                }
            }
            Self::Device => row.device_id.as_deref().unwrap_or_default(),
            Self::App => row.app_id.as_deref().unwrap_or_default(),
            Self::Method => row.method.as_deref().unwrap_or_default(),
            Self::Status => match row.status_code.map(|n| n / 100) {
                Some(1) => "1xx",
                Some(2) => "2xx",
                Some(3) => "3xx",
                Some(4) => "4xx",
                Some(5) => "5xx",
                _ => "",
            },
            Self::Protocol => row.protocol_label(),
            Self::Tag => "",
        }
    }

    fn name(self, row: &Row) -> Option<&str> {
        match self {
            Self::Device => row.device_name.as_deref(),
            Self::App => row.app_label.as_deref(),
            _ => None,
        }
    }
}

// A # token at a word boundary refines free text. Preserve URL fragments
// and anchored regular expressions unchanged.
pub(super) fn search_terms(mut query: String, capture: bool) -> (String, Vec<String>) {
    let mut tags = Vec::new();
    if !capture && !query.starts_with('^') {
        while let Some(ix) = query.rfind('#') {
            if !query[..ix].ends_with(char::is_whitespace) && ix != 0 {
                break;
            }
            let token = query[ix + 1..].trim_end();
            if token.is_empty() || token.contains(char::is_whitespace) {
                break;
            }
            tags.push(token.to_owned());
            query.truncate(query[..ix].trim_end().len());
        }
    }
    (query, tags)
}

const SCOPE: [Field; 4] = [Field::Source, Field::Device, Field::App, Field::Tag];
type Selection = BTreeMap<Field, BTreeSet<String>>;
#[derive(Default)]
pub(super) struct Scopes(BTreeMap<String, (Selection, BTreeSet<Origin>)>);

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Origin {
    Local,
    Tunnel(String),
}

#[derive(Default)]
pub(super) struct Devices {
    pub(super) open: bool,
    connected: BTreeMap<String, String>,
}

#[derive(Clone, Copy)]
pub(super) enum FilterPage {
    Quick,
    Advanced(Field),
}

#[derive(Default, Clone)]
pub(super) struct Filters {
    pub(super) open: Option<FilterPage>,
    page: usize,
    selected: Selection,
    origins: BTreeSet<Origin>,
    pub(super) favorites: Arc<HashSet<String>>,
    pub(super) favorites_only: bool,
    pub(super) oldest_first: bool,
}

impl Filters {
    pub(super) fn active(&self) -> bool {
        !self.selected.is_empty() || !self.origins.is_empty()
    }
    pub(super) fn matches(&self, row: &Row) -> bool {
        (!self.favorites_only || self.favorites.contains(&row.id))
            && (self.origins.is_empty()
                || self.origins.iter().any(|origin| match origin {
                    Origin::Local => !row.tunnel,
                    Origin::Tunnel(id) => row.tunnel && row.device_id.as_ref() == Some(id),
                }))
            && self.selected.iter().all(|(field, values)| match field {
                Field::Tag => values.iter().all(|tag| row.tags.contains(tag)),
                _ => values.contains(field.value(row)),
            })
    }

    // Compute only the open dimension, off the render path. Include selected
    // identities even after eviction so a filter can always be removed.
    pub(super) fn choices(
        &self,
        rows: &[Row],
        query: &str,
        pattern: Option<&regex::Regex>,
    ) -> Vec<(String, String)> {
        let Some(FilterPage::Advanced(field)) = self.open else {
            return Vec::new();
        };
        if field == Field::Tag {
            let mut scope = self.clone();
            scope.selected.remove(&Field::Tag);
            scope.favorites_only = false;
            let mut counts = BTreeMap::<&str, usize>::new();
            for row in rows
                .iter()
                .filter(|r| scope.matches(r) && r.matches_search(query, pattern))
            {
                for tag in row.tags.iter().collect::<BTreeSet<_>>() {
                    *counts.entry(tag).or_default() += 1;
                }
            }
            for tag in self.selected.get(&field).into_iter().flatten() {
                counts.entry(tag).or_default();
            }
            let mut choices: Vec<_> = counts.into_iter().collect();
            choices.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
            return choices
                .into_iter()
                .map(|(tag, n)| (tag.into(), format!("#{tag} · {n}")))
                .collect();
        }
        let mut labels = BTreeMap::new();
        for row in rows {
            let id = field.value(row);
            let label = labels.entry(id).or_insert(None);
            if label.is_none() {
                *label = field.name(row);
            }
        }
        if let Some(values) = self.selected.get(&field) {
            for id in values {
                labels.entry(id).or_insert(None);
            }
        }
        labels
            .into_iter()
            .map(|(id, label)| {
                let title = match label {
                    Some(name) if name != id => format!("{name} · {id}"),
                    _ => id.to_owned(),
                };
                (id.to_owned(), title)
            })
            .collect()
    }

    fn toggle(&mut self, field: Field, id: &str) {
        let values = self.selected.entry(field).or_default();
        if !values.remove(id) {
            values.insert(id.to_owned());
        }
        if values.is_empty() {
            self.selected.remove(&field);
        }
    }
}

impl Workspace {
    fn show_filters(&mut self, page: Option<FilterPage>, w: &mut Window, cx: &mut Cx) {
        // Switching pages removes the focused button. Keep Tab and Escape
        // inside the still-open popover instead of dropping focus.
        if matches!(
            (self.ins.filters.open, page),
            (Some(FilterPage::Quick), Some(FilterPage::Advanced(_)))
                | (Some(FilterPage::Advanced(_)), Some(FilterPage::Quick))
        ) {
            w.focus(&self.filter_panel_focus, cx);
        }
        self.ins.filters.open = page;
        self.ins.filters.page = 0;
        self.ins.choices.clear();
        if matches!(page, Some(FilterPage::Advanced(_))) {
            self.refresh(w, cx);
        }
        cx.notify();
    }

    fn quick_filters(&self, cx: &Cx) -> Div {
        let filters = &self.ins.filters;
        let mut panel = v_flex().gap_1();
        for (field, name, values) in [
            (
                Field::Status,
                self.t("Status", "状态"),
                &["2xx", "3xx", "4xx", "5xx"][..],
            ),
            (
                Field::Method,
                self.t("Method", "方法"),
                &["GET", "POST", "DELETE"][..],
            ),
            (Field::Protocol, self.t("Protocol", "协议"), &["HTTPS"][..]),
        ] {
            let mut row = h_flex().gap_1().child(
                div()
                    .w_12()
                    .flex_shrink_0()
                    .text_color(cx.theme().muted_foreground)
                    .child(name),
            );
            for &label in values {
                let active = filters
                    .selected
                    .get(&field)
                    .is_some_and(|v| v.contains(label));
                row = row.child(
                    button(label, label)
                        .xsmall()
                        .px_1()
                        .text_xs()
                        .toggled(active)
                        .when(active, |b| {
                            b.bg(cx.theme().accent).text_color(cx.theme().info)
                        })
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.ins.filters.toggle(field, label);
                            s.refresh(w, cx);
                            cx.notify();
                        })),
                );
            }
            panel = panel.child(row);
        }
        panel.child(
            h_flex()
                .pt_1()
                .border_t_1()
                .border_color(cx.theme().border)
                .child(
                    button("All", self.t("All", "全部"))
                        .xsmall()
                        .tooltip(
                            self.t("Clear status, method and protocol", "清除状态、方法和协议"),
                        )
                        .toggled(filters.selected.keys().all(|f| SCOPE.contains(f)))
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.ins.filters.selected.retain(|f, _| SCOPE.contains(f));
                            s.refresh(w, cx);
                            cx.notify();
                        })),
                )
                .child(div().flex_1())
                .child(
                    button("advanced", self.t("Advanced…", "高级筛选…"))
                        .xsmall()
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.show_filters(Some(FilterPage::Advanced(Field::Source)), w, cx);
                        })),
                ),
        )
    }

    pub(crate) fn refresh_devices(&mut self, cx: &mut Cx) {
        if self.route != Route::Proxy {
            return;
        }
        let gateway = &self.backend.gateway;
        let connected = commands::tunnel::bound_gateway_status(gateway, &gateway.session_manager())
            .devices
            .into_iter()
            .filter(|d| d.connected && !d.device_id.is_empty())
            .map(|d| (d.device_id, d.device_name))
            .collect();
        if self.ins.devices.connected != connected {
            self.ins.devices.connected = connected;
            cx.notify();
        }
    }

    fn has_offline_selection(&self) -> bool {
        self.ins.filters.origins.iter().any(
            |o| matches!(o, Origin::Tunnel(id) if !self.ins.devices.connected.contains_key(id)),
        )
    }

    pub(super) fn device_count(&self, cx: &App) -> Option<Div> {
        let origins = &self.ins.filters.origins;
        let offline = self.has_offline_selection();
        (!origins.is_empty()).then(|| {
            div()
                .text_color(if offline {
                    cx.theme().warning
                } else {
                    cx.theme().info
                })
                .child(if offline {
                    format!("{} {}", origins.len(), self.t("incl. offline", "含离线"))
                } else {
                    origins.len().to_string()
                })
        })
    }

    pub(super) fn device_picker(&self, cx: &mut Cx) -> Popover {
        let origins = &self.ins.filters.origins;
        let count = origins.len();
        let offline = self.has_offline_selection();
        let title = self.t("Filter devices", "筛选设备");
        let trigger = ui::icon_button("device-link", ui::Glyph::Smartphone, title)
            .when(count > 0, |b| {
                let message = format!(
                    "{title} · {count}{}",
                    if offline {
                        self.t(" · Includes disconnected devices", " · 含已断开的设备")
                    } else {
                        ""
                    }
                );
                b.accessibility_label(message.clone())
                    .tooltip(message)
                    .bg(cx.theme().accent)
                    .text_color(if offline {
                        cx.theme().warning
                    } else {
                        cx.theme().info
                    })
            })
            .toggled(count > 0)
            .selected(self.ins.devices.open);
        let picker = Popover::new("device-picker")
            .anchor(Anchor::TopCenter)
            .trigger(trigger)
            .open(self.ins.devices.open)
            .on_open_change(cx.listener(|s, open, _, cx| {
                s.ins.devices.open = *open;
                if *open {
                    s.refresh_devices(cx);
                }
                cx.notify();
            }));
        if !self.ins.devices.open {
            return picker;
        }
        let connected = &self.ins.devices.connected;
        let mut items = v_flex().gap_1().text_xs().child(
            Checkbox::new("device-all")
                .small()
                .label(self.t("All devices", "全部设备"))
                .checked(origins.is_empty())
                .on_change(cx.listener(|s, _, w, cx| {
                    s.ins.filters.origins.clear();
                    s.refresh(w, cx);
                    cx.notify();
                })),
        );
        let choice = |id: String, label: String, origin: Origin| {
            Checkbox::new(id)
                .small()
                .accessibility_label(label.clone())
                .tooltip(label.clone())
                .child(div().flex_1().min_w_0().truncate().child(label))
                .checked(origins.contains(&origin))
                .on_change(cx.listener(move |s, _, w, cx| {
                    let selected = &mut s.ins.filters.origins;
                    if !selected.remove(&origin) {
                        selected.insert(origin.clone());
                    }
                    s.refresh(w, cx);
                    cx.notify();
                }))
        };
        items = items
            .child(choice(
                "device-local".into(),
                self.t("This Mac", "本机").into(),
                Origin::Local,
            ))
            .when(!connected.is_empty(), |v| {
                v.child(div().text_color(cx.theme().muted_foreground).child(format!(
                    "{} · {}",
                    self.t("Connected", "已连接"),
                    connected.len()
                )))
            });
        if connected.is_empty() {
            items = items.child(self.t("No devices connected", "暂无在线设备"));
        }
        for (id, name) in connected {
            let title = if name.is_empty() || name == id {
                id.clone()
            } else {
                format!("{name} · {id}")
            };
            items = items.child(choice(
                format!("live-{id}"),
                title,
                Origin::Tunnel(id.clone()),
            ));
        }
        for origin in origins {
            if let Origin::Tunnel(id) = origin
                && !connected.contains_key(id)
            {
                items = items.child(choice(
                    format!("live-{id}"),
                    format!("{} · {id}", self.t("Disconnected", "已断开")),
                    origin.clone(),
                ));
            }
        }
        picker.child(
            v_flex()
                .w_48()
                .gap_2()
                .child(div().max_h_40().overflow_y_scrollbar().child(items))
                .child(
                    h_flex()
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .pt_1()
                        .child(
                            button("history-devices", self.t("History…", "历史设备…"))
                                .xsmall()
                                .on_click(cx.listener(|s, _, w, cx| {
                                    s.ins.devices.open = false;
                                    s.show_filters(
                                        Some(FilterPage::Advanced(Field::Device)),
                                        w,
                                        cx,
                                    );
                                })),
                        )
                        .child(div().flex_1())
                        .child(
                            button("manage-devices", self.t("Manage devices", "管理设备"))
                                .xsmall()
                                .on_click(
                                    cx.listener(|s, _, w, cx| s.navigate(Route::Devices, w, cx)),
                                ),
                        ),
                ),
        )
    }

    pub(super) fn filter_count(&self, cx: &App) -> Option<Div> {
        let count = self
            .ins
            .filters
            .selected
            .values()
            .map(BTreeSet::len)
            .sum::<usize>();
        (count > 0).then(|| div().text_color(cx.theme().info).child(count.to_string()))
    }

    pub(super) fn filter_picker(&self, short: bool, cx: &mut Cx) -> Popover {
        let filters = &self.ins.filters;
        let count = filters.selected.values().map(BTreeSet::len).sum::<usize>();
        let title = self.t("Filter sessions", "筛选会话");
        let trigger = ui::icon_button("filters", ui::Glyph::ListFilter, title)
            .when(count > 0, |b| {
                b.accessibility_label(format!("{title} · {count}"))
                    .bg(cx.theme().accent)
                    .text_color(cx.theme().info)
            })
            .toggled(count > 0)
            .selected(filters.open.is_some());
        let picker = Popover::new("session-filters")
            .anchor(Anchor::TopRight)
            .trigger(trigger)
            .open(filters.open.is_some())
            .on_open_change(cx.listener(|s, open: &bool, w, cx| {
                s.show_filters(open.then_some(FilterPage::Quick), w, cx);
            }));
        let panel = match filters.open {
            None => return picker,
            Some(FilterPage::Quick) => self.quick_filters(cx),
            Some(FilterPage::Advanced(field)) => self.filter_panel(field, short, cx),
        };
        picker.child(
            div()
                .id("filter-page")
                .track_focus(&self.filter_panel_focus)
                .w_56()
                .text_xs()
                .child(panel),
        )
    }

    fn clear_filters(&self, cx: &Cx) -> Button {
        button("clear-filters", self.t("Clear filters", "清除筛选"))
            .h_8()
            .tooltip(self.t("Clear search and filters", "清除搜索与筛选"))
            .text_color(cx.theme().info)
            .on_click(cx.listener(|s, _, w, cx| {
                let filters = &mut s.ins.filters;
                filters.selected.clear();
                filters.origins.clear();
                filters.favorites_only = false;
                s.query.update(cx, |q, cx| q.set_value("", w, cx));
                s.ins.scroll.scroll_to_item(0, ScrollStrategy::Top);
                s.refresh(w, cx);
                cx.notify();
            }))
    }

    pub(super) fn active_filters(&self, cx: &Cx) -> Option<Button> {
        let f = &self.ins.filters;
        if !f.active() && !f.favorites_only && self.query.read(cx).value().is_empty() {
            return None;
        }
        Some(self.clear_filters(cx))
    }

    fn scopes(&self, cx: &mut Cx) -> impl IntoElement + use<> {
        let save = button("save-scope", self.t("Save scope", "保存范围"))
            .xsmall()
            .disabled(
                self.ins.filters.origins.is_empty()
                    && !SCOPE
                        .iter()
                        .any(|field| self.ins.filters.selected.contains_key(field)),
            )
            .on_click(cx.listener(|s, _, w, cx| {
                let name = s.scope_name.read(cx).value().trim().to_owned();
                if name.is_empty()
                    || name.chars().count() > 48
                    || s.ins.scopes.0.contains_key(&name)
                {
                    w.push_notification(
                        s.t(
                            "Use a unique name of 1–48 characters.",
                            "请使用未占用的名称，长度为 1–48 个字符。",
                        ),
                        cx,
                    );
                    return;
                }
                let scope = SCOPE
                    .into_iter()
                    .filter_map(|f| s.ins.filters.selected.get(&f).map(|ids| (f, ids.clone())))
                    .collect();
                s.ins
                    .scopes
                    .0
                    .insert(name, (scope, s.ins.filters.origins.clone()));
                s.scope_name
                    .update(cx, |input, cx| input.set_value("", w, cx));
                cx.notify();
            }));
        let label = self.t("Scope name", "范围名称");
        v_flex()
            .flex_shrink_0()
            .gap_1()
            .child(
                h_flex()
                    .gap_1()
                    .child(label)
                    .child(
                        div().flex_1().min_w_0().child(
                            Input::new(&self.scope_name)
                                .id("scope-name")
                                .aria_label(label)
                                .small(),
                        ),
                    )
                    .child(save),
            )
            .when(!self.ins.scopes.0.is_empty(), |d| {
                d.child(div().max_h_10().overflow_scrollbar().children(
                    self.ins.scopes.0.keys().map(|name| {
                        let apply = name.clone();
                        let remove = name.clone();
                        h_flex()
                            .gap_1()
                            .child(
                                Button::new(format!("use-scope-{name}"))
                                    .xsmall()
                                    .ghost()
                                    .label(name.clone())
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        if let Some((scope, origins)) = s.ins.scopes.0.get(&apply) {
                                            s.ins.filters.origins = origins.clone();
                                            let selection = &mut s.ins.filters.selected;
                                            selection.retain(|f, _| !SCOPE.contains(f));
                                            selection.extend(scope.clone());
                                            s.refresh(w, cx);
                                            cx.notify();
                                        }
                                    })),
                            )
                            .child(
                                Button::new(format!("forget-scope-{name}"))
                                    .xsmall()
                                    .ghost()
                                    .label(self.t("Remove", "移除"))
                                    .on_click(cx.listener(move |s, _, _, cx| {
                                        s.ins.scopes.0.remove(&remove);
                                        cx.notify();
                                    })),
                            )
                    }),
                ))
            })
    }

    fn filter_panel(&self, field: Field, short: bool, cx: &mut Cx) -> Div {
        let mut panel = v_flex().gap_1();
        let fields = [
            (Field::Source, "scope", "Scope", "范围"),
            (Field::Device, "devices", "History", "历史设备"),
            (Field::App, "apps", "App", "应用"),
            (Field::Method, "methods", "Method", "方法"),
            (Field::Status, "statuses", "Status", "状态"),
            (Field::Protocol, "protocols", "Protocol", "协议"),
            (
                Field::Tag,
                "tag-filter",
                "Tags · match all",
                "标签 · 同时匹配",
            ),
        ];
        for group in fields.chunks(3) {
            let mut tabs = h_flex().gap_1();
            for &(item, id, en, zh) in group {
                let n = self
                    .ins
                    .filters
                    .selected
                    .get(&item)
                    .map_or(0, BTreeSet::len);
                let name = self.t(en, zh);
                tabs = tabs.child(
                    button(id, name)
                        .xsmall()
                        .flex_1()
                        .px_1()
                        .toggled(field == item)
                        .when(field == item, |b| {
                            b.bg(cx.theme().accent).text_color(cx.theme().info)
                        })
                        .when(n > 0, |b| b.label(format!("{name} {n}")))
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.show_filters(Some(FilterPage::Advanced(item)), w, cx);
                        })),
                );
            }
            panel = panel.child(tabs);
        }
        // A bounded page keeps every displayed choice in the Tab order.
        let choices = &self.ins.choices;
        let size = if short { 2 } else { 8 };
        let pages = choices.len().div_ceil(size);
        let page = self.ins.filters.page.min(pages.saturating_sub(1));
        if choices.is_empty() {
            panel = panel.child(
                div()
                    .text_color(cx.theme().muted_foreground)
                    .child(self.t("No recorded values", "暂无历史记录")),
            );
        }
        for (id, label) in choices.iter().skip(page * size).take(size) {
            let checked = self
                .ins
                .filters
                .selected
                .get(&field)
                .is_some_and(|v| v.contains(id));
            let title = match (field, label.as_str()) {
                (_, "") => self.t("Unknown", "未知"),
                (Field::Source, "Local") => self.t("Local proxy", "本地代理"),
                (Field::Source, "Tunnel") => self.t("Device tunnel", "设备隧道"),
                _ => label,
            }
            .to_owned();
            let key = id.clone();
            panel = panel.child(
                Checkbox::new(format!("filter-{field:?}-{id}"))
                    .small()
                    .accessibility_label(title.clone())
                    .tooltip(title.clone())
                    .child(div().flex_1().min_w_0().truncate().child(title))
                    .checked(checked)
                    .on_change(cx.listener(move |s, _, w, cx| {
                        s.ins.filters.toggle(field, &key);
                        s.refresh(w, cx);
                        cx.notify();
                    })),
            );
        }
        panel
            .when(field == Field::Source, |d| d.child(self.scopes(cx)))
            .child(
                h_flex()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .pt_1()
                    .child(
                        button("quick", self.t("Quick", "快捷筛选"))
                            .xsmall()
                            .px_1()
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.show_filters(Some(FilterPage::Quick), w, cx);
                            })),
                    )
                    .child(div().flex_1())
                    .when(pages > 1, |d| {
                        d.child(
                            ui::icon_button(
                                "prev-filter",
                                ui::Glyph::ChevronLeft,
                                self.t("Previous", "上一页"),
                            )
                            .disabled(page == 0)
                            .on_click(cx.listener(
                                move |s, _, _, cx| {
                                    s.ins.filters.page = page.saturating_sub(1);
                                    cx.notify();
                                },
                            )),
                        )
                        .child(format!("{} / {pages}", page + 1))
                        .child(
                            ui::icon_button(
                                "next-filter",
                                ui::Glyph::ChevronRight,
                                self.t("Next", "下一页"),
                            )
                            .disabled(page + 1 >= pages)
                            .on_click(cx.listener(
                                move |s, _, _, cx| {
                                    s.ins.filters.page = page + 1;
                                    cx.notify();
                                },
                            )),
                        )
                    })
                    .child(div().flex_1())
                    .child(
                        button("reset-filters", self.t("Reset", "重置"))
                            .xsmall()
                            .px_1()
                            .disabled(!self.ins.filters.active())
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.ins.filters.selected.clear();
                                s.ins.filters.origins.clear();
                                s.refresh(w, cx);
                                cx.notify();
                            })),
                    ),
            )
    }
}
