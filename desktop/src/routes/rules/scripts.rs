use super::*;

// Static examples from src/lib/fixtures/design/scripts.ts. No script runtime.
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
pub(super) struct Examples {
    selected: usize,
    pub(super) code: Option<Entity<TextareaState>>,
}
impl Examples {
    pub(super) fn enter(&mut self, w: &mut Window, cx: &mut Cx) {
        self.code.get_or_insert_with(|| {
            cx.new(|cx| TextareaState::new(w, cx).default_value(EXAMPLES[self.selected].code))
        });
    }
    pub(super) fn render(&self, s: &Workspace, cx: &mut Cx) -> AnyElement {
        let mut choices = command_bar(cx);
        for (ix, example) in EXAMPLES.iter().enumerate() {
            choices = choices.child(
                Button::new(example.id)
                    .small()
                    .ghost()
                    .selected(self.selected == ix)
                    .label(s.t(example.name.0, example.name.1))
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
            .child(choices)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .id(("scripts-content", self.selected))
                    .child(
                        v_flex()
                            .gap_3()
                            .p_3()
                            .max_w(rems(56.))
                            .child(caption(
                                s.t(
                                    "Readonly examples · No saving or execution",
                                    "只读示例 · 不可保存或执行",
                                ),
                                cx,
                            ))
                            .child(format!(
                                "{}   {}",
                                phase_label(example.phase, s.locale()),
                                example.scope
                            ))
                            .when_some(self.code.as_ref(), |pane, code| {
                                pane.child(Textarea::new(code).readonly(true).aria_label(label).h(
                                    rems(if example.code.lines().count() > 2 {
                                        10.
                                    } else {
                                        6.
                                    }),
                                ))
                            })
                            .child(
                                section(cx).child(
                                    div()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .child(s.t("Example log", "示例日志")),
                                ),
                            )
                            .child(div().text_color(cx.theme().muted_foreground).child(
                                if example.logs.is_empty() {
                                    s.t("No example entries", "暂无示例日志")
                                } else {
                                    example.logs
                                },
                            )),
                    ),
            )
            .into_any_element()
    }
}
