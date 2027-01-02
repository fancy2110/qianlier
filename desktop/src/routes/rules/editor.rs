use super::*;
use gpui_kit::base::ElementExt as _;
use gpui_kit::component::toolbar::Toolbar;
use std::{cell::Cell, rc::Rc};

pub(super) struct Editor {
    original: Rule,
    new: bool,
    pub(super) name: Entity<InputState>,
    pattern: Entity<InputState>,
    method: Entity<InputState>,
    target: Entity<InputState>,
    enabled: bool,
    phase: BreakpointPhase,
    scroll: ScrollHandle,
    actions: Vec<ActionFields>,
    deleting: bool,
    keep_focus: FocusHandle,
}

pub(super) fn input(value: &str, w: &mut Window, cx: &mut Cx) -> Entity<InputState> {
    cx.new(|cx| InputState::new(w, cx).default_value(value.to_owned()))
}

pub(super) fn field(
    cx: &App,
    id: &'static str,
    label: &'static str,
    input: &Entity<InputState>,
    busy: bool,
) -> Div {
    labeled_field(label, field_input(cx, id, label, input, busy))
}

fn field_input(
    cx: &App,
    id: &'static str,
    label: &'static str,
    input: &Entity<InputState>,
    busy: bool,
) -> Input {
    crate::ui::field(input, 31., cx)
        .small()
        .id(id)
        .aria_label(label)
        .disabled(busy)
}

fn labeled_field(label: &'static str, control: impl IntoElement) -> Div {
    use gpui_kit::component::form::{field, v_form};
    div().flex_1().min_w_32().child(
        v_form()
            .small()
            .label_text_size(rems(0.75))
            .child(field().label(label).child(control)),
    )
}

impl Editor {
    pub(super) fn new(original: Rule, new: bool, w: &mut Window, cx: &mut Cx) -> Self {
        let row = original.row();
        Self {
            new,
            name: input(row.name(), w, cx),
            pattern: input(row.pattern(), w, cx),
            method: input(row.method().unwrap_or_default(), w, cx),
            target: input(row.target(), w, cx),
            enabled: row.enabled(),
            phase: match row {
                Row::Breakpoint(r) => r.phase,
                _ => BreakpointPhase::Request,
            },
            scroll: ScrollHandle::new(),
            actions: match row {
                Row::Rewrite(r) => r
                    .actions
                    .iter()
                    .map(|a| ActionFields::new(a, w, cx))
                    .collect(),
                _ => vec![],
            },
            original,
            deleting: false,
            keep_focus: cx.focus_handle().tab_stop(true),
        }
    }

    pub(super) fn change(&self, delete: bool, l: Locale, cx: &App) -> Job<Change> {
        let before = (!self.new).then(|| self.original.clone());
        if delete {
            return Ok(Change {
                before,
                after: None,
            });
        }
        let mut rule = self.original.clone();
        rule.set_enabled(self.enabled);
        let name = self.name.read(cx).value().trim().to_owned();
        let pattern = self.pattern.read(cx).value().trim().to_owned();
        let method = self.method.read(cx).value().trim().to_ascii_uppercase();
        let method = (!method.is_empty() && method != "*").then_some(method);
        let target = self.target.read(cx).value().trim().to_owned();
        match &mut rule {
            Rule::Breakpoint(r) => {
                r.name = name;
                r.url_pattern = pattern;
                r.method = method;
                r.phase = self.phase;
            }
            Rule::Rewrite(r) => {
                r.name = name;
                r.url_pattern = pattern;
                r.method = method;
                r.actions = self
                    .actions
                    .iter()
                    .map(|action| action.read(l, cx))
                    .collect::<Job<_>>()?;
            }
            Rule::Map(r) => {
                r.name = name;
                r.url_pattern = pattern;
                r.target = target;
            }
            Rule::Dns(r) => {
                r.name = name;
                r.host_pattern = pattern;
                r.target_ip = target;
            }
        }
        Ok(Change {
            before,
            after: Some(rule),
        })
    }

