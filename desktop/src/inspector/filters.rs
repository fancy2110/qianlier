//! Window-local display filters. Never change what the proxy captures.
use super::*;
use gpui_kit::component::checkbox::Checkbox;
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
pub(super) struct Scopes(BTreeMap<String, Selection>);

#[derive(Default, Clone)]
pub(super) struct Filters {
    pub(super) open: Option<Field>,
    selected: Selection,
    pub(super) favorites: Arc<HashSet<String>>,
    pub(super) favorites_only: bool,
}

impl Filters {
    pub(super) fn active(&self) -> bool {
        !self.selected.is_empty()
    }
    pub(super) fn matches(&self, row: &Row) -> bool {
        (!self.favorites_only || self.favorites.contains(&row.id))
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
                button(label, label)
                    .xsmall()
                    .h(ui::unit(22.))
                    .px_1()
                    .text_size(ui::unit(10.5))
                    .selected(active)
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

    pub(super) fn device_filter_label(&self) -> String {
        let Some(devices) = self.ins.filters.selected.get(&Field::Device) else {
            return self.t("All devices", "全部设备").into();
        };
        match devices.first().filter(|_| devices.len() == 1) {
            Some(id) if id.is_empty() => self.t("Unknown device", "未知设备").into(),
            Some(id) if id.chars().count() <= 14 => id.clone(),
            Some(id) => format!("{}…", id.chars().take(13).collect::<String>()),
            None => format!("{} {}", devices.len(), self.t("devices", "台设备")),
        }
    }

    pub(super) fn filter_button(&self, compact: bool, cx: &mut Cx) -> Button {
        let filters = &self.ins.filters;
        let count = filters.selected.len();
        let label = if filters.open.is_some() {
            self.t("Done", "完成")
        } else if compact {
            self.t("Filters", "筛选")
        } else if let Some(source) = filters
            .selected
            .get(&Field::Source)
            .filter(|s| s.len() == 1)
        {
            if source.contains("Tunnel") {
                self.t("Device tunnel", "设备隧道")
            } else {
                self.t("Local proxy", "本机代理")
            }
        } else if filters.selected.contains_key(&Field::App) {
            self.t("Filtered apps", "已筛选应用")
        } else if filters.selected.contains_key(&Field::Device) {
            self.t("Filtered devices", "已筛选设备")
        } else {
            self.t("All sources", "全部范围")
        };
        button("filters", label)
            .tooltip(self.t("Filter sessions and sources", "筛选会话与来源"))
            .when(!compact, |b| b.h_7().outline())
            .when(count > 0, |b| b.label(format!("{label} · {count}")))
            .selected(filters.open.is_some() || count > 0)
            .on_click(cx.listener(|s, _, w, cx| {
                let f = &mut s.ins.filters;
                f.open = if f.open.is_none() {
                    Some(Field::Source)
                } else {
                    None
                };
                s.ins.choices.clear();
                s.ins.show_details = false;
                s.refresh(w, cx);
                cx.notify();
            }))
    }

    fn scopes(&self, cx: &mut Cx) -> impl IntoElement + use<> {
        let save = button("save-scope", self.t("Save scope", "保存范围"))
            .xsmall()
            .disabled(
                !SCOPE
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
                s.ins.scopes.0.insert(name, scope);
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
                                        if let Some(scope) = s.ins.scopes.0.get(&apply) {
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
            (Field::Device, "devices", "Device", "设备"),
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
                    .selected(field == item)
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
                .disabled(self.ins.filters.selected.is_empty())
                .on_click(cx.listener(|s, _, w, cx| {
                    s.ins.filters.selected.clear();
                    s.refresh(w, cx);
                    cx.notify();
                })),
        );
        v_flex()
            .size_full()
            .child(tabs)
            .when(field == Field::Source, |d| d.child(self.scopes(cx)))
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
