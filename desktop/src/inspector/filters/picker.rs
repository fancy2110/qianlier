use super::*;
use ui::{Glyph, icon, icon_button, unit};

impl Workspace {
    pub(crate) fn dismiss_pickers(&mut self) {
        self.ins.library.dismiss();
        self.ins.filters.open = false;
        self.ins.devices.open = false;
        self.close_service_menu();
        self.notifications.open = false;
    }

    pub(crate) fn close_recent(&mut self, cx: &mut Cx) {
        if self.ins.library.open {
            self.ins.library.dismiss();
            cx.notify();
        }
    }

    pub(crate) fn has_plan(&self) -> bool {
        !self.ins.filters.conditions.empty()
    }

    fn show_recent(&mut self, all: bool, w: &mut Window, cx: &mut Cx) {
        self.dismiss_pickers();
        let lib = &mut self.ins.library;
        lib.all = all;
        lib.open = true;
        lib.scroll = ScrollHandle::new();
        w.focus(&self.query.focus_handle(cx), cx);
        self.refresh(w, cx);
        cx.notify();
    }

    pub(super) fn query_key(&mut self, key: &str, w: &mut Window, cx: &mut Cx) -> bool {
        let focus = self.query.focus_handle(cx).is_focused(w);
        if focus && self.query.read(cx).is_composing() {
            return false;
        }
        if self.ins.library.open && key == "escape" {
            self.close_recent(cx);
            w.focus(&self.query.focus_handle(cx), cx);
            return true;
        }
        if !focus {
            return false;
        }
        if !self.ins.library.open {
            if key != "down" {
                return false;
            }
            self.show_recent(false, w, cx);
            return true;
        }
        let lib = &mut self.ins.library;
        let last = lib.rows().len().saturating_sub(1);
        match key {
            "down" => lib.cursor = (lib.cursor + 1).min(last),
            "up" => lib.cursor = lib.cursor.saturating_sub(1),
            "home" => lib.cursor = 0,
            "end" => lib.cursor = last,
            "tab" if !lib.rows().is_empty() => {
                w.focus(&self.menu_focus.edit_plan, cx);
                return true;
            }
            "enter" => {
                if let Some(id) = lib.rows().get(lib.cursor).map(|p| p.id) {
                    self.pick_plan(id, w, cx);
                }
                return true;
            }
            _ => return false,
        }
        lib.scroll.scroll_to_item(lib.cursor);
        cx.notify();
        true
    }

