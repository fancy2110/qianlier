//! Rules persist through the workspace settings lock. Breakpoint hits and
//! decisions stay in the window's single cross-route queue (events.rs).
use super::*;
use gpui_kit::component::{checkbox::Checkbox, empty::Empty};
use qianlier::settings::{
    BreakpointPhase, BreakpointRule, DnsSpoofRule, MapRule, MapType, RewriteAction, RewriteRule,
};

mod editor;
#[cfg(test)]
mod loopback;
mod model;
mod scripts;
#[cfg(test)]
mod tests;
use editor::Editor;
use model::{Change, Kind, Row, Rule, phase_label};

#[derive(Default)]
struct Page {
    search: Option<Entity<InputState>>,
    scroll: UniformListScrollHandle,
    editor: Option<Editor>,
    saving: bool,
    error: Option<String>,
}

#[derive(Default, PartialEq, Eq, Clone, Copy, Debug)]
enum Filter {
    #[default]
    All,
    Rules(Kind),
    Network,
}

#[derive(Default)]
pub(crate) struct State {
    breakpoints: Page,
    policies: Page,
    filter: Filter,
    scripts: scripts::Examples,
}

impl Page {
    fn close_editor(&mut self, restore_focus: bool, w: &mut Window, cx: &mut Cx) {
        self.editor = None;
        self.error = None;
        if restore_focus && let Some(input) = &self.search {
            w.focus(&input.focus_handle(cx), cx);
        }
        cx.notify();
    }
}

impl State {
    fn page(&self, bp: bool) -> &Page {
        if bp {
            &self.breakpoints
        } else {
            &self.policies
        }
    }
    fn page_mut(&mut self, bp: bool) -> &mut Page {
        if bp {
            &mut self.breakpoints
        } else {
            &mut self.policies
        }
    }
}

