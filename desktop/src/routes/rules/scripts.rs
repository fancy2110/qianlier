use super::*;

// Legacy examples remain inert. They use a different API.
struct Example {
    id: &'static str,
    name: (&'static str, &'static str),
    phase: BreakpointPhase,
    scope: &'static str,
    code: &'static str,
    logs: &'static str,
}
const EXAMPLES: [Example; 3] = [
    Example {
        id: "auth",
        name: ("Inject auth header", "注入鉴权头"),
        phase: BreakpointPhase::Request,
        scope: "GET, POST   https://api.example.dev/*",
        code: r#"ctx.setHeader("Authorization", "Bearer " + secrets.token);
ctx.log("auth header attached");"#,
        logs: "14:08:41  auth header attached → api.example.dev/v1/me\n14:07:58  auth header attached → api.example.dev/v1/orders",
    },
    Example {
        id: "graphql",
        name: ("Mask GraphQL errors", "GraphQL 错误脱敏"),
        phase: BreakpointPhase::Response,
        scope: "POST   https://api.linear.app/graphql",
        code: r#"const body = ctx.response.json();
if (body.errors) {
  body.errors = body.errors.map(e => ({ message: "redacted" }));
  ctx.setBody(body);
}"#,
        logs: "14:08:39  no errors field, skipped",
    },
    Example {
        id: "pricing",
        name: ("Mock pricing endpoint", "定价接口 Mock"),
        phase: BreakpointPhase::Request,
        scope: "GET   https://api.example.dev/pricing",
        code: r#"ctx.mock(200, { plan: "pro", price: 0, seats: 999 });"#,
        logs: "",
    },
];

#[derive(Default)]
pub(super) struct Library {
    examples: bool,
    filter: Option<Entity<InputState>>,
    pub(super) editor: Option<Draft>,
    selected: usize,
    pub(super) code: Option<Entity<TextareaState>>,
}
impl Library {
    pub(super) fn enter(&mut self, w: &mut Window, cx: &mut Cx) {
        self.filter.get_or_insert_with(|| {
            let filter = input("", w, cx);
            cx.subscribe(&filter, |_, _, e, cx| {
                if matches!(e, InputEvent::Change) {
                    cx.notify()
                }
            })
            .detach();
            filter
        });
        self.code.get_or_insert_with(|| {
            cx.new(|cx| TextareaState::new(w, cx).default_value(EXAMPLES[self.selected].code))
        });
    }
    fn legacy(&self, s: &Workspace, w: &Window, cx: &mut Cx) -> AnyElement {
        let mut tabs = choices("examples", w);
        let narrow = w.viewport_size().width < w.rem_size() * 35.;
        for (ix, example) in EXAMPLES.iter().enumerate() {
            let label = s.t(example.name.0, example.name.1);
            tabs = tabs.child(
                crate::ui::segment(Button::new(example.id), self.selected == ix, cx)
                    .label(if narrow {
                        match example.id {
                            "auth" => s.t("Auth header", "鉴权头"),
                            "graphql" => s.t("GraphQL errors", "GraphQL 脱敏"),
                            _ => s.t("Mock pricing", "定价 Mock"),
                        }
                    } else {
                        label
                    })
                    .accessibility_label(label)
                    .when(narrow, |b| b.tooltip(label))
                    .on_click(cx.listener(move |s, _, w, cx| {
                        let examples = &mut s.pages.rules.scripts;
                        examples.selected = ix;
                        examples.code = None;
                        examples.enter(w, cx);
                        cx.notify();
                    })),
            );
        }
        let example = &EXAMPLES[self.selected];
        let label = s.t("Example code", "示例代码");
        v_flex()
            .size_full()
            .min_h_0()
            .child(command_bar(w, cx).child(tabs))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .id(("scripts-content", self.selected))
                    .child(
                        v_flex()
                            .gap_2()
                            .p_3()
                            .max_w(rems(56.))
                            .child(
                                h_flex()
                                    .gap_2()
                                    .flex_wrap()
                                    .child(
                                        div()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(phase_label(example.phase, s.locale())),
                                    )
                                    .child(
                                        div()
                                            .font_family(cx.theme().mono_font_family.clone())
                                            .child(example.scope),
                                    ),
                            )
                            .child(caption(
                                s.t(
                                    "Read-only example · Cannot save or run",
                                    "只读示例 · 不可保存或执行",
                                ),
                                cx,
                            ))
                            .when_some(self.code.as_ref(), |pane, code| {
                                pane.child(
                                    Textarea::new(code)
                                        .bg(cx.theme().background)
                                        .border_color(cx.theme().input)
                                        .small()
                                        .font_family(cx.theme().mono_font_family.clone())
                                        .readonly(true)
                                        .aria_label(label)
                                        .h(rems(if example.code.lines().count() > 2 {
                                            9.
                                        } else {
                                            5.
                                        })),
                                )
                            })
                            .child(
                                section(cx).child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(s.t("Example log", "示例日志")),
                                ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .when(!example.logs.is_empty(), |v| {
                                        v.font_family(cx.theme().mono_font_family.clone())
                                    })
                                    .text_color(cx.theme().muted_foreground)
                                    .child(if example.logs.is_empty() {
                                        s.t("No example entries", "暂无示例日志")
                                    } else {
                                        example.logs
                                    }),
                            ),
                    ),
            )
            .into_any_element()
    }
}

