use super::*;
use plans::{Group, Plan};
use ui::{Glyph, icon_button, unit};

struct Inputs {
    id: u64,
    any: bool,
    words: Vec<Entity<InputState>>,
}

pub(in crate::inspector) struct Editor {
    id: u64,
    name: Entity<InputState>,
    extra: Option<Entity<InputState>>,
    groups: Vec<Inputs>,
    any: bool,
    selected: Selection,
    attributes: bool,
    preview: bool,
    error: Option<String>,
    target: FocusHandle,
    scroll: ScrollHandle,
    pages: BTreeMap<Field, usize>,
}

fn input(value: String, w: &mut Window, cx: &mut Cx) -> Entity<InputState> {
    let field = cx.new(|cx| InputState::new(w, cx).default_value(value));
    cx.subscribe_in(&field, w, |s, _, event, w, cx| {
        if matches!(event, InputEvent::Change) && s.ins.editor.is_some() {
            s.draft_changed(w, cx);
        }
    })
    .detach();
    field
}

impl Inputs {
    fn new(group: Group, w: &mut Window, cx: &mut Cx) -> Self {
        let words = group
            .words
            .into_iter()
            .map(|word| input(word, w, cx))
            .collect::<Vec<_>>();
        Self {
            id: words.first().map_or(0, |v| v.entity_id().as_u64()),
            any: group.any,
            words,
        }
    }
}

impl Editor {
    pub(super) fn plan(&self, cx: &App) -> Plan {
        let groups = self
            .groups
            .iter()
            .map(|g| Group {
                any: g.any,
                words: g
                    .words
                    .iter()
                    .map(|word| word.read(cx).value().trim().to_owned())
                    .collect(),
            })
            .collect();
        Plan {
            id: self.id,
            name: self.name.read(cx).value().trim().into(),
            query: self
                .extra
                .as_ref()
                .map(|q| q.read(cx).value().to_string())
                .unwrap_or_default(),
            conditions: Conditions {
                selected: self.selected.clone(),
                groups,
                any: self.any,
            },
        }
    }

    fn validate(
        &self,
        plan: &Plan,
        library: &Library,
        save: bool,
        locale: Locale,
        cx: &App,
    ) -> Result<(), (&'static str, FocusHandle)> {
        let name = self.name.focus_handle(cx);
        if save {
            if plan.name.is_empty() {
                return Err((locale.text("Enter a name.", "请输入方案名称。"), name));
            }
            if library.duplicate(plan) {
                return Err((
                    locale.text("Name already in use.", "方案名称已存在。"),
                    name,
                ));
            }
            if plan.id == 0 && library.full() {
                return Err((
                    locale.text(
                        "Remove a saved filter first (100 maximum).",
                        "最多保存 100 个方案，请先移除一个。",
                    ),
                    name,
                ));
            }
        }
        if plan.conditions.empty() && plan.query.trim().is_empty() {
            return Err((
                locale.text("Add a keyword or attribute.", "请添加关键词或属性。"),
                name,
            ));
        }
        for (group, fields) in plan.conditions.groups.iter().zip(&self.groups) {
            let mut seen = HashSet::new();
            for (word, field) in group.words.iter().zip(&fields.words) {
                if word.is_empty() {
                    return Err((
                        locale.text("Enter a keyword.", "请输入关键词。"),
                        field.focus_handle(cx),
                    ));
                }
                if !seen.insert(word.to_lowercase()) {
                    return Err((
                        locale.text("Duplicate keyword in group.", "同组关键词重复。"),
                        field.focus_handle(cx),
                    ));
                }
            }
        }
        Ok(())
    }
}