impl Panel for State {
    fn enter(s: &mut Workspace, w: &mut Window, cx: &mut Cx) {
        let state = &mut s.pages.rules;
        if s.route == Route::Scripts {
            state.scripts.enter(w, cx);
            return;
        }
        let bp = s.route == Route::Breakpoints;
        let page = state.page_mut(bp);
        page.search.get_or_insert_with(|| {
            let input = cx.new(|cx| InputState::new(w, cx));
            cx.subscribe(&input, move |s, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    s.pages
                        .rules
                        .page(bp)
                        .scroll
                        .scroll_to_item(0, ScrollStrategy::Top);
                    cx.notify()
                }
            })
            .detach();
            input
        });
    }

    fn render(&self, s: &Workspace, w: &mut Window, cx: &mut Cx) -> AnyElement {
        if s.route == Route::Scripts {
            return self.scripts.render(s, w, cx);
        }
        let bp = s.route == Route::Breakpoints;
        let page = self.page(bp);
        let compact = w.viewport_size().width < w.rem_size() * 43.;
        let mut pane = v_flex().size_full().min_h_0().min_w_0();
        if s.restart_required {
            let hint = s.t(
                "Restart the proxy to apply saved changes.",
                "请重启代理以应用已保存的更改。",
            );
            let notice = div()
                .id("rules-restart")
                .px_3()
                .py_1()
                .text_xs()
                .flex_shrink_0()
                .role(Role::Status)
                .aria_label(hint)
                .text_color(cx.theme().warning)
                .child(hint);
            #[cfg(test)]
            let notice = gpui_kit::test::TestSupportExt::test_support(notice);
            pane = pane.child(notice);
        }
        if let Some(error) = &page.error {
            pane = pane.child(
                div()
                    .id("rule-error")
                    .role(Role::Status)
                    .aria_label(error.clone())
                    .max_h_16()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .px_3()
                            .py_1()
                            .text_color(cx.theme().danger)
                            .child(error.clone()),
                    ),
            );
        }
        if let Some(editor) = &page.editor {
            return pane
                .child(editor.render(s, page.saving, w, cx))
                .into_any_element();
        }
        let mut tools = command_bar(w, cx).gap_2();
        if bp {
            tools = tools.child(
                Checkbox::new("bp-global")
                    .label(s.t("Enable breakpoints", "启用断点"))
                    .checked(s.settings.breakpoints_enabled)
                    .on_change(cx.listener(|s, value: &bool, w, cx| {
                        let enabled = *value;
                        s.patch_settings(w, cx, move |cfg| {
                            cfg.breakpoints_enabled = enabled;
                            Ok(())
                        })
                    })),
            );
        } else {
            pane = pane.child(self.filters(s, w, cx));
            if self.filter == Filter::Network {
                return pane
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scrollbar()
                            .child(network(s, w, cx)),
                    )
                    .into_any_element();
            }
        }
        if let Some(input) = &page.search {
            tools = tools.child(
                div().flex_1().min_w_32().child(
                    Input::new(input)
                        .id("rule-search")
                        .prefix(ui::icon(ui::Glyph::Search))
                        .cleanable(true)
                        .small()
                        .aria_label(s.t("Filter rules", "筛选规则")),
                ),
            );
        }
        let kind = match (bp, self.filter) {
            (true, _) => Kind::Breakpoint,
            (_, Filter::Rules(kind)) => kind,
            _ => Kind::Rewrite,
        };
        let locale = s.locale();
        let label = match kind {
            Kind::Breakpoint => s.t("New breakpoint…", "新增断点…"),
            Kind::Rewrite => s.t("New rewrite…", "新增重写…"),
            Kind::Local => s.t("New local map…", "新增本地映射…"),
            Kind::Remote => s.t("New remote map…", "新增远程映射…"),
            Kind::Dns => s.t("New DNS rule…", "新增 DNS 规则…"),
        };
        let mut additions = h_flex().gap_1().child(
            Button::new(format!("new-{kind:?}"))
                .small()
                .primary()
                .label(label)
                .on_click(cx.listener(move |s, _, w, cx| new_rule(s, kind, w, cx))),
        );
        if !bp && self.filter == Filter::All {
            let owner = cx.weak_entity();
            additions = additions.child(ui::dropdown(
                ui::icon_button(
                    "new-policy-menu",
                    ui::Glyph::ChevronDown,
                    s.t("More rule types", "更多规则类型"),
                ),
                &s.menu_focus.rule,
                move |mut menu, _, _| {
                    for other in Kind::POLICIES.into_iter().filter(|k| *k != kind) {
                        let owner = owner.clone();
                        menu = menu.item(PopupMenuItem::new(other.label(locale)).on_click(
                            move |_, w, cx| {
                                if let Some(owner) = owner.upgrade() {
                                    owner.update(cx, |s, cx| new_rule(s, other, w, cx));
                                }
                            },
                        ));
                    }
                    menu
                },
            ));
        }
        pane = pane.child(tools.child(additions));
        let query = page
            .search
            .as_ref()
            .map(|input| input.read(cx).value().trim().to_lowercase())
            .unwrap_or_default();
        let rows: Vec<_> = Row::all(&s.settings, bp)
            .enumerate()
            .filter(|(_, row)| {
                bp || self.filter == Filter::All || self.filter == Filter::Rules(row.kind())
            })
            .filter(|(_, row)| {
                query.is_empty()
                    || [
                        row.name(),
                        row.pattern(),
                        row.method().unwrap_or_default(),
                        row.target(),
                        row.id(),
                    ]
                    .iter()
                    .any(|value| value.to_lowercase().contains(&query))
            })
            .map(|(ix, _)| ix)
            .collect();
        if rows.is_empty() {
            return pane
                .child(Empty::new().min_h_0().p_3().child(caption(
                    if query.is_empty() {
                        s.t(
                            "No rules yet. Create one above.",
                            "暂无规则，请在上方新增。",
                        )
                    } else {
                        s.t(
                            "No matches. Clear the filter to see all rules.",
                            "没有匹配项，清空筛选可查看全部规则。",
                        )
                    },
                    cx,
                )))
                .into_any_element();
        }
        if !compact {
            pane = pane.child(rule_header(s, bp, cx));
        }
        pane.child(
            uniform_list(
                if bp { "bp-rows" } else { "policy-rows" },
                rows.len(),
                cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                    range
                        .filter_map(|ix| Row::at(&s.settings, bp, rows[ix]))
                        .map(|row| rule_row(s, row, compact, cx))
                        .collect()
                }),
            )
            .track_scroll(&page.scroll)
            .w_full()
            .min_w_0()
            .flex_1()
            .min_h_0(),
        )
        .into_any_element()
    }
}

