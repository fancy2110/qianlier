//! Window-local display filters. Never change what the proxy captures.
use super::*;
use gpui_kit::component::{checkbox::Checkbox, popover::Popover};
use std::collections::{BTreeMap, BTreeSet};

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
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

mod editor;
mod picker;
mod plans;
pub(super) use editor::Editor;
pub(super) use plans::Library;
use plans::{Conditions, Search};
#[derive(Default, Clone)]
pub(super) struct Filters {
    pub(super) open: bool,
    conditions: Conditions,
    active_id: Option<u64>,
    origins: BTreeSet<Origin>,
    pub(super) favorites: Arc<HashSet<String>>,
    pub(super) favorites_only: bool,
    pub(super) oldest_first: bool,
}

impl Filters {
    pub(super) fn reset_route(&mut self) {
        let favorites = self.favorites.clone();
        *self = Self {
            favorites,
            ..Default::default()
        };
    }

    pub(super) fn active(&self) -> bool {
        !self.conditions.empty() || !self.origins.is_empty()
    }

    fn in_scope(&self, row: &Row) -> bool {
        (!self.favorites_only || self.favorites.contains(&row.id))
            && (self.origins.is_empty()
                || self.origins.iter().any(|origin| match origin {
                    Origin::Local => !row.tunnel,
                    Origin::Tunnel(id) => row.tunnel && row.device_id.as_ref() == Some(id),
                }))
    }
    pub(super) fn matcher(&self, query: String, capture: bool) -> impl Fn(&Row) -> bool + '_ {
        let text = Search::new(query, capture);
        let matches = self.conditions.matcher();
        move |row| {
            text.matches(row)
                && (capture
                    || (self.in_scope(row) && matches(row) && self.conditions.matches_tags(row)))
        }
    }
}

impl Workspace {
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
            (
                Field::Protocol,
                self.t("Protocol", "协议"),
                &["HTTPS", "HTTP"][..],
            ),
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
                    .conditions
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
                            b.bg(cx.theme().secondary)
                                .text_color(cx.theme().foreground)
                                .icon(ui::icon(ui::Glyph::Check))
                        })
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.ins.filters.conditions.toggle(field, label);
                            s.ins.filters.active_id = None;
                            s.sync_query_hint(w, cx);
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
                        .toggled(
                            filters
                                .conditions
                                .selected
                                .keys()
                                .all(|f| SCOPE.contains(f)),
                        )
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.ins.filters.active_id = None;
                            s.ins
                                .filters
                                .conditions
                                .selected
                                .retain(|f, _| SCOPE.contains(f));
                            s.sync_query_hint(w, cx);
                            s.refresh(w, cx);
                            cx.notify();
                        })),
                )
                .child(div().flex_1())
                .child(
                    button("advanced", self.t("Advanced…", "高级筛选…"))
                        .xsmall()
                        .on_click(cx.listener(|s, _, w, cx| {
                            s.open_editor(None, true, w, cx);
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

    pub(super) fn device_picker(&self, cx: &mut Cx) -> Popover {
        let origins = &self.ins.filters.origins;
        let count = origins.len();
        let offline = self.has_offline_selection();
        let title = self.t("Filter devices", "筛选设备");
        let trigger = ui::icon_button("device-link", ui::Glyph::Smartphone, title)
            .track_focus(&self.menu_focus.device)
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
                    .bg(cx.theme().secondary)
                    .text_color(if offline {
                        cx.theme().warning
                    } else {
                        cx.theme().foreground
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
                    s.close_service_menu();
                    s.ins.filters.open = false;
                    s.ins.library.dismiss();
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
                .child(
                    div()
                        .max_h_40()
                        .overflow_y_scrollbar()
                        .child(items.child(self.scopes(cx))),
                )
                .child(
                    h_flex()
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .pt_1()
                        .child(
                            button("history-devices", self.t("History…", "历史设备…"))
                                .xsmall()
                                .on_click(cx.listener(|s, _, w, cx| {
                                    s.open_editor(None, true, w, cx);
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

    pub(super) fn filter_picker(&self, cx: &mut Cx) -> Popover {
        let filters = &self.ins.filters;
        let count = filters
            .conditions
            .selected
            .values()
            .map(BTreeSet::len)
            .sum::<usize>();
        let title = self.t("Filter sessions", "筛选会话");
        let trigger = ui::icon_button("filters", ui::Glyph::SlidersHorizontal, title)
            .track_focus(&self.menu_focus.filter)
            .when(!filters.conditions.empty(), |b| {
                b.accessibility_label(if count > 0 {
                    format!("{title} · {count}")
                } else {
                    title.to_owned()
                })
                .bg(cx.theme().secondary)
                .text_color(cx.theme().foreground)
            })
            .toggled(!filters.conditions.empty())
            .selected(filters.open);
        let picker = Popover::new("session-filters")
            .anchor(Anchor::TopRight)
            .trigger(trigger)
            .open(filters.open)
            .on_open_change(cx.listener(|s, open: &bool, _, cx| {
                s.ins.filters.open = *open;
                if *open {
                    s.close_service_menu();
                    s.ins.library.dismiss();
                    s.ins.devices.open = false;
                }
                cx.notify();
            }));
        if filters.open {
            picker.child(div().w_64().text_xs().child(self.quick_filters(cx)))
        } else {
            picker
        }
    }

    fn scopes(&self, cx: &mut Cx) -> impl IntoElement + use<> {
        let save = button("save-scope", self.t("Save scope", "保存范围"))
            .xsmall()
            .disabled(
                self.ins.filters.origins.is_empty()
                    && !SCOPE
                        .iter()
                        .any(|field| self.ins.filters.conditions.selected.contains_key(field)),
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
                    .filter_map(|f| {
                        s.ins
                            .filters
                            .conditions
                            .selected
                            .get(&f)
                            .map(|ids| (f, ids.clone()))
                    })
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
                            crate::ui::field(&self.scope_name, 31., cx)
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
                                            s.ins.filters.active_id = None;
                                            s.ins.filters.origins = origins.clone();
                                            let selection = &mut s.ins.filters.conditions.selected;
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
}