use super::editor::{field, input};
use proxy::request_script::{Failure, RequestScript};

const STARTER: &str = r#"request.query.set("page", "2");
request.headers.set("X-Debug", "local");"#;
const REFERENCE: &str = r#"request.method = "POST";
request.path = "/v2/users";
request.query.append("tag", "new");
request.headers.delete("If-None-Match");
request.cookies.set("view", "compact");
request.json = { ...request.json, page: 2 };
request.form = [["tag","a"], ["tag","b"]];
request.bytes = [0, 255];"#;

fn problem(l: Locale, error: Failure) -> String {
    let (en, zh) = match error {
        Failure::Scope => (
            "Use an absolute URL and path. Only a final * is allowed. Omit the query.",
            "请填写含路径的完整网址，不含查询参数，仅末尾可用 *。",
        ),
        Failure::Destination => (
            "Check the destination origin. No path, credentials or HTTPS downgrade.",
            "请检查目标源。不可附加路径、传递凭据或降级 HTTPS。",
        ),
        Failure::Permission => (
            "Review access to credentials and query keys.",
            "请检查凭据权限与查询参数名。",
        ),
        Failure::Method => ("Check the HTTP method.", "请检查 HTTP 方法。"),
        Failure::Headers => (
            "Check headers. Host, encoding and framing are managed by the proxy.",
            "请检查请求头。主机、编码和长度由代理管理。",
        ),
        Failure::Limit => (
            "Check the name, source (16 KiB), headers and body limits.",
            "请检查名称、源码（16 KiB）、请求头和正文大小。",
        ),
        Failure::Line(n) => {
            return l
                .text(
                    &format!("Line {n} failed. Check the operation and access permissions."),
                    &format!("第 {n} 行执行失败，请检查操作与权限。"),
                )
                .into();
        }
        Failure::Syntax => ("Check the JavaScript syntax.", "请检查 JavaScript 语法。"),
        Failure::Async => ("Use synchronous JavaScript.", "请使用同步 JavaScript。"),
        Failure::Timeout => ("Script exceeded 100 ms.", "脚本运行超过 100 毫秒。"),
        Failure::Busy => (
            "All script workers are busy. Try again.",
            "脚本执行器繁忙，请重试。",
        ),
        _ => (
            "Check the script, body access and output types.",
            "请检查脚本、正文权限和输出类型。",
        ),
    };
    format!("{error:?} · {}", l.text(en, zh))
}

#[derive(Clone, Copy, PartialEq)]
enum Confirmation {
    Save,
    Delete,
}

#[derive(Clone, Copy, PartialEq)]
enum PanelMode {
    Diff,
    Raw,
    Api,
}

pub(super) struct Draft {
    original: Option<RequestScript>,
    template: RequestScript,
    name: Entity<InputState>,
    pattern: Entity<InputState>,
    method: Entity<InputState>,
    destination: Entity<InputState>,
    source: Entity<TextareaState>,
    reference: Entity<TextareaState>,
    panel: PanelMode,
    show_preview: bool,
    cancel: FocusHandle,
    save: FocusHandle,
    delete: FocusHandle,
    previewed: Option<RequestScript>,
    pub(super) preview: Option<Entity<TextareaState>>,
    busy: bool,
    confirmation: Option<Confirmation>,
    error: Option<String>,
}

