//! Rules persist through the workspace settings lock. Breakpoint hits and
//! decisions stay in the window's single cross-route queue (events.rs).
use super::*;
use gpui_kit::component::checkbox::Checkbox;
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
    events: Option<Subscription>,
    restart: bool,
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
        state.events.get_or_insert_with(|| {
            cx.subscribe_self(|s, event: &WorkspaceEvent, cx| {
                let restart = match event {
                    WorkspaceEvent::SettingsSaved { restart_required } => *restart_required,
                    WorkspaceEvent::ServiceChanged(status) if status == "Idle" => false,
                    _ => return,
                };
                s.pages.rules.restart = restart;
                cx.notify();
            })
        });
        if s.route == Route::Scripts {
            state.scripts.enter(w, cx);
            return;
        }
        let page = state.page_mut(s.route == Route::Breakpoints);
        page.search.get_or_insert_with(|| {
            let input = cx.new(|cx| InputState::new(w, cx));
            cx.subscribe(&input, |_, _, event, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify()
                }
            })
            .detach();
            input
        });
    }

    fn render(&self, s: &Workspace, _: &mut Window, cx: &mut Cx) -> AnyElement {
        if s.route == Route::Scripts {
            return self.scripts.render(s, cx);
        }
        let bp = s.route == Route::Breakpoints;
        let page = self.page(bp);
        let mut pane = v_flex().size_full().min_h_0().gap_3().p_4();
        if self.restart {
            let hint = s.t(
                "Restart the proxy to apply saved changes.",
                "请重启代理以应用已保存的更改。",
            );
            let notice = div()
                .id("rules-restart")
                .role(Role::Status)
                .aria_label(hint)
                .text_color(cx.theme().warning)
                .child(hint);
            #[cfg(test)]
            let notice = gpui_kit::test::TestSupportExt::test_support(notice);
            pane = pane.child(notice);
        }
        if let Some(error) = &page.error {
            pane = pane.child(div().text_color(cx.theme().danger).child(error.clone()));
        }
        if let Some(editor) = &page.editor {
            return pane
                .child(editor.render(s, page.saving, cx))
                .into_any_element();
        }
        let mut tools = h_flex().gap_2().flex_wrap();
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
            pane = pane.child(self.filters(s, cx));
            if self.filter == Filter::Network {
                return pane.child(network(s, cx)).into_any_element();
            }
            if self.filter == Filter::All {
                pane = pane.child(network(s, cx));
            }
        }
        if let Some(input) = &page.search {
            tools = tools.child(s.t("Filter", "筛选")).child(
                div().flex_1().min_w_32().child(
                    Input::new(input)
                        .id("rule-search")
                        .small()
                        .aria_label(s.t("Filter rules", "筛选规则")),
                ),
            );
        }
        let kinds = if bp {
            vec![Kind::Breakpoint]
        } else {
            match self.filter {
                Filter::Rules(kind) => vec![kind],
                _ => Kind::POLICIES.to_vec(),
            }
        };
        for kind in kinds {
            tools = tools.child(
                Button::new(format!("new-{kind:?}"))
                    .small()
                    .label(format!("+ {}", kind.label(s.locale())))
                    .on_click(cx.listener(move |s, _, w, cx| match Rule::new(kind) {
                        Ok(rule) => open_editor(s, rule, true, w, cx),
                        Err(error) => w.push_notification(error, cx),
                    })),
            );
        }
        pane = pane.child(tools);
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
                .child(
                    div()
                        .text_color(cx.theme().muted_foreground)
                        .child(if query.is_empty() {
                            s.t(
                                "No rules yet. Add a rule above.",
                                "暂无规则。在上方添加规则。",
                            )
                        } else {
                            s.t("No matching rules.", "没有匹配的规则。")
                        }),
                )
                .into_any_element();
        }
        pane.child(
            uniform_list(
                if bp { "bp-rows" } else { "policy-rows" },
                rows.len(),
                cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                    range
                        .filter_map(|ix| Row::at(&s.settings, bp, rows[ix]))
                        .map(|row| rule_row(s, row, cx))
                        .collect()
                }),
            )
            .flex_1()
            .min_h_0(),
        )
        .into_any_element()
    }
}