impl State {
    fn filters(&self, s: &Workspace, w: &Window, cx: &mut Cx) -> Div {
        let mut filters = choices("policy-type", w);
        let narrow = w.viewport_size().width < w.rem_size() * 35.;
        for kind in std::iter::once(Filter::All)
            .chain(Kind::POLICIES.map(Filter::Rules))
            .chain([Filter::Network])
        {
            let label = match kind {
                Filter::All => s.t("All", "全部"),
                Filter::Rules(k) => k.label(s.locale()),
                Filter::Network => s.t("Throttle & cache", "限速与缓存"),
            };
            filters = filters.child(
                Button::new(format!("filter-{kind:?}"))
                    .selected(self.filter == kind)
                    .label(if narrow {
                        match kind {
                            Filter::Rules(Kind::Local) => s.t("Local", "本地"),
                            Filter::Rules(Kind::Remote) => s.t("Remote", "远程"),
                            Filter::Network => s.t("Network", "网络"),
                            _ => label,
                        }
                    } else {
                        label
                    })
                    .accessibility_label(label)
                    .when(narrow, |b| b.tooltip(label))
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.pages.rules.filter = kind;
                        s.pages
                            .rules
                            .policies
                            .scroll
                            .scroll_to_item(0, ScrollStrategy::Top);
                        cx.notify();
                    })),
            );
        }
        command_bar(w, cx).child(filters)
    }
}

fn new_rule(s: &mut Workspace, kind: Kind, w: &mut Window, cx: &mut Cx) {
    let bp = kind == Kind::Breakpoint;
    let route = if bp {
        Route::Breakpoints
    } else {
        Route::Rewrite
    };
    if s.route != route || s.pages.rules.page(bp).editor.is_some() {
        return;
    }
    match Rule::new(kind) {
        Ok(rule) => open_editor(s, rule, true, w, cx),
        Err(error) => w.push_notification(error, cx),
    }
}

fn network(s: &Workspace, w: &Window, cx: &mut Cx) -> Div {
    let row = command_bar(w, cx)
        .gap_2()
        .child(
            Checkbox::new("no-cache")
                .label(s.t("No cache", "禁用缓存"))
                .checked(s.settings.no_cache_enabled)
                .on_change(cx.listener(|s, v: &bool, w, cx| {
                    let value = *v;
                    s.patch_settings(w, cx, move |cfg| {
                        cfg.no_cache_enabled = value;
                        Ok(())
                    })
                })),
        )
        .child(
            Checkbox::new("throttle")
                .label(s.t("Throttle", "限速"))
                .checked(s.settings.throttle_enabled)
                .on_change(cx.listener(|s, v: &bool, w, cx| {
                    let value = *v;
                    s.patch_settings(w, cx, move |cfg| {
                        cfg.throttle_enabled = value;
                        Ok(())
                    })
                })),
        );
    let mut profiles = choices("speed-profile", w);
    for profile in ["56K Modem", "ISDN", "3G", "4G/LTE", "WiFi", "No Limit"] {
        let label = match profile {
            "56K Modem" => s.t("56K Modem", "56K 调制解调器"),
            "WiFi" => "Wi-Fi",
            "No Limit" => s.t("No Limit", "不限速"),
            _ => profile,
        };
        profiles = profiles.child(
            Button::new(profile)
                .selected(s.settings.throttle_profile == profile)
                .label(label)
                .on_click(cx.listener(move |s, _, w, cx| {
                    s.patch_settings(w, cx, move |cfg| {
                        cfg.throttle_profile = profile.into();
                        Ok(())
                    });
                })),
        );
    }
    v_flex().child(row).child(
        v_flex()
            .gap_2()
            .p_3()
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(s.t("Speed profile", "限速预设")),
            )
            .child(profiles)
            .child(caption(
                s.t(
                    "Requires throttling. Changes apply on the next proxy start.",
                    "开启限速后使用所选预设，下次启动代理时生效。",
                ),
                cx,
            )),
    )
}

fn rule_header(s: &Workspace, bp: bool, cx: &App) -> Div {
    h_flex()
        .px_3()
        .gap_2()
        .h(rems(1.875))
        .flex_shrink_0()
        .bg(cx.theme().sidebar)
        .border_b_1()
        .border_color(cx.theme().border)
        .child(div().w_4())
        .child(
            caption(
                if bp {
                    s.t("Pause on", "暂停阶段")
                } else {
                    s.t("Type", "类型")
                },
                cx,
            )
            .w_24(),
        )
        .child(
            h_flex()
                .flex_1()
                .gap_3()
                .child(caption(s.t("Name", "名称"), cx).w_48())
                .child(caption(
                    if bp {
                        s.t("Method and URL", "方法与网址")
                    } else {
                        s.t("Match and target", "匹配条件与目标")
                    },
                    cx,
                )),
        )
}