    pub(super) fn render(&self, s: &Workspace, busy: bool, w: &Window, cx: &mut Cx) -> AnyElement {
        let row = self.original.row();
        let kind = row.kind();
        let l = s.locale();
        let bp = kind == Kind::Breakpoint;
        let compact_edit = !self.new
            && w.viewport_size().width < w.rem_size() * 35.
            && (busy || matches!(kind, Kind::Local | Kind::Remote));
        let title = if self.deleting || compact_edit {
            kind.label(l)
        } else {
            match (kind, self.new) {
                (Kind::Breakpoint, true) => s.t("New breakpoint", "新增断点"),
                (Kind::Breakpoint, false) => s.t("Edit breakpoint", "编辑断点"),
                (Kind::Rewrite, true) => s.t("New rewrite", "新增重写规则"),
                (Kind::Rewrite, false) => s.t("Edit rewrite", "编辑重写规则"),
                (Kind::Local, true) => s.t("New local mapping", "新增本地映射"),
                (Kind::Local, false) => s.t("Edit local mapping", "编辑本地映射"),
                (Kind::Remote, true) => s.t("New remote mapping", "新增远程映射"),
                (Kind::Remote, false) => s.t("Edit remote mapping", "编辑远程映射"),
                (Kind::Dns, true) => s.t("New DNS rule", "新增 DNS 规则"),
                (Kind::Dns, false) => s.t("Edit DNS rule", "编辑 DNS 规则"),
            }
        };
        let mut bar =
            command_bar(w, cx).child(div().font_weight(FontWeight::SEMIBOLD).child(title));
        if self.deleting {
            return v_flex()
                .flex_1()
                .min_h_0()
                .capture_key_down(cx.listener(move |s, event: &KeyDownEvent, w, cx| {
                    if event.keystroke.key == "escape" && !w.has_active_dialog(cx) {
                        keep_rule(s, bp, w, cx);
                        cx.stop_propagation();
                    }
                }))
                .child(
                    div()
                        .id("delete-rule-details")
                        .max_h_24()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(
                            v_flex()
                                .gap_1()
                                .p_3()
                                .child(div().font_weight(FontWeight::SEMIBOLD).child(match l {
                                    Locale::En => format!("Delete “{}”?", row.name()),
                                    Locale::ZhCn => format!("删除「{}」？", row.name()),
                                }))
                                .child(
                                    caption(row.pattern().to_owned(), cx)
                                        .font_family(cx.theme().mono_font_family.clone()),
                                ),
                        ),
                )
                .child(
                    bar.child(div().flex_1())
                        .child(
                            button("keep-rule", s.t("Cancel", "取消"))
                                .track_focus(&self.keep_focus)
                                .disabled(busy)
                                .on_click(cx.listener(move |s, _, w, cx| keep_rule(s, bp, w, cx))),
                        )
                        .child(
                            Button::new("confirm-delete")
                                .small()
                                .danger()
                                .disabled(busy)
                                .label(s.t("Delete rule", "删除规则"))
                                .on_click(cx.listener(|s, _, w, cx| save(s, true, w, cx))),
                        ),
                )
                .into_any_element();
        }
        bar = bar
            .child(
                Checkbox::new("rule-enabled")
                    .checked(self.enabled)
                    .disabled(busy)
                    .label(s.t("Enabled", "启用"))
                    .on_change(
                        cx.listener(move |s, v: &bool, _, cx| {
                            modify(s, bp, cx, |e| e.enabled = *v)
                        }),
                    ),
            )
            .child(div().flex_1());
        if !self.new {
            let cancel = self.keep_focus.clone();
            bar = bar.child(
                button("delete-rule", s.t("Delete…", "删除…"))
                    .disabled(busy)
                    .on_click(cx.listener(move |s, _, w, cx| {
                        modify(s, bp, cx, |e| e.deleting = true);
                        w.focus(&cancel, cx);
                    })),
            );
        }
        bar = bar
            .child(
                button("cancel-rule", s.t("Cancel", "取消"))
                    .disabled(busy)
                    .on_click(cx.listener(move |s, _, w, cx| {
                        s.pages.rules.page_mut(bp).close_editor(true, w, cx);
                    })),
            )
            .child(
                Button::new("save-rule")
                    .small()
                    .primary()
                    .disabled(busy)
                    .label(if busy {
                        s.t("Saving…", "正在保存…")
                    } else {
                        s.t("Save", "保存")
                    })
                    .on_click(cx.listener(|s, _, w, cx| save(s, false, w, cx))),
            );
        let mut fields = v_flex()
            .w_full()
            .max_w(rems(46.))
            .when_some(s.pages.rules.page(bp).error.clone(), |v, error| {
                v.child(
                    div()
                        .id("rule-error")
                        .role(Role::Alert)
                        .text_xs()
                        .text_color(cx.theme().danger)
                        .child(error),
                )
            })
            .gap_3()
            .p_3()
            .when(kind == Kind::Rewrite, |v| {
                v.gap_2()
                    .when(w.viewport_size().height < w.rem_size() * 22., |v| v.pt_1())
            })
            .child(
                h_flex()
                    .gap_3()
                    .child(field(
                        cx,
                        "rule-name",
                        s.t("Name", "名称"),
                        &self.name,
                        busy,
                    ))
                    .when(bp || kind == Kind::Rewrite, |div| {
                        div.child(field(
                            cx,
                            "rule-method",
                            s.t("Method · blank for all", "方法 · 留空不限"),
                            &self.method,
                            busy,
                        ))
                    }),
            )
            .child(
                v_flex()
                    .gap_1()
                    .child(field(
                        cx,
                        "rule-pattern",
                        if kind == Kind::Dns {
                            s.t("Host pattern", "主机模式")
                        } else {
                            s.t("URL pattern", "网址模式")
                        },
                        &self.pattern,
                        busy,
                    ))
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(s.t(
                                "Substring, prefix*, *suffix or ^regular expression$",
                                "可用子串、前缀*、*后缀或 ^正则表达式$",
                            )),
                    ),
            );
        match kind {
            Kind::Breakpoint => {
                let mut phases = choices("breakpoint-phase", w).disabled(busy);
                for phase in [
                    BreakpointPhase::Request,
                    BreakpointPhase::Response,
                    BreakpointPhase::Both,
                ] {
                    phases =
                        phases.child(
                            crate::ui::segment(
                                Button::new(format!("phase-{phase:?}")).small(),
                                self.phase == phase,
                                cx,
                            )
                            .disabled(busy)
                            .label(phase_label(phase, l))
                            .on_click(cx.listener(
                                move |s, _, _, cx| modify(s, true, cx, |e| e.phase = phase),
                            )),
                        );
                }
                fields = fields
                    .on_prepaint(Workspace::protect_toolbar)
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap_2()
                            .child(s.t("Pause on", "暂停阶段"))
                            .child(phases),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(s.t(
                                "Requires global breakpoints. Unanswered hits abort after 60 s.",
                                "需启用全局断点。60 秒未处理将中止。",
                            )),
                    );
            }
            Kind::Rewrite => {
                let mut controls = Toolbar::new("rewrite-actions")
                    .p_0()
                    .min_h_0()
                    .w_full()
                    .gap_1()
                    .flex_wrap();
                for action in Action::ALL {
                    // Toolbar::child forces the ghost variant. Preserve the button frame.
                    controls = controls.content(
                        Button::new(format!("add-{action:?}"))
                            .small()
                            .compact()
                            .outline()
                            .disabled(busy)
                            .label(action.label(l))
                            .on_click(cx.listener(move |s, _, w, cx| {
                                let fields = ActionFields::blank(action, w, cx);
                                let focus = match action {
                                    Action::SetHeader
                                    | Action::RemoveHeader
                                    | Action::SetQuery
                                    | Action::RemoveQuery => fields.key.focus_handle(cx),
                                    Action::SetBody => fields.body.as_ref().map_or_else(
                                        || fields.value.focus_handle(cx),
                                        |body| body.focus_handle(cx),
                                    ),
                                    _ => fields.value.focus_handle(cx),
                                };
                                modify(s, false, cx, |e| {
                                    e.actions.push(fields);
                                    e.scroll.scroll_to_bottom();
                                });
                                w.focus(&focus, cx);
                            })),
                    );
                }
                fields = fields.child(
                    v_flex()
                        .gap_1()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(s.t("Add action", "添加动作")),
                        )
                        .child(controls)
                        .child(caption(
                            s.t(
                                "Request · URL, query   Response · status   Both · headers, body",
                                "请求 · 网址、查询参数　响应 · 状态码　两者 · 标头、正文",
                            ),
                            cx,
                        )),
                );
                for action in &self.actions {
                    fields = fields.child(action.render(l, busy, &self.scroll, cx));
                }
            }
            _ => {
                let label = match kind {
                    Kind::Local => s.t("Local file path", "本地文件路径"),
                    Kind::Remote => s.t("Target URL", "目标网址"),
                    _ => s.t("Target IP address", "目标 IP 地址"),
                };
                fields = fields.child(field(cx, "rule-target", label, &self.target, busy));
            }
        }
        v_flex()
            .flex_1()
            .min_h_0()
            .child(bar)
            .child(
                div()
                    .id(format!("form-{}", row.id()))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .vertical_scrollbar(&self.scroll)
                    .child(fields),
            )
            .into_any_element()
    }
}
fn keep_rule(s: &mut Workspace, bp: bool, w: &mut Window, cx: &mut Cx) {
    let page = s.pages.rules.page_mut(bp);
    if !page.saving
        && let Some(e) = page.editor.as_mut()
        && e.deleting
    {
        e.deleting = false;
        w.focus(&e.name.focus_handle(cx), cx);
        cx.notify();
    }
}
fn modify(s: &mut Workspace, bp: bool, cx: &mut Cx, f: impl FnOnce(&mut Editor)) {
    let page = s.pages.rules.page_mut(bp);
    if !page.saving
        && let Some(e) = page.editor.as_mut()
    {
        f(e);
        page.error = None;
        cx.notify();
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Action {
    SetHeader,
    RemoveHeader,
    SetUrl,
    SetBody,
    SetStatus,
    SetQuery,
    RemoveQuery,
}
impl Action {
    const ALL: [Self; 7] = [
        Self::SetHeader,
        Self::RemoveHeader,
        Self::SetUrl,
        Self::SetBody,
        Self::SetStatus,
        Self::SetQuery,
        Self::RemoveQuery,
    ];
    fn label(self, l: Locale) -> &'static str {
        match self {
            Self::SetHeader => l.text("Set header", "设置标头"),
            Self::RemoveHeader => l.text("Remove header", "移除标头"),
            Self::SetUrl => l.text("Set URL", "设置网址"),
            Self::SetBody => l.text("Set body", "设置正文"),
            Self::SetStatus => l.text("Set status", "设置状态码"),
            Self::SetQuery => l.text("Set query", "设置参数"),
            Self::RemoveQuery => l.text("Remove query", "移除参数"),
        }
    }
}

struct ActionFields {
    kind: Action,
    key: Entity<InputState>,
    value: Entity<InputState>,
    value_focused: Rc<Cell<bool>>,
    body: Option<Entity<TextareaState>>,
}

impl ActionFields {
    fn new(action: &RewriteAction, w: &mut Window, cx: &mut Cx) -> Self {
        use RewriteAction::*;
        let (kind, key, value) = match action {
            SetHeader { name, value } => (Action::SetHeader, name.as_str(), value.as_str()),
            RemoveHeader { name } => (Action::RemoveHeader, name.as_str(), ""),
            SetUrl { url } => (Action::SetUrl, "", url.as_str()),
            SetBody { body } => (Action::SetBody, "", body.as_str()),
            SetStatus { code } => {
                return Self::fields(Action::SetStatus, "", &code.to_string(), w, cx);
            }
            SetQuery { key, value } => (Action::SetQuery, key.as_str(), value.as_str()),
            RemoveQuery { key } => (Action::RemoveQuery, key.as_str(), ""),
        };
        Self::fields(kind, key, value, w, cx)
    }
    fn blank(kind: Action, w: &mut Window, cx: &mut Cx) -> Self {
        Self::fields(kind, "", "", w, cx)
    }
    fn fields(kind: Action, key: &str, value: &str, w: &mut Window, cx: &mut Cx) -> Self {
        let body = (kind == Action::SetBody)
            .then(|| cx.new(|cx| TextareaState::new(w, cx).default_value(value.to_owned())));
        Self {
            kind,
            key: input(key, w, cx),
            value: input(if body.is_some() { "" } else { value }, w, cx),
            value_focused: Rc::default(),
            body,
        }
    }
    fn read(&self, l: Locale, cx: &App) -> Job<RewriteAction> {
        let key = self.key.read(cx).value().trim().to_owned();
        let value = self.value.read(cx).value().to_string();
        Ok(match self.kind {
            Action::SetHeader => RewriteAction::SetHeader { name: key, value },
            Action::RemoveHeader => RewriteAction::RemoveHeader { name: key },
            Action::SetUrl => RewriteAction::SetUrl {
                url: value.trim().into(),
            },
            Action::SetBody => RewriteAction::SetBody {
                body: self
                    .body
                    .as_ref()
                    .ok_or("Missing body field")?
                    .read(cx)
                    .value()
                    .to_string(),
            },
            Action::SetStatus => RewriteAction::SetStatus {
                code: value.trim().parse().map_err(|_| {
                    l.text("Use a status from 100 to 599.", "状态码范围为 100 至 599。")
                })?,
            },
            Action::SetQuery => RewriteAction::SetQuery { key, value },
            Action::RemoveQuery => RewriteAction::RemoveQuery { key },
        })
    }
    fn value_field(&self, l: Locale, busy: bool, scroll: &ScrollHandle, cx: &App) -> Div {
        let label = l.text("Value", "值");
        let input = field_input(cx, "action-value", label, &self.value, busy);
        let focus = self.value.focus_handle(cx);
        let was_focused = self.value_focused.clone();
        let scroll = scroll.clone();
        let control = div()
            .w_full()
            .child(input)
            .on_children_prepainted(move |children, w, cx| {
                let focused = focus.is_focused(w);
                // Adding an action already scrolls to the bottom. Only reveal on a
                // new keyboard focus, leaving typing and subsequent wheel scrolls alone.
                if !was_focused.replace(focused)
                    && focused
                    && focus.is_rendered(w)
                    && w.last_input_was_keyboard()
                    && let [input] = children.as_slice()
                {
                    reveal_value(*input, &scroll, w, cx);
                }
            });
        labeled_field(label, control)
    }

    fn render(
        &self,
        l: Locale,
        busy: bool,
        scroll: &ScrollHandle,
        cx: &mut Cx,
    ) -> impl IntoElement {
        let id = self.key.entity_id();
        let mut row = h_flex().items_end().flex_wrap().gap_2();
        if matches!(
            self.kind,
            Action::SetHeader | Action::RemoveHeader | Action::SetQuery | Action::RemoveQuery
        ) {
            row = row.child(field(
                cx,
                "action-key",
                l.text("Name", "名称"),
                &self.key,
                busy,
            ));
        }
        if let Some(body) = &self.body {
            row = row.child(
                div().flex_1().min_w_0().child(
                    Textarea::new(body)
                        .bg(cx.theme().background)
                        .border_color(cx.theme().input)
                        .font_family(cx.theme().mono_font_family.clone())
                        .disabled(busy)
                        .aria_label(self.kind.label(l))
                        .h(rems(6.)),
                ),
            );
        } else if !matches!(self.kind, Action::RemoveHeader | Action::RemoveQuery) {
            row = row.child(self.value_field(l, busy, scroll, cx));
        }
        section(cx)
            .id(("rewrite-action", id))
            .child(
                h_flex().justify_between().child(self.kind.label(l)).child(
                    button("remove-action", l.text("Remove action", "删除动作"))
                        .disabled(busy)
                        .on_click(cx.listener(move |s, _, _, cx| {
                            modify(s, false, cx, |e| {
                                e.actions.retain(|a| a.key.entity_id() != id)
                            })
                        })),
                ),
            )
            .child(row)
    }
}

fn reveal_value(input: Bounds<Pixels>, scroll: &ScrollHandle, w: &mut Window, cx: &App) {
    // Kit 1.1 reveals the input box on Tab, excluding its external FOCUS_RING_WIDTH.
    let target = if cx.theme().focus_ring {
        input.dilate(px(3.))
    } else {
        input
    };
    // The workspace clips the route above the fixed service footer.
    let viewport = scroll
        .bounds()
        .intersect(&w.content_mask().bounds)
        .intersect(&w.fully_visible_bounds());
    if viewport.size.height < target.size.height {
        return;
    }
    let delta = if target.top() < viewport.top() {
        viewport.top() - target.top()
    } else if target.bottom() > viewport.bottom() {
        viewport.bottom() - target.bottom()
    } else {
        return;
    };
    let offset = scroll.offset();
    let next = (offset.y + delta).clamp(-scroll.max_offset().y, px(0.));
    if next != offset.y {
        scroll.set_offset(point(offset.x, next));
        w.request_animation_frame();
    }
}