impl State {
    fn filters(&self, s: &Workspace, cx: &mut Cx) -> Div {
        let mut filters = h_flex().gap_1().flex_wrap();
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
                    .ghost()
                    .small()
                    .selected(self.filter == kind)
                    .label(label)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.pages.rules.filter = kind;
                        cx.notify();
                    })),
            );
        }
        filters
    }
}

fn network(s: &Workspace, cx: &mut Cx) -> Div {
    let mut row = h_flex()
        .flex_wrap()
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
    for profile in ["56K Modem", "ISDN", "3G", "4G/LTE", "WiFi", "No Limit"] {
        row = row.child(
            Button::new(profile)
                .small()
                .ghost()
                .selected(s.settings.throttle_profile == profile)
                .label(profile)
                .on_click(cx.listener(move |s, _, w, cx| {
                    s.patch_settings(w, cx, move |cfg| {
                        cfg.throttle_profile = profile.into();
                        Ok(())
                    });
                })),
        );
    }
    row
}

fn rule_row(s: &Workspace, row: Row<'_>, cx: &mut Cx) -> Div {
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
    h_flex()
        .h_10()
        .gap_3()
        .border_b_1()
        .border_color(cx.theme().border)
        .child(
            Checkbox::new(format!("toggle-{key}"))
                .checked(row.enabled())
                .label(s.t("Enabled", "启用"))
                .on_change(cx.listener(move |s, value: &bool, w, cx| {
                    let mut after = (*original).clone();
                    after.set_enabled(*value);
                    let change = Change {
                        before: Some((*original).clone()),
                        after: Some(after),
                    };
                    s.patch_settings(w, cx, move |cfg| change.apply(cfg, l));
                })),
        )
        .child(div().w_32().truncate().child(detail))
        .child(div().w_40().truncate().child(row.name().to_owned()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(cx.theme().muted_foreground)
                .truncate()
                .child(summary),
        )
        .child(
            Button::new(format!("edit-{key}"))
                .small()
                .label(s.t("Edit…", "编辑…"))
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

// patch_settings has no failure callback. The closure signals while holding
// the backend lock. Reading that same lock waits for validation and disk I/O.
// Only the confirmed row (or confirmed absence) may dismiss this draft.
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
        page.editor = None;
        cx.notify();
        return;
    }
    page.saving = true;
    cx.notify();
    let (tx, rx) = tokio::sync::oneshot::channel();
    let l = s.locale();
    let edit = change.clone();
    s.patch_settings(w, cx, move |cfg| {
        let result = edit.apply(cfg, l);
        tx.send(result.clone()).map_err(|_| "Rule editor closed")?;
        result
    });
    let backend = s.backend.clone();
    s.run(
        w,
        cx,
        async move {
            let result = rx.await.map_err(|e| e.to_string()).and_then(|v| v);
            let settings = commands::settings::get_settings(&backend.state).await;
            Ok((result, settings))
        },
        move |s, (result, settings), _, cx| {
            let page = s.pages.rules.page_mut(bp);
            page.saving = false;
            match (result, settings) {
                (Ok(()), Ok(snapshot)) if change.committed(&snapshot) => {
                    page.editor = None;
                    page.error = None;
                }
                (Err(e), Ok(snapshot)) => {
                    // A stale edit must be reopenable against the current row.
                    s.settings = snapshot;
                    page.error = Some(e);
                }
                (_, Err(e)) => page.error = Some(e),
                _ => {
                    page.error = Some(
                        l.text(
                            "Save unconfirmed. Your draft is still here.",
                            "未确认保存，草稿已保留。",
                        )
                        .into(),
                    )
                }
            }
            cx.notify();
        },
    );
}