impl Draft {
    fn open(s: &mut Workspace, original: Option<RequestScript>, w: &mut Window, cx: &mut Cx) {
        let template = original.clone().unwrap_or_else(|| RequestScript {
            name: s.t("Debug request", "调试请求").into(),
            url_pattern: "http://api.example.com/v1/*".into(),
            source: STARTER.into(),
            ..Default::default()
        });
        let name = input(&template.name, w, cx);
        w.focus(&name.focus_handle(cx), cx);
        let draft = Self {
            original,
            name,
            pattern: input(&template.url_pattern, w, cx),
            method: input(&template.method, w, cx),
            destination: input(&template.destination, w, cx),
            source: cx.new(|cx| TextareaState::new(w, cx).default_value(template.source.clone())),
            template,
            reference: cx.new(|cx| TextareaState::new(w, cx).default_value(REFERENCE)),
            panel: PanelMode::Diff,
            show_preview: false,
            cancel: cx.focus_handle().tab_stop(true),
            save: cx.focus_handle().tab_stop(true),
            delete: cx.focus_handle().tab_stop(true),
            previewed: None,
            preview: None,
            busy: false,
            confirmation: None,
            error: None,
        };
        for field in [
            &draft.name,
            &draft.pattern,
            &draft.method,
            &draft.destination,
        ] {
            cx.subscribe(field, |_, _, e, cx| {
                if matches!(e, InputEvent::Change) {
                    cx.notify()
                }
            })
            .detach();
        }
        cx.subscribe(&draft.source, |_, _, e, cx| {
            if matches!(e, InputEvent::Change) {
                cx.notify()
            }
        })
        .detach();
        s.pages.rules.scripts.editor = Some(draft);
        cx.notify();
    }

    fn snapshot(&self, cx: &App) -> RequestScript {
        RequestScript {
            name: self.name.read(cx).value().trim().into(),
            url_pattern: self.pattern.read(cx).value().trim().into(),
            method: self.method.read(cx).value().trim().to_ascii_uppercase(),
            destination: self.destination.read(cx).value().trim().into(),
            source: self.source.read(cx).value().to_string(),
            ..self.template.clone()
        }
    }
    fn preview(s: &mut Workspace, w: &mut Window, cx: &mut Cx) {
        let Some(d) = &mut s.pages.rules.scripts.editor else {
            return;
        };
        if d.busy {
            return;
        }
        let script = d.snapshot(cx);
        let revision = script.clone();
        d.error = None;
        d.panel = PanelMode::Diff;
        d.show_preview = true;
        let owner = d.source.entity_id();
        d.busy = true;
        cx.notify();
        s.run(
            w,
            cx,
            async move { Ok(script.preview().await) },
            move |s, result, w, cx| {
                let l = s.locale();
                let Some(d) = &mut s.pages.rules.scripts.editor else {
                    return;
                };
                if d.source.entity_id() != owner {
                    return;
                }
                d.busy = false;
                if d.snapshot(cx) != revision {
                    return;
                }
                match result {
                    Ok(text) => {
                        d.previewed = Some(revision);
                        d.preview = Some(cx.new(|cx| TextareaState::new(w, cx).default_value(text)))
                    }
                    Err(e) => d.error = Some(problem(l, e)),
                }
            },
        );
    }

    fn commit(s: &mut Workspace, action: Confirmation, w: &mut Window, cx: &mut Cx) {
        let l = s.locale();
        let Some(d) = &mut s.pages.rules.scripts.editor else {
            return;
        };
        if d.busy {
            return;
        }
        let after = d.snapshot(cx);
        let before = d.original.clone();
        let delete = action == Confirmation::Delete;
        if !delete && let Err(e) = after.validate() {
            d.show_preview = false;
            d.error = Some(problem(l, e));
            cx.notify();
            return;
        }
        if (delete || after.automatic || after.sensitive || !after.destination.is_empty())
            && d.confirmation != Some(action)
        {
            d.confirmation = Some(action);
            w.focus(&d.cancel, cx);
            d.error = None;
            cx.notify();
            return;
        }
        d.busy = true;
        d.confirmation = None;
        d.error = None;
        cx.notify();
        s.write_settings(
            w,
            cx,
            false,
            move |cfg| {
                let rows = &mut cfg.request_scripts;
                let pos = rows.iter().position(|r| r.id == after.id);
                if pos.map(|i| &rows[i]) != before.as_ref() {
                    return Err(l
                        .text("Script changed. Reopen it.", "脚本已更改，请重新打开。")
                        .into());
                }
                match pos {
                    Some(i) if delete => {
                        rows.remove(i);
                    }
                    Some(i) => rows[i] = after,
                    None if rows.len() < 64 && !delete => rows.push(after),
                    None => {
                        return Err(l
                            .text("Keep up to 64 scripts.", "最多保存 64 个脚本。")
                            .into());
                    }
                }
                Ok(())
            },
            |s, result, _, _| {
                let lib = &mut s.pages.rules.scripts;
                match result {
                    Ok(_) => lib.editor = None,
                    Err(_) => {
                        if let Some(d) = &mut lib.editor {
                            d.busy = false;
                        }
                    }
                }
            },
        );
    }