impl Workspace {
    pub(super) fn open_editor(
        &mut self,
        id: Option<u64>,
        advanced: bool,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        let history = self.ins.devices.open;
        let target = if history {
            self.menu_focus.device.clone()
        } else if self.ins.filters.open {
            self.menu_focus.filter.clone()
        } else {
            self.query.focus_handle(cx)
        };
        let from_quick = self.ins.filters.open;
        self.dismiss_pickers();
        let mut draft = id
            .and_then(|id| self.ins.library.find(id))
            .cloned()
            .unwrap_or_else(|| self.current_plan(cx));
        if advanced {
            draft.query = self.query.read(cx).value().to_string();
        }
        if draft.conditions.groups.is_empty()
            && (!draft.query.is_empty() || (!advanced && draft.conditions.selected.is_empty()))
        {
            draft.conditions.groups.push(Group {
                any: true,
                words: vec![std::mem::take(&mut draft.query)],
            });
        }
        let attributes = advanced
            && id.is_none()
            && (history || from_quick || draft.conditions.groups.is_empty());
        let name = input(draft.name, w, cx);
        let focus = name.focus_handle(cx);
        self.ins.editor = Some(Editor {
            id: draft.id,
            name,
            extra: (!draft.query.is_empty()).then(|| input(draft.query, w, cx)),
            groups: draft
                .conditions
                .groups
                .into_iter()
                .map(|g| Inputs::new(g, w, cx))
                .collect(),
            any: draft.conditions.any,
            selected: draft.conditions.selected,
            attributes,
            preview: false,
            error: None,
            target,
            scroll: ScrollHandle::new(),
            pages: Default::default(),
        });
        self.ins.library.results = Default::default();
        self.draft_changed(w, cx);
        w.focus(&focus, cx);
        cx.on_next_frame(w, move |s, w, cx| {
            if s.ins
                .editor
                .as_ref()
                .is_some_and(|e| e.name.focus_handle(cx) == focus)
            {
                w.focus(&focus, cx);
            }
        });
    }

    fn draft_changed(&mut self, w: &Window, cx: &mut Cx) {
        if let Some(e) = &mut self.ins.editor {
            e.error = None;
        }
        self.ins.library.results.counts.clear();
        self.ins.library.results.rows.clear();
        self.refresh(w, cx);
        cx.notify();
    }

    fn close_editor(&mut self, w: &mut Window, cx: &mut Cx) {
        if let Some(editor) = self.ins.editor.take() {
            w.focus(&editor.target, cx);
            self.ins.library.results = Default::default();
            self.refresh(w, cx);
            cx.notify();
        }
    }

    fn submit_editor(&mut self, save: bool, w: &mut Window, cx: &mut Cx) {
        let locale = self.locale();
        let Some(editor) = &mut self.ins.editor else {
            return;
        };
        let mut plan = editor.plan(cx);
        if let Err((message, field)) = editor.validate(&plan, &self.ins.library, save, locale, cx) {
            editor.error = Some(message.into());
            editor.preview = false;
            if field != editor.name.focus_handle(cx) {
                editor.attributes = false;
                if let Some(ix) = editor
                    .groups
                    .iter()
                    .position(|g| g.words.iter().any(|v| v.focus_handle(cx) == field))
                {
                    editor
                        .scroll
                        .scroll_to_item(1 + ix * 2 + usize::from(editor.extra.is_some()));
                }
            }
            w.focus(&field, cx);
            cx.notify();
            return;
        }
        if save {
            // A bounded, synchronous atomic replacement commits both the plan and MRU.
            if self.ins.library.remember(&mut plan).is_err() {
                self.alert(
                    locale.text(
                        "Couldn’t save the filter. Retry or apply once.",
                        "保存方案失败，请重试或临时应用。",
                    ),
                    w,
                    cx,
                );
                return;
            }
        } else {
            plan.id = 0;
        }
        w.focus(&editor.target, cx);
        self.ins.editor = None;
        self.ins.library.results = Default::default();
        self.apply_plan(plan, w, cx);
    }

    pub fn inspector_modal(&self) -> bool {
        self.ins.editor.is_some() || self.ins.confirm_clear.is_some() || self.replaying()
    }

    pub fn modal_command(&mut self, command: DesktopCommand, w: &mut Window, cx: &mut Cx) {
        if self.replaying() {
            if !composing(w, cx) && command == DesktopCommand::Start {
                self.replay_shortcut(w, cx);
            }
            return;
        }
        if self.ins.editor.is_none() || composing(w, cx) {
            return;
        }
        match command {
            DesktopCommand::ExportHar => self.submit_editor(true, w, cx),
            DesktopCommand::Start => self.submit_editor(false, w, cx),
            _ => {}
        }
    }

