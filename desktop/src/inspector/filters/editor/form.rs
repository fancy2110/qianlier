use super::*;
use ui::icon;

impl Workspace {
    pub(super) fn edit_form(&self, e: &Editor, narrow: bool, cx: &Cx) -> Div {
        let name = self.t("Name", "方案名称");
        let attributes = e.attributes;
        let mut tabs = ButtonGroup::new("editor-tabs").small();
        for (active, id, label) in [
            (false, "keywords", self.t("Keywords", "关键词")),
            (true, "attributes", self.t("Attributes", "高级条件")),
        ] {
            tabs = tabs.child(
                crate::ui::segment(Button::new(id).label(label), active == attributes, cx)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        if let Some(e) = &mut s.ins.editor {
                            e.attributes = active;
                            e.scroll = ScrollHandle::new();
                            cx.notify();
                        }
                    })),
            );
        }
        let header = h_flex().flex_shrink_0().gap_2().child(name).child(
            div().flex_1().min_w_0().child(
                crate::ui::field(&e.name, 31., cx)
                    .id("plan-name")
                    .aria_label(name)
                    .small()
                    .h_8(),
            ),
        );
        let mut form = v_flex()
            .min_w_0()
            .flex_1()
            .px_4()
            .pt_3()
            .gap_2()
            .when(narrow, |v| v.px_3().pt_1().gap_1());
        if narrow {
            form = form.child(header.child(tabs));
        } else {
            form = form.child(header);
            form = form.child(
                h_flex()
                    .justify_between()
                    .child(tabs)
                    .when(attributes, |h| {
                        h.child(
                            button("reset-attributes", self.t("Reset attributes", "重置属性"))
                                .on_click(cx.listener(|s, _, w, cx| {
                                    if let Some(e) = &mut s.ins.editor {
                                        e.selected.clear();
                                        s.draft_changed(w, cx);
                                    }
                                })),
                        )
                    }),
            );
        }
        let mut body = v_flex()
            .id("editor-body")
            .flex_1()
            .min_h_0()
            .gap_2()
            .py_2()
            .when(narrow, |v| v.gap_1().py_1())
            .border_t_1()
            .border_color(cx.theme().border)
            .overflow_y_scroll()
            .track_scroll(&e.scroll);
        if let Some(q) = &e.extra {
            let label = self.t("AND search", "且搜索");
            body = body.child(
                h_flex().gap_2().flex_shrink_0().child(label).child(
                    div().flex_1().child(
                        crate::ui::field(q, 31., cx)
                            .id("plan-extra")
                            .aria_label(label)
                            .cleanable(true)
                            .small(),
                    ),
                ),
            );
        }
        if attributes {
            if narrow && !e.selected.is_empty() {
                body = body.child(
                    button("reset-attributes", self.t("Reset attributes", "重置属性")).on_click(
                        cx.listener(|s, _, w, cx| {
                            if let Some(e) = &mut s.ins.editor {
                                e.selected.clear();
                                s.draft_changed(w, cx);
                            }
                        }),
                    ),
                );
            }
            body = body.children(self.attributes(e, cx));
        } else {
            body = body.child(
                h_flex()
                    .gap_2()
                    .flex_shrink_0()
                    .child(self.t("Match groups", "组间关系"))
                    .child(self.logic(None, e.any, narrow, cx))
                    .child(div().flex_1())
                    .child(
                        Button::new("add-group")
                            .small()
                            .label(self.t("Add group", "添加组"))
                            .on_click(cx.listener(|s, _, w, cx| s.add_word(None, w, cx))),
                    ),
            );
            for (ix, group) in e.groups.iter().enumerate() {
                if ix != 0 {
                    let line = || div().flex_1().h_px().bg(cx.theme().border);
                    body = body.child(
                        h_flex()
                            .flex_shrink_0()
                            .gap_3()
                            .text_xs()
                            .text_color(cx.theme().info)
                            .child(line())
                            .child(self.join_word(e.any))
                            .child(line()),
                    );
                }
                body = body.child(self.edit_group(group, ix, narrow, cx));
            }
        }
        form.child(body)
    }

    fn join_word(&self, any: bool) -> &'static str {
        if any {
            self.t("OR", "或")
        } else {
            self.t("AND", "且")
        }
    }

    fn logic(&self, group: Option<u64>, any: bool, compact: bool, cx: &Cx) -> ButtonGroup {
        let mut tabs = ButtonGroup::new(("logic", group.unwrap_or_default())).small();
        for (choice, en, zh) in [(false, "All", "全部满足"), (true, "Any", "任一满足")] {
            let label = if compact && self.chinese {
                if choice { "任一" } else { "全部" }
            } else {
                self.t(en, zh)
            };
            tabs = tabs.child(
                crate::ui::segment(
                    Button::new((
                        if choice { "any" } else { "all" },
                        group.unwrap_or_default(),
                    ))
                    .label(label),
                    choice == any,
                    cx,
                )
                .when(choice == any, |b| {
                    b.text_color(cx.theme().info)
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .on_click(cx.listener(move |s, _, w, cx| {
                    if let Some(e) = &mut s.ins.editor {
                        if let Some(id) = group {
                            if let Some(g) = e.groups.iter_mut().find(|g| g.id == id) {
                                g.any = choice;
                            }
                        } else {
                            e.any = choice;
                        }
                        s.draft_changed(w, cx);
                    }
                })),
            );
        }
        tabs
    }

    fn edit_group(&self, g: &Inputs, ix: usize, narrow: bool, cx: &Cx) -> Div {
        let id = g.id;
        let name = if self.chinese {
            format!("第 {} 组", ix + 1)
        } else {
            format!("Group {}", ix + 1)
        };
        let row = h_flex()
            .gap_1()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(name.clone()))
            .when(g.words.len() > 1, |h| {
                h.child(self.logic(Some(id), g.any, narrow, cx))
            })
            .child(div().flex_1())
            .child(
                Button::new(("add-word", id))
                    .small()
                    .ghost()
                    .text_color(cx.theme().info)
                    .label(self.t("Add keyword", "添加关键词"))
                    .on_click(cx.listener(move |s, _, w, cx| s.add_word(Some(id), w, cx))),
            )
            .child(
                icon_button(
                    ("remove-group", id),
                    Glyph::Trash,
                    self.t("Remove group", "删除组"),
                )
                .size_6()
                .on_click(cx.listener(move |s, _, w, cx| s.remove_word(id, None, w, cx))),
            );
        let mut group = v_flex().gap_1().flex_shrink_0().child(row);
        let columns = if narrow { 2 } else { 1 };
        for (j, chunk) in g.words.chunks(columns).enumerate() {
            let mut row = h_flex().gap_1().min_w_0();
            for (i, field) in chunk.iter().enumerate() {
                let n = j * columns + i;
                let key = field.entity_id().as_u64();
                let label = format!("{} · {} {}", name, self.t("Keyword", "关键词"), n + 1);
                if n != 0 {
                    row = row.child(
                        div()
                            .w_8()
                            .text_center()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(self.join_word(g.any)),
                    );
                } else if !narrow {
                    row = row.child(h_flex().w_8().justify_center().child(icon(Glyph::Search)));
                }
                row = row
                    .child(
                        div().flex_1().min_w_0().child(
                            crate::ui::field(field, 31., cx)
                                .id(("word", key))
                                .aria_label(label)
                                .small()
                                .h_8(),
                        ),
                    )
                    .child(
                        icon_button(
                            ("remove-word", key),
                            Glyph::X,
                            self.t("Remove keyword", "移除关键词"),
                        )
                        .size_6()
                        .on_click(
                            cx.listener(move |s, _, w, cx| s.remove_word(id, Some(key), w, cx)),
                        ),
                    );
            }
            group = group.child(row);
        }
        group
    }

    fn remove_word(&mut self, id: u64, word: Option<u64>, w: &mut Window, cx: &mut Cx) {
        if let Some(e) = &mut self.ins.editor {
            e.groups.retain_mut(|g| {
                if g.id != id {
                    return true;
                }
                g.words
                    .retain(|v| word.is_some() && Some(v.entity_id().as_u64()) != word);
                !g.words.is_empty()
            });
            w.focus(&e.name.focus_handle(cx), cx);
            self.draft_changed(w, cx);
        }
    }

    fn attributes(&self, e: &Editor, cx: &Cx) -> Vec<Div> {
        let mut sections = vec![];
        for (field, en, zh) in [
            (Field::Status, "Status", "状态"),
            (Field::Method, "Method", "方法"),
            (Field::Protocol, "Protocol", "协议"),
            (Field::App, "App", "应用"),
            (Field::Source, "Source", "来源"),
            (Field::Device, "History", "历史设备"),
            (Field::Tag, "Tags · all", "标签 · 全部"),
        ] {
            let Some(choices) = self.ins.library.results.choices.get(&field) else {
                continue;
            };
            let mut values = h_flex().flex_wrap().gap_1().flex_1().min_w_0();
            let last = choices.len().saturating_sub(1) / 20;
            let page = e.pages.get(&field).copied().unwrap_or_default().min(last);
            for (value, label) in choices.iter().skip(page * 20).take(20) {
                let active = e.selected.get(&field).is_some_and(|v| v.contains(value));
                let text = if label == value {
                    field.label(value, self.locale())
                } else {
                    label.clone()
                };
                let value = value.clone();
                values = values.child(
                    Button::new(format!("filter-{field:?}-{value}"))
                        .small()
                        .ghost()
                        .px_2()
                        .max_w_full()
                        .accessibility_label(text.clone())
                        .tooltip(text.clone())
                        .toggled(active)
                        .when(active, |b| {
                            b.bg(cx.theme().accent)
                                .text_color(cx.theme().info)
                                .icon(icon(Glyph::Check))
                        })
                        .child(div().min_w_0().truncate().child(text))
                        .on_click(cx.listener(move |s, _, w, cx| {
                            if let Some(e) = &mut s.ins.editor {
                                let items = e.selected.entry(field).or_default();
                                if !items.remove(&value) {
                                    items.insert(value.clone());
                                }
                                if items.is_empty() {
                                    e.selected.remove(&field);
                                }
                                s.draft_changed(w, cx);
                            }
                        })),
                );
            }
            if choices.is_empty() {
                values = values.child("—");
            }
            if last > 0 {
                for (forward, glyph, caption) in [
                    (false, Glyph::ChevronLeft, self.t("Previous", "上一页")),
                    (true, Glyph::ChevronRight, self.t("Next", "下一页")),
                ] {
                    values = values.child(
                        icon_button(format!("page-{field:?}-{forward}"), glyph, caption)
                            .disabled(if forward { page == last } else { page == 0 })
                            .on_click(cx.listener(move |s, _, _, cx| {
                                if let Some(e) = &mut s.ins.editor {
                                    e.pages.insert(
                                        field,
                                        if forward {
                                            page + 1
                                        } else {
                                            page.saturating_sub(1)
                                        },
                                    );
                                    cx.notify();
                                }
                            })),
                    );
                }
            }
            sections.push(
                h_flex()
                    .flex_shrink_0()
                    .gap_2()
                    .pb_2()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .w_16()
                            .text_color(cx.theme().muted_foreground)
                            .child(self.t(en, zh)),
                    )
                    .child(values),
            );
        }
        sections
    }

    pub(super) fn preview_panel(&self, e: &Editor, count: &str, narrow: bool, cx: &Cx) -> Div {
        let results = &self.ins.library.results;
        let plan = e.plan(cx);
        let expression = plan.summary(self.locale());
        let keywords = plan
            .conditions
            .groups
            .iter()
            .flat_map(|g| g.words.iter())
            .chain(
                plan.conditions
                    .selected
                    .get(&Field::Tag)
                    .into_iter()
                    .flatten(),
            )
            .chain(std::iter::once(&plan.query))
            .map(|word| word.trim_matches(['*', '#', '^', '$']))
            .filter(|word| !word.is_empty())
            .collect::<Vec<_>>();
        let highlight = |value: String| {
            let mut spans = keywords
                .iter()
                .flat_map(|word| {
                    value
                        .match_indices(word)
                        .map(|(start, term)| start..start + term.len())
                })
                .collect::<Vec<_>>();
            spans.sort_by_key(|r| r.start);
            let mut end = 0;
            StyledText::new(value).with_highlights(spans.into_iter().filter_map(|range| {
                if range.start < end {
                    return None;
                }
                end = range.end;
                Some((
                    range,
                    HighlightStyle {
                        background_color: Some(cx.theme().warning.opacity(0.22)),
                        color: Some(cx.theme().foreground),
                        ..Default::default()
                    },
                ))
            }))
        };
        let mut rows = v_flex().flex_1().min_h_0().overflow_y_scrollbar();
        if count == "0" {
            rows = rows.child(div().p_4().child(self.t(
                "No matches. Adjust the filter or apply it to upcoming sessions.",
                "暂无匹配，可修改条件或应用到后续会话。",
            )));
        }
        for row in &results.rows {
            let status = row
                .status_code
                .map_or_else(|| "—".into(), |n| n.to_string());
            let path = row.path.as_ref().unwrap_or(&row.title).clone();
            let meta = format!(
                "{}   {}   {}",
                row.method.as_deref().unwrap_or_default(),
                row.host.as_deref().unwrap_or_default(),
                row.tags.join("  ")
            );
            rows = rows.child(
                v_flex()
                    .flex_shrink_0()
                    .px_4()
                    .py_2()
                    .gap_1()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                div()
                                    .w_10()
                                    .text_color(list::status_color(row.status_code, cx))
                                    .child(status),
                            )
                            .child(
                                div()
                                    .truncate()
                                    .min_w_0()
                                    .flex_1()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(highlight(path)),
                            )
                            .when_some(row.duration_ms, |v, ms| v.child(format!("{ms} ms"))),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(highlight(meta)),
                    ),
            );
        }
        v_flex()
            .when(narrow, |v| v.flex_1())
            .when(!narrow, |v| v.w(relative(0.45)))
            .min_h_0()
            .min_w_0()
            .border_l_1()
            .border_color(cx.theme().border)
            .bg(cx.theme().sidebar)
            .child(
                v_flex()
                    .p_4()
                    .gap_2()
                    .child(
                        h_flex()
                            .justify_between()
                            .child(self.t("Match preview", "匹配预览"))
                            .child(
                                div()
                                    .text_color(cx.theme().info)
                                    .child(format!("{count} / {}", self.ins.total)),
                            ),
                    )
                    .child(
                        div()
                            .id("preview-expression")
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(expression.clone())
                            .tooltip(move |w, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(expression.clone())
                                    .build(w, cx)
                            }),
                    ),
            )
            .child(rows)
    }
}