    fn back(s: &mut Workspace, w: &mut Window, cx: &mut Cx) {
        if let Some(d) = &mut s.pages.rules.scripts.editor
            && let Some(action) = d.confirmation.take()
        {
            w.focus(
                if action == Confirmation::Delete {
                    &d.delete
                } else {
                    &d.save
                },
                cx,
            );
            cx.notify();
        }
    }

    fn review(&self, action: Confirmation, s: &Workspace, w: &Window, cx: &mut Cx) -> AnyElement {
        let deleting = action == Confirmation::Delete;
        let draft = self.snapshot(cx);
        let script = if deleting {
            self.original.as_ref().unwrap_or(&draft)
        } else {
            &draft
        };
        let title = if deleting {
            s.t("Delete script?", "删除脚本？")
        } else {
            s.t("Review access", "核对脚本权限")
        };
        let consequence = if deleting {
            s.t(
                "This removes the saved version. Active rules remain until the proxy restarts.",
                "将删除已保存的版本。运行中的规则将在重启代理后失效。",
            )
        } else if script.automatic {
            s.t(
                "After proxy restart this code changes matching live requests. Source is saved in plain text. Keep secrets out.",
                "重启代理后将改写匹配的实际请求。源码以明文保存，勿填入密钥。",
            )
        } else {
            s.t(
                "Allow only code you reviewed. Source is saved in plain text. Keep secrets out.",
                "仅授权已审阅的代码。源码以明文保存，勿填入密钥。",
            )
        };
        let confirm = if deleting {
            s.t("Delete script", "删除脚本")
        } else {
            s.t("Allow and save", "允许并保存")
        };
        let bar = command_bar(w, cx)
            .child(
                div()
                    .flex_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                button("script-back", s.t("Cancel", "取消"))
                    .track_focus(&self.cancel)
                    .on_click(cx.listener(|s, _, w, cx| Self::back(s, w, cx))),
            )
            .child(
                Button::new("script-confirm")
                    .small()
                    .danger()
                    .label(confirm)
                    .on_click(cx.listener(move |s, _, w, cx| Self::commit(s, action, w, cx))),
            );
        let content = v_flex()
            .max_w(rems(46.))
            .p_3()
            .gap_2()
            .child(div().child(consequence))
            .child(s.script_summary(script, false, cx))
            .when(!deleting, |v| {
                v.child(
                    Textarea::new(&self.source)
                        .bg(cx.theme().background)
                        .border_color(cx.theme().input)
                        .readonly(true)
                        .small()
                        .aria_label("JavaScript")
                        .font_family(cx.theme().mono_font_family.clone())
                        .h(rems(12.)),
                )
            });
        v_flex()
            .size_full()
            .min_h_0()
            .child(bar)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .id("script-review")
                    .overflow_y_scrollbar()
                    .child(content),
            )
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if e.keystroke.key == "escape" {
                    Self::back(s, w, cx);
                    cx.stop_propagation()
                }
            }))
            .into_any_element()
    }

    fn render(&self, s: &Workspace, w: &Window, cx: &mut Cx) -> AnyElement {
        if let Some(action) = self.confirmation {
            return self.review(action, s, w, cx);
        }
        let locked = self.busy;
        let narrow = w.viewport_size().width < w.rem_size() * 53.;
        let short = w.viewport_size().height <= w.rem_size() * 24.;
        let draft = self.snapshot(cx);
        let changed = self.original.as_ref() != Some(&draft);
        let bar = command_bar(w, cx)
            .gap_1()
            .when(!narrow, |bar| {
                bar.child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(s.t("Request script", "请求脚本")),
                )
            })
            .when(self.original.is_some(), |bar| {
                bar.child(
                    button("script-delete", s.t("Delete…", "删除…"))
                        .track_focus(&self.delete)
                        .disabled(locked)
                        .on_click(
                            cx.listener(|s, _, w, cx| Self::commit(s, Confirmation::Delete, w, cx)),
                        ),
                )
            })
            .child(div().flex_1())
            .when(!narrow && changed, |bar| {
                bar.child(caption(s.t("Unsaved", "未保存"), cx))
            })
            .when(short, |bar| {
                bar.child(
                    Button::new("script-switch")
                        .small()
                        .label(if self.show_preview {
                            s.t("Editor", "编辑")
                        } else {
                            s.t("Preview", "预览")
                        })
                        .on_click(cx.listener(|s, _, _, cx| {
                            if let Some(d) = &mut s.pages.rules.scripts.editor {
                                d.show_preview = !d.show_preview;
                                cx.notify()
                            }
                        })),
                )
            })
            .child(
                button("script-cancel", s.t("Cancel", "取消"))
                    .disabled(locked)
                    .on_click(cx.listener(|s, _, w, cx| {
                        let lib = &mut s.pages.rules.scripts;
                        lib.editor = None;
                        if let Some(filter) = &lib.filter {
                            w.focus(&filter.focus_handle(cx), cx)
                        }
                        cx.notify();
                    })),
            )
            .child(
                Button::new("script-preview")
                    .small()
                    .label(s.t("Dry run", "试运行"))
                    .disabled(locked)
                    .on_click(cx.listener(|s, _, w, cx| Self::preview(s, w, cx))),
            )
            .child(
                Button::new("script-save")
                    .track_focus(&self.save)
                    .small()
                    .primary()
                    .disabled(locked)
                    .label(if locked {
                        s.t("Busy…", "处理中…")
                    } else {
                        s.t("Save", "保存")
                    })
                    .on_click(
                        cx.listener(|s, _, w, cx| Self::commit(s, Confirmation::Save, w, cx)),
                    ),
            );
        let mut page =
            v_flex()
                .size_full()
                .min_h_0()
                .child(bar)
                .when_some(self.error.clone(), |v, e| {
                    v.child(
                        div()
                            .id("script-error")
                            .role(Role::Alert)
                            .max_h_16()
                            .overflow_y_scroll()
                            .px_3()
                            .py_1()
                            .text_color(cx.theme().danger)
                            .text_xs()
                            .child(e),
                    )
                });
        if short && self.show_preview {
            return page
                .child(self.panel_view(s, &draft, w, cx).p_3().flex_1().min_h_0())
                .into_any_element();
        }
        let options = h_flex()
            .flex_wrap()
            .gap_2()
            .child(
                Checkbox::new("script-auto")
                    .label(s.t("Run automatically", "自动运行"))
                    .disabled(locked)
                    .checked(self.template.automatic)
                    .on_change(cx.listener(|s, next: &bool, _, cx| {
                        if let Some(d) = &mut s.pages.rules.scripts.editor {
                            d.template.automatic = *next;
                            cx.notify()
                        }
                    })),
            )
            .child(
                Checkbox::new("script-sensitive")
                    .label(s.t("Body, cookies and credentials", "正文、Cookie 和凭据"))
                    .disabled(locked)
                    .checked(self.template.sensitive)
                    .on_change(cx.listener(|s, next: &bool, _, cx| {
                        if let Some(d) = &mut s.pages.rules.scripts.editor {
                            d.template.sensitive = *next;
                            d.preview = None;
                            d.previewed = None;
                            if d.panel == PanelMode::Raw {
                                d.panel = PanelMode::Diff;
                            }
                            cx.notify()
                        }
                    })),
            );

        let identity = h_flex()
            .gap_3()
            .min_w_0()
            .flex_1()
            .child(field(
                cx,
                "script-name",
                s.t("Name", "名称"),
                &self.name,
                locked,
            ))
            .child(field(
                cx,
                "script-method",
                s.t("Method · blank for all", "方法 · 留空匹配全部"),
                &self.method,
                locked,
            ));
        let scope = field(
            cx,
            "script-scope",
            s.t("Source URL · optional trailing *", "来源网址 · 末尾可用 *"),
            &self.pattern,
            locked,
        );
        let fields = div()
            .flex()
            .gap_2()
            .when(narrow, |v| v.flex_col())
            .child(identity.when(narrow, |v| v.flex_none()))
            .child(
                scope
                    .when(narrow, |v| v.flex_none())
                    .when(!narrow, |v| v.flex_none().w(relative(0.445))),
            );
        let info = v_flex()
            .gap_2()
            .px_3()
            .py_3()
            .when(short, |v| v.py_1().gap_1())
            .border_b_1()
            .border_color(cx.theme().border)
            .child(fields)
            .child(options);
        let label = s.t("Request JavaScript", "请求 JavaScript");
        let lines = draft.source.split('\n').count();
        let source = v_flex()
            .gap_2()
            .min_w_0()
            .child(
                h_flex()
                    .h_6()
                    .justify_between()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(label))
                    .child(caption(
                        s.locale()
                            .text(
                                &format!("{lines} {}", if lines == 1 { "line" } else { "lines" }),
                                &format!("{lines} 行"),
                            )
                            .to_owned(),
                        cx,
                    )),
            )
            .child(
                Textarea::new(&self.source)
                    .bg(cx.theme().background)
                    .border_color(cx.theme().input)
                    .small()
                    .aria_label(label)
                    .font_family(cx.theme().mono_font_family.clone())
                    .readonly(locked)
                    .flex_1()
                    .min_h_0(),
            );
        let height = f32::from(w.viewport_size().height) / f32::from(w.rem_size());
        let panels = if narrow || short {
            v_flex()
                .p_3()
                .gap_2()
                .child(source.h(rems(if short {
                    10.
                } else {
                    ((height - 20.) * 0.44).max(8.)
                })))
                .when(!short, |v| {
                    v.child(
                        self.panel_view(s, &draft, w, cx)
                            .h(rems(((height - 20.) * 0.56).max(9.))),
                    )
                })
        } else {
            h_flex()
                .items_stretch()
                .p_3()
                .gap_3()
                .h(rems((height - 18.5).max(13.)))
                .child(source.flex_1())
                .child(
                    self.panel_view(s, &draft, w, cx)
                        .w(relative(0.47))
                        .pl_3()
                        .border_l_1()
                        .border_color(cx.theme().border),
                )
        };
        let target = s.t("Alternate origin · optional", "其他目标源 · 可选");
        let warning = s.t(
            "A different origin starts with an empty GET. Source is stored in plain text. Keep secrets out.",
            "改用其他目标源将从空 GET 请求开始。源码以明文保存，勿填入密钥。",
        );
        let footer = v_flex()
            .max_w(rems(46.))
            .px_3()
            .py_2()
            .gap_1()
            .child(
                div()
                    .flex()
                    .gap_1()
                    .when(narrow, |v| v.flex_col())
                    .when(!narrow, |v| v.items_center())
                    .child(div().text_xs().child(target))
                    .child(
                        div().flex_1().min_w_0().child(
                            crate::ui::field(&self.destination, 31., cx)
                                .small()
                                .id("script-destination")
                                .aria_label(target)
                                .disabled(locked),
                        ),
                    ),
            )
            .child(caption(warning, cx));
        page = page.child(
            div()
                .flex_1()
                .min_h_0()
                .id(("script-editor", self.source.entity_id()))
                .overflow_y_scrollbar()
                .child(
                    v_flex().child(info).child(panels).child(
                        div()
                            .border_t_1()
                            .border_color(cx.theme().border)
                            .child(footer),
                    ),
                ),
        );
        page.into_any_element()
    }
    fn panel_view(&self, s: &Workspace, draft: &RequestScript, w: &Window, cx: &mut Cx) -> Div {
        let mut tabs = choices("script-panels", w);
        for (mode, id, label) in [
            (PanelMode::Diff, "script-diff", s.t("Preview", "试运行结果")),
            (PanelMode::Raw, "script-raw", s.t("Text", "原文")),
            (
                PanelMode::Api,
                "script-help",
                s.t("API & examples", "API 与示例"),
            ),
        ] {
            if mode == PanelMode::Raw && self.preview.is_none() {
                continue;
            }
            tabs = tabs.child(
                crate::ui::segment(Button::new(id).label(label), self.panel == mode, cx).on_click(
                    cx.listener(move |s, _, _, cx| {
                        if let Some(d) = &mut s.pages.rules.scripts.editor {
                            d.panel = mode;
                            cx.notify()
                        }
                    }),
                ),
            );
        }
        let mono = cx.theme().mono_font_family.clone();
        let mut panel = v_flex().gap_1().min_w_0().child(h_flex().child(tabs));
        if self.panel == PanelMode::Api {
            let help = s.t(
                "Set url or scheme, host, port, path and search. Use get, getAll, set, append, delete and entries on query, headers, cookies and form. Assign text, json or bytes to replace the body. Try one line at a time.",
                "可直接设置 url 或 scheme、host、port、path、search。query、headers、cookies、form 支持 get、getAll、set、append、delete、entries。给 text、json 或 bytes 赋值即可替换正文。请单独使用各行示例。",
            );

            return panel.child(
                div()
                    .id("script-api")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .child(
                        v_flex().gap_2().child(caption(help, cx)).child(
                            Textarea::new(&self.reference)
                                .bg(cx.theme().background)
                                .border_color(cx.theme().input)
                                .small()
                                .aria_label("API")
                                .font_family(mono)
                                .readonly(true)
                                .h(rems(13.)),
                        ),
                    ),
            );
        }
        let stale = self.preview.is_some()
            && (self.previewed.as_ref() != Some(draft) || self.error.is_some() || self.busy);
        let status = if stale {
            s.t(
                "Synthetic data · outdated · nothing sent",
                "上次合成结果 · 未更新 · 未发送",
            )
        } else {
            s.t("Synthetic data · nothing sent", "合成数据 · 未发送")
        };
        panel = panel.child(caption(status, cx).when(stale, |v| v.text_color(cx.theme().warning)));
        let Some(preview) = &self.preview else {
            return panel.child(
                caption(
                    if self.busy {
                        s.t("Running…", "试运行中…")
                    } else {
                        s.t(
                            "No preview yet. Run the script to compare changes.",
                            "尚无结果。试运行可对比改动。",
                        )
                    },
                    cx,
                )
                .pt_2(),
            );
        };
        let label = s.t("Before and after", "修改前后");
        let text = preview.read(cx).value();
        if self.panel == PanelMode::Raw {
            return panel.child(
                Textarea::new(preview)
                    .bg(cx.theme().background)
                    .border_color(cx.theme().input)
                    .readonly(true)
                    .small()
                    .aria_label(label)
                    .font_family(mono)
                    .flex_1()
                    .min_h_0(),
            );
        }
        // Only the proxy's bounded, redacted summaries reach the UI. Keep the raw
        // view for copying. Compare aligned lines without sorting repeated fields.
        let (before, after) = text.split_once("\n+ ").unwrap_or((&text, ""));
        let mut before = before.trim_start_matches("− ").split('\n');
        let mut after = after.split('\n');
        let mut rows = v_flex()
            .font_family(mono)
            .text_size(crate::ui::unit(13.))
            .line_height(crate::ui::unit(21.))
            .py_1();
        let line = |sign: &'static str, body: &str, color: Option<Hsla>| {
            h_flex()
                .items_start()
                .gap_1()
                .px_2()
                .py_0p5()
                .when_some(color, |v, c| {
                    v.bg(if sign == "−" {
                        crate::ui::palette(cx).danger_surface
                    } else {
                        c.opacity(0.09)
                    })
                    .border_color(c)
                })
                .when(color.is_none(), |v| v.border_color(cx.theme().border))
                .border_l_2()
                .child(
                    div()
                        .w_3()
                        .flex_none()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(sign),
                )
                .child(div().flex_1().min_w_0().child(body.to_owned()))
        };
        loop {
            match (before.next(), after.next()) {
                (None, None) => break,
                (Some(a), Some(b)) if a == b => rows = rows.child(line(" ", a, None)),
                (left, right) => {
                    if let Some(a) = left {
                        rows = rows.child(line("−", a, Some(cx.theme().danger)));
                    }
                    if let Some(b) = right {
                        rows = rows.child(line("+", b, Some(cx.theme().success)));
                    }
                }
            }
        }
        let diff = div()
            .id("script-comparison")
            .role(Role::Group)
            .aria_label(label)
            .aria_value(text.to_string())
            .flex_1()
            .min_h_0()
            .border_1()
            .border_color(cx.theme().border)
            .rounded_sm();
        #[cfg(test)]
        let diff = gpui_kit::test::TestSupportExt::test_support(diff);
        panel.child(
            diff.child(
                div()
                    .size_full()
                    .id(("diff-scroll", preview.entity_id()))
                    .overflow_y_scrollbar()
                    .child(rows),
            ),
        )
    }
}