    pub(crate) fn inspector_keys(w: &Window, cx: &mut Cx) -> Subscription {
        let window = w.window_handle();
        let owner = cx.weak_entity();
        cx.intercept_keystrokes(move |event, w, cx| {
            if w.window_handle() != window {
                return;
            }
            let key = event.keystroke.key.as_str();
            let modifiers = event.keystroke.modifiers;
            let command = modifiers == Modifiers::secondary_key(cx);
            let plain = !modifiers.modified();
            if !(command && matches!(key, "s" | "enter"))
                && !(plain
                    && matches!(
                        key,
                        "enter" | "escape" | "up" | "down" | "home" | "end" | "tab"
                    ))
            {
                return;
            }
            let Some(owner) = owner.upgrade() else {
                return;
            };
            owner.update(cx, |s, cx| {
                if s.inspector_modal() {
                    if command {
                        cx.stop_propagation();
                        w.prevent_default();
                        s.modal_command(
                            if key == "s" {
                                DesktopCommand::ExportHar
                            } else {
                                DesktopCommand::Start
                            },
                            w,
                            cx,
                        );
                    } else if !composing(w, cx) {
                        if key == "escape" {
                            cx.stop_propagation();
                            if s.replaying() {
                                s.replay_escape(w, cx);
                            } else if s.ins.editor.is_some() {
                                s.close_editor(w, cx);
                            } else {
                                s.finish_clear(false, w, cx);
                            }
                        } else if key == "enter"
                            && let Some(editor) = &s.ins.editor
                            && let Some(g) = editor
                                .groups
                                .iter()
                                .find(|g| g.words.iter().any(|v| v.focus_handle(cx).is_focused(w)))
                        {
                            cx.stop_propagation();
                            s.add_word(Some(g.id), w, cx);
                        }
                    }
                } else if plain
                    && s.route == Route::Proxy
                    && !w.has_active_dialog(cx)
                    && (s.service_key(key, w, cx) || s.query_key(key, w, cx))
                {
                    cx.stop_propagation();
                    w.prevent_default();
                }
            });
        })
    }

    fn add_word(&mut self, id: Option<u64>, w: &mut Window, cx: &mut Cx) {
        let Some(e) = &mut self.ins.editor else {
            return;
        };
        let field = input(String::new(), w, cx);
        let focus = field.focus_handle(cx);
        if let Some(group) = e.groups.iter_mut().find(|g| Some(g.id) == id) {
            group.words.push(field);
        } else {
            e.groups.push(Inputs {
                id: field.entity_id().as_u64(),
                any: true,
                words: vec![field],
            });
        }
        w.focus(&focus, cx);
        e.scroll.scroll_to_bottom();
        self.draft_changed(w, cx);
    }