fn rule_row(s: &Workspace, row: Row<'_>, compact: bool, cx: &mut Cx) -> Div {
    let l = s.locale();
    let key = format!("{:?}-{}", row.kind(), row.id());
    let detail = match row {
        Row::Breakpoint(r) => phase_label(r.phase, l).to_owned(),
        Row::Rewrite(r) => format!("{} · {}", Kind::Rewrite.label(l), r.actions.len()),
        _ => row.kind().label(l).to_owned(),
    };
    let summary = if row.target().is_empty() {
        format!("{}  {}", row.method().unwrap_or("*"), row.pattern())
    } else {
        format!("{} → {}", row.pattern(), row.target())
    };
    let rule = Arc::new(row.owned());
    let original = rule.clone();
    let label = format!("{} · {}", s.t("Enabled", "启用"), row.name());
    let info = format!("{}\n{summary}", row.name());
    let name = div()
        .min_w_0()
        .truncate()
        .font_weight(FontWeight::MEDIUM)
        .child(row.name().to_owned());
    let summary = div()
        .min_w_0()
        .truncate()
        .text_xs()
        .font_family(cx.theme().mono_font_family.clone())
        .text_color(cx.theme().muted_foreground)
        .child(summary);
    let identity = div()
        .id(format!("rule-{key}"))
        .flex_1()
        .min_w_0()
        .flex()
        .gap_1()
        .when(compact, |v| v.flex_col().gap_0())
        .when(!compact, |v| v.items_center().gap_3())
        .child(name.when(!compact, |v| v.w_48().flex_shrink_0()))
        .child(summary)
        .tooltip(move |w, cx| {
            gpui_kit::component::tooltip::Tooltip::new(info.clone()).build(w, cx)
        });
    h_flex()
        .w_full()
        .min_w_0()
        .px_3()
        .hover(|v| v.bg(cx.theme().list_hover))
        .h(if compact { rems(3.) } else { rems(2.5) })
        .gap_2()
        .border_b_1()
        .border_color(cx.theme().border)
        .child(
            div().w_4().flex_shrink_0().child(
                Checkbox::new(format!("toggle-{key}"))
                    .checked(row.enabled())
                    .accessibility_label(label)
                    .on_change(cx.listener(move |s, value: &bool, w, cx| {
                        let mut after = (*original).clone();
                        after.set_enabled(*value);
                        let change = Change {
                            before: Some((*original).clone()),
                            after: Some(after),
                        };
                        s.patch_settings(w, cx, move |cfg| change.apply(cfg, l));
                    })),
            ),
        )
        .child(div().w_24().flex_shrink_0().text_xs().child(detail))
        .child(identity)
        .child(
            Button::new(format!("edit-{key}"))
                .flex_shrink_0()
                .ghost()
                .small()
                .label(s.t("Edit…", "编辑…"))
                .accessibility_label(format!("{} {}", s.t("Edit", "编辑"), row.name()))
                .on_click(
                    cx.listener(move |s, _, w, cx| open_editor(s, (*rule).clone(), false, w, cx)),
                ),
        )
}

fn open_editor(s: &mut Workspace, rule: Rule, new: bool, w: &mut Window, cx: &mut Cx) {
    let page = s
        .pages
        .rules
        .page_mut(rule.row().kind() == Kind::Breakpoint);
    page.error = None;
    let editor = Editor::new(rule, new, w, cx);
    w.focus(&editor.name.focus_handle(cx), cx);
    page.editor = Some(editor);
    cx.notify();
}

// Only the initiating write can confirm this draft, even if the live row changes again.
fn save(s: &mut Workspace, delete: bool, w: &mut Window, cx: &mut Cx) {
    let bp = s.route == Route::Breakpoints;
    let page = s.pages.rules.page(bp);
    let Some(editor) = &page.editor else { return };
    if page.saving {
        return;
    }
    let change = match editor.change(delete, s.locale(), cx) {
        Ok(change) => change,
        Err(error) => {
            s.pages.rules.page_mut(bp).error = Some(error);
            cx.notify();
            return;
        }
    };
    let page = s.pages.rules.page_mut(bp);
    page.error = None;
    if change.before == change.after {
        page.close_editor(true, w, cx);
        return;
    }
    page.saving = true;
    cx.notify();
    let l = s.locale();
    let edit = change.clone();
    s.patch_settings_in(
        w,
        cx,
        move |cfg| edit.apply(cfg, l),
        move |s, result, w, cx| {
            let active = s.route
                == if bp {
                    Route::Breakpoints
                } else {
                    Route::Rewrite
                };
            let page = s.pages.rules.page_mut(bp);
            page.saving = false;
            match result {
                Ok(snapshot) if change.committed(&snapshot) => page.close_editor(active, w, cx),
                Err(e) => page.error = Some(e),
                Ok(_) => {
                    page.error = Some(
                        l.text(
                            "Save unconfirmed. Your draft is still here.",
                            "未确认保存，草稿已保留。",
                        )
                        .into(),
                    )
                }
            }
        },
    );
}
