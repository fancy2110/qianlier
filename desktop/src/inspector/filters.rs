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

const SCOPE: [Field; 3] = [Field::Source, Field::Device, Field::App];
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

#[derive(Default, Clone)]
pub(super) struct Filters {
    pub(super) open: Option<Field>,
    selected: Selection,
    origins: BTreeSet<Origin>,
    pub(super) favorites: Arc<HashSet<String>>,
    pub(super) favorites_only: bool,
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
            && self
                .selected
                .iter()
                .all(|(field, values)| values.contains(field.value(row)))
    }

    // Compute only the open dimension, off the render path. Include selected
    // identities even after eviction so a filter can always be removed.
    pub(super) fn choices(&self, rows: &[Row]) -> Vec<(String, String)> {
        let Some(field) = self.open else {
            return Vec::new();
        };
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
    pub(super) fn quick_filters(&self, cx: &Cx) -> Div {
        let mut bar = h_flex().gap_1().flex_wrap().text_size(ui::unit(10.5));
        for label in ["All", "2xx", "3xx", "4xx", "5xx", "HTTPS"] {
            let field = if label == "HTTPS" {
                Field::Protocol
            } else {
                Field::Status
            };
            let active = if label == "All" {
                !self.ins.filters.selected.keys().any(|f| !SCOPE.contains(f))
            } else {
                self.ins
                    .filters
                    .selected
                    .get(&field)
                    .is_some_and(|values| values.contains(label))
            };
            bar = bar.child(
                button(
                    label,
                    if label == "All" {
                        self.t("All", "全部")
                    } else {
                        label
                    },
                )
                .xsmall()
                .h(ui::unit(22.))
                .px_1()
                .text_size(ui::unit(10.5))
                .toggled(active)
                .when(active, |b| {
                    b.bg(cx.theme().accent).text_color(cx.theme().info)
                })
                .when(!active, |b| b.text_color(cx.theme().muted_foreground))
                .on_click(cx.listener(move |s, _, w, cx| {
                    if label == "All" {
                        s.ins.filters.selected.retain(|f, _| SCOPE.contains(f))
                    } else {
                        s.ins.filters.toggle(field, label)
                    }
                    s.refresh(w, cx);
                    cx.notify();
                })),
            );
        }
        bar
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

    pub(super) fn device_picker(&self, cx: &mut Cx) -> Popover {
        let origins = &self.ins.filters.origins;
        let count = origins.len();
        let offline = origins.iter().any(
            |o| matches!(o, Origin::Tunnel(id) if !self.ins.devices.connected.contains_key(id)),
        );
        let label = if count == 0 {
            self.t("All devices", "全部设备").to_owned()
        } else if self.chinese {
            format!("已选 {count}")
        } else {
            format!("{count} selected")
        };
        let trigger = Button::new("device-link")
            .small()
            .ghost()
            .icon(ui::icon(ui::Glyph::ChevronDown))
            .label(label)
            .px_1()
            .text_xs()
            .toggled(count > 0)
            .when(count > 0, |b| {
                b.bg(cx.theme().accent).text_color(cx.theme().info)
            })
            .when(offline, |b| {
                b.icon(ui::icon(ui::Glyph::Smartphone))
                    .text_color(cx.theme().warning)
                    .bg(cx.theme().warning.opacity(0.12))
                    .tooltip(self.t("Selection includes disconnected devices", "含已断开的设备"))
            });
        let picker = Popover::new("device-picker")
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
                .w_64()
                .gap_2()
                .child(div().max_h_40().overflow_y_scrollbar().child(items))
                .child(
                    h_flex()
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .pt_1()
                        .child(
                            button("history-devices", self.t("History…", "历史设备…")).on_click(
                                cx.listener(|s, _, w, cx| {
                                    s.ins.devices.open = false;
                                    s.ins.filters.open = Some(Field::Device);
                                    s.ins.choices.clear();
                                    s.refresh(w, cx);
                                    cx.notify();
                                }),
                            ),
                        )
                        .child(div().flex_1())
                        .child(
                            button("manage-devices", self.t("Manage devices", "管理设备"))
                                .on_click(
                                    cx.listener(|s, _, w, cx| s.navigate(Route::Devices, w, cx)),
                                ),
                        ),
                ),
        )
    }

    pub(super) fn filter_picker(&self, short: bool, cx: &mut Cx) -> Popover {
        let filters = &self.ins.filters;
        let count = filters.selected.values().map(BTreeSet::len).sum::<usize>();
        let trigger = ui::icon_button(
            "filters",
            ui::Glyph::ListFilter,
            self.t("Filter sessions", "筛选会话"),
        )
        .toggled(count > 0)
        .when(count > 0, |b| {
            b.bg(cx.theme().accent)
                .text_color(cx.theme().info)
                .w_auto()
                .px_1()
                .label(count.to_string())
        });
        let picker = Popover::new("session-filters")
            .trigger(trigger)
            .open(filters.open.is_some())
            .on_open_change(cx.listener(|s, open: &bool, w, cx| {
                s.ins.filters.open = open.then_some(Field::Source);
                s.ins.choices.clear();
                s.refresh(w, cx);
                cx.notify();
            }));
        if let Some(field) = filters.open {
            picker.child(
                div()
                    .w(if short { rems(22.) } else { rems(26.) })
                    .h(if short { rems(13.) } else { rems(18.) })
                    .text_xs()
                    .child(self.filter_panel(field, cx)),
            )
        } else {
            picker
        }
    }

    fn clear_filters(&self, cx: &Cx) -> Button {
        ui::icon_button(
            "clear-filters",
            ui::Glyph::X,
            self.t("Clear search and filters", "清除全部筛选"),
        )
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
        Some(self.clear_filters(cx).when(self.ins.rows.is_empty(), |b| {
            b.w_auto().px_1().label(self.t("Clear", "清除"))
        }))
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
            .px_2()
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

    pub(super) fn filter_panel(&self, field: Field, cx: &mut Cx) -> AnyElement {
        let mut tabs = h_flex().flex_shrink_0().flex_wrap().gap_1().p_1();
        for (item, id, en, zh) in [
            (Field::Source, "scope", "Scope", "范围"),
            (Field::Device, "devices", "History", "历史设备"),
            (Field::App, "apps", "App", "应用"),
            (Field::Method, "methods", "Method", "方法"),
            (Field::Status, "statuses", "Status", "状态"),
            (Field::Protocol, "protocols", "Protocol", "协议"),
        ] {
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
                    .toggled(field == item)
                    .when(field == item, |b| {
                        b.bg(cx.theme().accent).text_color(cx.theme().info)
                    })
                    .when(n > 0, |b| b.label(format!("{name} ({n})")))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.ins.filters.open = Some(item);
                        s.ins.choices.clear();
                        s.refresh(w, cx);
                        cx.notify();
                    })),
            );
        }
        tabs = tabs.child(
            button("reset-filters", self.t("Reset", "重置"))
                .xsmall()
                .disabled(!self.ins.filters.active())
                .on_click(cx.listener(|s, _, w, cx| {
                    s.ins.filters.selected.clear();
                    s.ins.filters.origins.clear();
                    s.refresh(w, cx);
                    cx.notify();
                })),
        );
        v_flex()
            .size_full()
            .child(tabs)
            .when(field == Field::Source, |d| d.child(self.scopes(cx)))
            .when(self.ins.choices.is_empty(), |d| {
                d.child(
                    div()
                        .p_2()
                        .text_color(cx.theme().muted_foreground)
                        .child(self.t("No recorded values", "暂无历史记录")),
                )
            })
            .child(
                uniform_list(
                    SharedString::from(format!("choices-{field:?}")),
                    self.ins.choices.len(),
                    cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                        range
                            .map(|ix| {
                                let (id, label) = &s.ins.choices[ix];
                                let checked = s
                                    .ins
                                    .filters
                                    .selected
                                    .get(&field)
                                    .is_some_and(|set| set.contains(id));
                                let title = match (field, label.as_str()) {
                                    (_, "") => s.t("Unknown", "未知"),
                                    (Field::Source, "Local") => s.t("Local proxy", "本地代理"),
                                    (Field::Source, "Tunnel") => s.t("Device tunnel", "设备隧道"),
                                    _ => label,
                                };
                                let key = id.clone();
                                div().w_full().min_w_0().h_7().px_2().truncate().child(
                                    Checkbox::new(format!("filter-{field:?}-{id}"))
                                        .small()
                                        .label(title.to_owned())
                                        .checked(checked)
                                        .on_change(cx.listener(move |s, _, w, cx| {
                                            s.ins.filters.toggle(field, &key);
                                            s.refresh(w, cx);
                                            cx.notify();
                                        })),
                                )
                            })
                            .collect()
                    }),
                )
                .flex_1()
                .min_h_0(),
            )
            .into_any_element()
    }
}