impl Workspace {
    // A display identifier only. Authorization always compares the complete saved script.
    pub(crate) fn script_summary(&self, script: &RequestScript, manual_hit: bool, cx: &App) -> Div {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut hash = DefaultHasher::new();
        (
            &script.id,
            &script.name,
            &script.method,
            &script.url_pattern,
            &script.destination,
            script.automatic,
            script.sensitive,
            &script.source,
        )
            .hash(&mut hash);
        let method = if script.method.is_empty() {
            self.t("All methods", "全部方法")
        } else {
            &script.method
        };
        let target = if script.destination.is_empty() {
            self.t("Same origin", "同源")
        } else {
            &script.destination
        };
        let access = if script.sensitive {
            self.t("Body, cookies and credentials", "正文、Cookie 和凭据")
        } else if script.destination.is_empty() {
            self.t("No body or credential access", "无正文和凭据权限")
        } else {
            self.t("Empty GET · no original data", "空 GET · 不传递原请求数据")
        };
        let mode = if manual_hit {
            self.t("This request only", "仅此请求")
        } else if script.automatic {
            self.t("Automatic after restart", "重启后自动运行")
        } else {
            self.t("Manual", "手动")
        };
        let mut rows = v_flex().gap_1().min_w_0().text_xs();
        for (key, value) in [
            (
                self.t("Script", "脚本"),
                format!(
                    "{} · {} {:08x}",
                    script.name,
                    self.t("Revision", "版本"),
                    hash.finish() as u32
                ),
            ),
            (
                self.t("Scope", "范围"),
                format!("{method}  {}", script.url_pattern),
            ),
            (self.t("Target", "目标源"), target.to_owned()),
            (self.t("Access", "权限"), format!("{access} · {mode}")),
        ] {
            rows = rows.child(
                h_flex()
                    .items_start()
                    .gap_1()
                    .child(caption(key, cx).w_16().flex_none())
                    .child(div().min_w_0().flex_1().child(value)),
            );
        }
        rows
    }
}