    pub(in crate::inspector) fn query_picker(&self, w: &Window, cx: &mut Cx) -> Div {
        let open = self.ins.library.open;
        let trigger = icon_button(
            "show-recent",
            Glyph::ChevronDown,
            self.t("Recent filters", "最近方案"),
        )
        .selected(open)
        .aria_expanded(open)
        .on_click(cx.listener(|s, event: &ClickEvent, w, cx| {
            // Pointer activation shares the input's mouse-down below. A second
            // press dismisses the panel before click, so don't reopen it here.
            if !event.is_keyboard() {
                return;
            }
            if s.ins.library.open {
                s.close_recent(cx);
            } else {
                s.show_recent(false, w, cx);
            }
        }));
        let focused = self.query.focus_handle(cx).is_focused(w);
        let input = Input::new(&self.query)
            .id("traffic-query")
            .small()
            .h_8()
            .appearance(false)
            .text_size(unit(13.))
            .prefix(
                icon(Glyph::Search)
                    .size_4()
                    .text_color(cx.theme().muted_foreground),
            )
            .cleanable(true)
            .aria_label(self.t("Filter traffic", "筛选流量"));
        h_flex()
            .relative()
            .h(unit(34.))
            .flex_shrink_0()
            .rounded(unit(7.))
            .border_1()
            .border_color(cx.theme().border)
            .bg(ui::palette(cx).field)
            .hover(|v| v.border_color(cx.theme().input))
            .when(focused, |v| {
                v.border_2()
                    .border_color(cx.theme().ring)
                    .bg(ui::palette(cx).field)
            })
            .child(
                h_flex()
                    .min_w_0()
                    .flex_1()
                    .when(!open, |v| {
                        v.on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|s, _, w, cx| s.show_recent(false, w, cx)),
                        )
                    })
                    .child(div().min_w_0().flex_1().child(input))
                    .child(trigger),
            )
            .child(div().w_px().h_4().mx_0p5().bg(cx.theme().border))
            .child(self.filter_picker(cx))
            .when(open, |row| {
                row.child(
                    deferred(
                        div()
                            .absolute()
                            .top_9()
                            .right_0()
                            .w_full()
                            .min_w(unit(288.))
                            .child(self.recent_panel(w, cx)),
                    )
                    .with_priority(2),
                )
            })
    }

    fn recent_panel(&self, w: &Window, cx: &Cx) -> impl IntoElement + use<> {
        let lib = &self.ins.library;
        let all = lib.all;
        let mut tabs = ButtonGroup::new("plan-history").small();
        for (saved, id, title) in [
            (false, "recent-tab", self.t("Recent", "最近使用")),
            (true, "saved-tab", self.t("Saved", "已保存")),
        ] {
            tabs = tabs.child(
                crate::ui::segment(Button::new(id).label(title), saved == all, cx)
                    .when(saved == all, |b| {
                        b.text_color(cx.theme().info)
                            .font_weight(FontWeight::SEMIBOLD)
                    })
                    .on_click(cx.listener(move |s, _, w, cx| s.show_recent(saved, w, cx))),
            );
        }
        let mut rows = v_flex()
            .id("plan-rows")
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&lib.scroll)
            .max_h(
                (w.viewport_size().height - w.rem_size() * 14.)
                    .clamp(w.rem_size() * 3., w.rem_size() * 15.),
            );
        let plans = lib.rows();
        if plans.is_empty() {
            rows = rows.child(
                div()
                    .p_3()
                    .text_color(cx.theme().muted_foreground)
                    .child(if all {
                        self.t("No saved filters", "尚未保存方案")
                    } else {
                        self.t("No recent filters", "暂无最近使用的方案")
                    }),
            );
        }
        for (ix, plan) in plans.into_iter().enumerate() {
            let id = plan.id;
            let summary = plan.summary(self.locale());
            let count = lib
                .results
                .counts
                .get(&id)
                .map_or_else(|| "…".to_owned(), usize::to_string);
            let selected = ix == lib.cursor;
            let name = format!("{} · {summary} · {count}", plan.name);
            let row = Button::new(("use-plan", id))
                .ghost()
                .flex_1()
                .min_w_0()
                .h_12()
                .px_2()
                .accessibility_label(name.clone())
                .tooltip(name)
                .when(selected, |b| {
                    b.bg(cx.theme().accent).text_color(cx.theme().info)
                })
                .child(
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .gap_2()
                        .child(icon(Glyph::Clock))
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .truncate()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(plan.name.clone()),
                                )
                                .child(
                                    div()
                                        .truncate()
                                        .text_xs()
                                        .text_color(cx.theme().muted_foreground)
                                        .child(summary),
                                ),
                        )
                        .child(count),
                )
                .on_click(cx.listener(move |s, _, w, cx| s.pick_plan(id, w, cx)));
            rows = rows.child(
                h_flex()
                    .flex_shrink_0()
                    .child(row)
                    .child(
                        icon_button(
                            ("edit-plan", id),
                            Glyph::Pencil,
                            self.t("Edit filter…", "编辑方案…"),
                        )
                        .when(selected, |b| b.track_focus(&self.menu_focus.edit_plan))
                        .on_click(
                            cx.listener(move |s, _, w, cx| s.open_editor(Some(id), false, w, cx)),
                        ),
                    )
                    .when(all, |r| {
                        r.child(
                            icon_button(
                                ("forget-plan", id),
                                Glyph::Trash,
                                self.t("Remove saved filter", "移除已保存方案"),
                            )
                            .on_click(cx.listener(move |s, _, w, cx| s.forget_plan(id, w, cx))),
                        )
                    }),
            );
        }
        v_flex()
            .id("recent-panel")
            .occlude()
            .on_mouse_down_out(cx.listener(|s, _, _, cx| s.close_recent(cx)))
            .w_full()
            .p_1p5()
            .gap_1()
            .text_xs()
            .bg(cx.theme().popover)
            .text_color(cx.theme().popover_foreground)
            .rounded(cx.theme().radius_lg)
            .border_1()
            .border_color(cx.theme().border)
            .shadow_lg()
            .child(
                h_flex().px_1().justify_between().child(tabs).child(
                    div()
                        .text_color(cx.theme().muted_foreground)
                        .child(self.t("Matches", "匹配")),
                ),
            )
            .child(rows)
            .child(
                h_flex()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .pt_1()
                    .justify_between()
                    .child(
                        button("new-plan", self.t("New filter…", "新建筛选方案…"))
                            .text_color(cx.theme().info)
                            .on_click(cx.listener(|s, _, w, cx| s.open_editor(None, false, w, cx))),
                    )
                    .child(
                        div()
                            .pr_2()
                            .text_color(cx.theme().muted_foreground)
                            .child("↑ ↓   ↵"),
                    ),
            )
    }

    pub(in crate::inspector) fn filter_summary(&self, cx: &Cx) -> Option<Div> {
        let f = &self.ins.filters;
        let active = f.active() || f.favorites_only || !self.query.read(cx).value().is_empty();
        let undo = self.ins.library.has_undo();
        let hidden = self.ins.selected_ix.is_none()
            && self
                .ins
                .record
                .as_ref()
                .and_then(|r| r.as_proxy())
                .is_some_and(|r| {
                    self.notes.read(cx).value().as_ref()
                        != r.metadata.notes.as_deref().unwrap_or_default()
                        || self.tags.read(cx).value().as_ref() != r.metadata.tags.join(", ")
                });
        if !active && !undo && !hidden {
            return None;
        }
        let saved = f.active_id.and_then(|id| self.ins.library.find(id));
        let label = saved.map(|p| p.name.clone()).unwrap_or_else(|| {
            let mut parts = vec![];
            if !f.origins.is_empty() {
                parts.push(format!(
                    "{} {}",
                    f.origins.len(),
                    self.t("devices", "台设备")
                ));
            }
            if f.favorites_only {
                parts.push(self.t("Starred", "仅收藏").to_owned());
            }
            if self.has_plan() {
                parts.push(self.current_plan(cx).summary(self.locale()));
            }
            if parts.is_empty() {
                self.t("Edit filter…", "编辑筛选…").to_owned()
            } else {
                parts.join(" · ")
            }
        });
        Some(
            v_flex()
                .gap_1()
                .when(hidden, |v| {
                    v.child(
                        h_flex()
                            .justify_between()
                            .text_xs()
                            .child(self.t("Draft kept", "草稿已保留"))
                            .child(
                                icon_button(
                                    "return-draft",
                                    Glyph::ArrowLeft,
                                    self.t("Return to draft", "返回草稿"),
                                )
                                .on_click(cx.listener(
                                    |s, _, w, cx| {
                                        let tag = s
                                            .ins
                                            .record
                                            .as_ref()
                                            .and_then(|r| r.as_proxy())
                                            .is_some_and(|r| {
                                                s.tags.read(cx).value().as_ref()
                                                    != r.metadata.tags.join(", ")
                                            });
                                        s.reveal_after_switch();
                                        s.reset_filter(w, cx);
                                        s.ins.show_details = true;
                                        s.select_detail_tab(if tag { 6 } else { 7 }, w, cx);
                                    },
                                )),
                            ),
                    )
                })
                .child(
                    h_flex()
                        .gap_1()
                        .when(active, |r| {
                            r.child(
                                Button::new("edit-current")
                                    .ghost()
                                    .small()
                                    .min_w_0()
                                    .flex_1()
                                    .bg(cx.theme().accent)
                                    .text_color(cx.theme().info)
                                    .accessibility_label(label.clone())
                                    .tooltip(label.clone())
                                    .child(
                                        h_flex()
                                            .w_full()
                                            .min_w_0()
                                            .gap_1()
                                            .child(div().flex_1().truncate().child(label))
                                            .child(icon(Glyph::Pencil)),
                                    )
                                    .on_click(cx.listener(|s, _, w, cx| {
                                        s.open_editor(s.ins.filters.active_id, true, w, cx)
                                    })),
                            )
                        })
                        .when(!active, |r| {
                            r.child(
                                div()
                                    .flex_1()
                                    .text_xs()
                                    .child(self.t("All sessions", "全部会话")),
                            )
                        })
                        .when(undo, |r| {
                            r.child(
                                icon_button(
                                    "undo-filter",
                                    Glyph::Undo2,
                                    self.t("Undo filter", "撤销筛选"),
                                )
                                .size(unit(26.))
                                .on_click(cx.listener(|s, _, w, cx| s.undo_filter(w, cx))),
                            )
                        })
                        .when(active, |r| {
                            r.child(
                                button("reset-filters", self.t("Reset", "重置"))
                                    .px_1()
                                    .on_click(cx.listener(|s, _, w, cx| s.reset_filter(w, cx))),
                            )
                        }),
                ),
        )
    }
}