    pub(crate) fn inspector_dialog(&self, w: &Window, cx: &mut Cx) -> Option<AnyElement> {
        let shade = cx.theme().overlay;
        let backdrop = || div().size_full().bg(shade);
        if let Some(confirmation) = &self.ins.confirm_clear {
            let title = self.t("Clear all sessions and packets?", "清空所有会话和数据包？");
            let body = self.t(
                "This includes hidden and starred sessions, notes and tags in shared storage. This cannot be undone. Capture continues. Changes require a new confirmation.",
                "筛选隐藏的记录、收藏会话、备注和标签也将从共享库清空。此操作无法撤销。采集将继续，记录变化后需重新确认。",
            );
            let count = confirmation.scope.record_count();
            let generation = confirmation.scope.generation();
            let scope = self
                .locale()
                .text(
                    &format!("{count} records · Generation {generation}"),
                    &format!("{count} 条记录 · 第 {generation} 代"),
                )
                .to_owned();
            let warning = if confirmation.scope.recovery_pending() {
                self.t(
                    " Previous private copies will be kept separately. Secure them from their original notifications before quitting.",
                    " 旧私密副本将单独保留，请在退出前从原通知定位并保全。",
                )
            } else {
                ""
            };
            let body = format!("{scope}\n{body}{warning}");
            let card = v_flex()
                .gap_3()
                .w(unit(420.))
                .max_w_full()
                .p_4()
                .rounded(cx.theme().radius_lg)
                .shadow_lg()
                .bg(cx.theme().background)
                .occlude()
                .key_context("ClearTraffic")
                .child(
                    div()
                        .text_base()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(title),
                )
                .child(
                    div()
                        .text_size(unit(13.))
                        .line_height(unit(20.))
                        .child(body.clone()),
                )
                .child(
                    h_flex()
                        .gap_2()
                        .justify_end()
                        .child(
                            Button::new("cancel-clear")
                                .label(self.t("Cancel", "取消"))
                                .when(self.menu_focus.cancel.is_focused(w), |b| {
                                    b.border_color(cx.theme().ring).border_2()
                                })
                                .track_focus(&self.menu_focus.cancel)
                                .on_click(cx.listener(|s, _, w, cx| s.finish_clear(false, w, cx))),
                        )
                        .child(
                            Button::new("confirm-clear")
                                .danger()
                                .label(self.t("Clear all", "全部清空"))
                                .on_click(cx.listener(|s, _, w, cx| s.finish_clear(true, w, cx))),
                        ),
                );
            return Some(
                gpui_kit::base::AlertDialog::new(cx)
                    .focus_handle(self.menu_focus.dialog.clone())
                    .accessibility_label(title)
                    .accessibility_description(body)
                    .backdrop(backdrop())
                    .popup(card)
                    .on_close(cx.listener(|s, _, w, cx| s.finish_clear(false, w, cx)))
                    .into_any_element(),
            );
        }
        let e = self.ins.editor.as_ref()?;
        let title = if e.id == 0 {
            self.t("New filter", "新建筛选方案")
        } else {
            self.t("Edit filter", "编辑筛选方案")
        };
        let rem = w.rem_size();
        let size = w.viewport_size();
        let narrow = size.width <= rem * 47.5 || size.height <= rem * 24.;
        let preview = narrow && e.preview;
        let count = self
            .ins
            .library
            .results
            .counts
            .get(&e.id)
            .map_or_else(|| "…".into(), usize::to_string);
        let head = h_flex()
            .px_3()
            .h(if narrow { unit(38.) } else { unit(48.) })
            .flex_shrink_0()
            .justify_between()
            .border_b_1()
            .border_color(cx.theme().border)
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .when(narrow, |h| {
                h.child(
                    Button::new("toggle-preview")
                        .small()
                        .label(if preview {
                            self.t("Back to edit", "返回编辑").to_owned()
                        } else {
                            format!("{} {count}", self.t("Preview", "预览"))
                        })
                        .on_click(cx.listener(|s, _, _, cx| {
                            if let Some(e) = &mut s.ins.editor {
                                e.preview = !e.preview;
                                cx.notify();
                            }
                        })),
                )
            });
        let mut content = h_flex().items_stretch().min_h_0().flex_1();
        if !preview {
            content = content.child(self.edit_form(e, narrow, cx));
        }
        if preview || !narrow {
            content = content.child(self.preview_panel(e, &count, narrow, cx));
        }
        let save = if e.id == 0 {
            self.t("Save & apply", "保存并应用")
        } else {
            self.t("Update & apply", "更新并应用")
        };
        let actions = h_flex()
            .flex_shrink_0()
            .gap_2()
            .px_3()
            .py_2()
            .border_t_1()
            .border_color(cx.theme().border)
            .child(
                Button::new("cancel-plan")
                    .ghost()
                    .label(self.t("Cancel", "取消"))
                    .on_click(cx.listener(|s, _, w, cx| s.close_editor(w, cx))),
            )
            .child(div().flex_1())
            .child(
                Button::new("apply-once")
                    .label(self.t("Apply once", "临时应用"))
                    .tooltip("⌘↩")
                    .on_click(cx.listener(|s, _, w, cx| s.submit_editor(false, w, cx))),
            )
            .child(
                Button::new("save-plan")
                    .primary()
                    .label(save)
                    .tooltip("⌘S")
                    .on_click(cx.listener(|s, _, w, cx| s.submit_editor(true, w, cx))),
            );
        let card = v_flex()
            .key_context("FilterEditor")
            .occlude()
            .overflow_hidden()
            .bg(cx.theme().background)
            .text_size(unit(13.))
            .line_height(unit(19.))
            .when(narrow, |v| v.size_full())
            .when(!narrow, |v| {
                v.w((size.width - rem * 2.).min(rem * 58.))
                    .h((size.height - rem * 2.).min(rem * 38.))
                    .rounded(cx.theme().radius_lg)
                    .shadow_lg()
            })
            .child(head)
            .child(content)
            .when_some(e.error.clone(), |v, message| {
                v.child(div().px_3().text_color(cx.theme().danger).child(message))
            })
            .child(actions);
        Some(
            gpui_kit::base::Dialog::new(cx)
                .focus_handle(self.menu_focus.dialog.clone())
                .accessibility_label(title)
                .backdrop(backdrop())
                .popup(card)
                .close_on_backdrop_press(false)
                .on_ok(|_, _, _| false)
                .on_close(cx.listener(|s, _, w, cx| s.close_editor(w, cx)))
                .into_any_element(),
        )
    }
}

fn composing(w: &mut Window, cx: &mut App) -> bool {
    use gpui_kit::component::input::AnyInputState;
    match w.focused_input(cx) {
        Some(AnyInputState::Input(field)) => field.read(cx).is_composing(),
        Some(AnyInputState::Textarea(field)) => field.read(cx).is_composing(),
        Some(AnyInputState::Editor(field)) => field.read(cx).is_composing(),
        Some(AnyInputState::Otp(_)) | None => false,
    }
}

mod form;