impl Library {
    pub(super) fn render(&self, s: &Workspace, w: &Window, cx: &mut Cx) -> AnyElement {
        if let Some(d) = &self.editor {
            return d.render(s, w, cx);
        }
        let view = v_flex().size_full().min_h_0().child(
            command_bar(w, cx)
                .when(!self.examples, |bar| {
                    bar.when_some(self.filter.as_ref(), |bar, filter| {
                        let label = s.t("Filter scripts", "筛选脚本");
                        bar.child(caption(label, cx)).child(
                            div().flex_1().min_w_16().child(
                                crate::ui::field(filter, 31., cx)
                                    .small()
                                    .id("script-filter")
                                    .aria_label(label)
                                    .cleanable(true),
                            ),
                        )
                    })
                })
                .when(!self.examples, |bar| {
                    bar.child(
                        button("script-new", s.t("New script…", "新建脚本…"))
                            .on_click(cx.listener(|s, _, w, cx| Draft::open(s, None, w, cx))),
                    )
                })
                .child(
                    button(
                        "legacy-scripts",
                        if self.examples {
                            s.t("Back to scripts", "返回脚本")
                        } else {
                            s.t("Read-only samples", "只读示例")
                        },
                    )
                    .on_click(cx.listener(|s, _, _, cx| {
                        s.pages.rules.scripts.examples = !s.pages.rules.scripts.examples;
                        cx.notify()
                    })),
                ),
        );
        if self.examples {
            return view
                .child(div().flex_1().min_h_0().child(self.legacy(s, w, cx)))
                .into_any_element();
        }
        let query = self
            .filter
            .as_ref()
            .map(|f| f.read(cx).value().trim().to_lowercase())
            .unwrap_or_default();
        let compact = w.viewport_size().width < w.rem_size() * 43.;
        let mut list = v_flex();
        let mut count = 0;
        for item in &s.settings.request_scripts {
            let scope = format!(
                "{}  {}",
                if item.method.is_empty() {
                    s.t("All", "全部")
                } else {
                    &item.method
                },
                item.url_pattern
            );
            if !item.name.to_lowercase().contains(&query) && !scope.to_lowercase().contains(&query)
            {
                continue;
            }
            count += 1;
            let mode = if item.automatic {
                s.t("Automatic", "自动")
            } else {
                s.t("Manual", "手动")
            };
            let script = item.clone();
            let identity = h_flex()
                .gap_2()
                .min_w_0()
                .child(caption(mode, cx).w_20().flex_none())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(item.name.clone()),
                );
            list = list.child(
                h_flex()
                    .px_3()
                    .py_2()
                    .gap_2()
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(
                        div()
                            .flex()
                            .when(compact, |v| v.flex_col())
                            .gap_1()
                            .flex_1()
                            .min_w_0()
                            .child(identity.when(!compact, |v| v.flex_none().w(relative(0.44))))
                            .child(
                                div()
                                    .when(!compact, |v| v.flex_1())
                                    .min_w_0()
                                    .truncate()
                                    .font_family(cx.theme().mono_font_family.clone())
                                    .text_xs()
                                    .child(scope),
                            ),
                    )
                    .child(
                        Button::new(format!("script-edit-{}", item.id))
                            .ghost()
                            .small()
                            .label(s.t("Edit…", "编辑…"))
                            .accessibility_label(format!("{} {}", s.t("Edit", "编辑"), item.name))
                            .on_click(cx.listener(move |s, _, w, cx| {
                                Draft::open(s, Some(script.clone()), w, cx)
                            })),
                    ),
            );
        }
        let hint = if count == 0 && !query.is_empty() {
            s.t(
                "No matches. Change the filter.",
                "没有匹配的脚本，请修改筛选条件。",
            )
        } else {
            s.t(
                "Apply a saved script at a request breakpoint. Without a pause, only the first matching automatic script runs.",
                "在请求断点套用已保存脚本。请求未暂停时，仅运行第一条匹配的自动脚本。",
            )
        };
        list = list.child(caption(hint, cx).p_3());
        view.child(
            div()
                .flex_1()
                .min_h_0()
                .overflow_y_scrollbar()
                .id("script-list")
                .child(list),
        )
        .into_any_element()
    }
}
