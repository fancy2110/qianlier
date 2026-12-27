use super::*;
use gpui_kit::base::ElementExt as _;
fn field_count(locale: Locale, count: usize) -> String {
    let noun = if count == 1 { "field" } else { "fields" };
    format!("{count} {}", locale.text(noun, "个字段"))
}

fn area(
    cx: &App,
    id: &'static str,
    label: &'static str,
    state: &Entity<TextareaState>,
    height: f32,
    busy: bool,
) -> impl IntoElement {
    let field = div().id(id);
    #[cfg(test)]
    let field = field.test_support();
    // Keep Tab in the form focus chain without mutating the request.
    field
        .capture_action(|_: &gpui_kit::component::input::IndentInline, w, cx| {
            cx.stop_propagation();
            w.focus_next(cx);
        })
        .capture_action(|_: &gpui_kit::component::input::OutdentInline, w, cx| {
            cx.stop_propagation();
            w.focus_prev(cx);
        })
        .child(
            Textarea::new(state)
                .bg(cx.theme().background)
                .border_color(cx.theme().input)
                .disabled(busy)
                .aria_label(label)
                .h(rems(height)),
        )
}

fn strip(height: f32, pad: f32, cx: &App) -> Div {
    h_flex()
        .h(unit(height))
        .gap_2()
        .px(unit(pad))
        .flex_shrink_0()
        .border_b_1()
        .border_color(cx.theme().border)
}
pub(super) fn label(id: &'static str, text: impl Into<SharedString>) -> impl IntoElement {
    let label = div().id(id).text_size(unit(13.)).child(text.into());
    #[cfg(test)]
    let label = label.test_support();
    label
}

impl Editor {
    fn context(&self, cx: &mut Context<Self>) -> Div {
        let l = self.locale;
        let mut row = strip(46., 8., cx).child(
            icon_button(
                "replay-cancel",
                Glyph::ArrowLeft,
                l.text("Back to source", "返回原会话"),
            )
            .disabled(self.busy())
            .on_click(cx.listener(|_, _, _, cx| cx.emit(Action::Back))),
        );
        if let Some(r) = self.source() {
            row = row
                .child(
                    div()
                        .text_size(unit(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(l.text("Replay", "重放")),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(cx.theme().muted_foreground)
                        .child(format!(
                            "#{}    │    {}    {}  {}",
                            short_id(&r.id),
                            l.text("Source", "原会话"),
                            r.request.method,
                            r.request.path
                        )),
                );
        }
        row.child(
            button("replay-reset", l.text("Reset edits", "还原原始值"))
                .disabled(self.busy())
                .on_click(cx.listener(|_, _, _, cx| cx.emit(Action::Reset))),
        )
    }
    fn command(&self, short: bool, pad: f32, cx: &mut Context<Self>) -> Div {
        let l = self.locale;
        let action = if self.phase == Phase::Sending {
            Button::new("replay-stop")
                .label(l.text("Cancel", "取消"))
                .on_click(cx.listener(|_, _, _, cx| cx.emit(Action::Cancel)))
        } else {
            Button::new("replay-edited")
                .track_focus(&self.edited_focus)
                .label(l.text("Send edited", "发送修改稿"))
                .primary()
                .disabled(self.busy())
                .tooltip(l.text("Send edited request  ⌘↵", "发送修改稿  ⌘↵"))
                .on_click(cx.listener(|_, _, _, cx| cx.emit(Action::Send(true))))
        };
        strip(if short { 57. } else { 67. }, pad, cx)
            .child(
                div()
                    .w(unit(if short { 80. } else { 94. }))
                    .flex_shrink_0()
                    .child(
                        ui::field(&self.method, 37., cx)
                            .id("replay-method")
                            .font_family(cx.theme().mono_font_family.clone())
                            .aria_label(l.text("Method", "方法"))
                            .disabled(self.busy()),
                    ),
            )
            .child(
                div().min_w_0().flex_1().child(
                    ui::field(&self.url, 37., cx)
                        .id("replay-url")
                        .font_family(cx.theme().mono_font_family.clone())
                        .aria_label("URL")
                        .disabled(self.busy()),
                ),
            )
            .child(action.h(unit(37.)))
    }
    fn fields_view(&self, w: &Window, cx: &mut Context<Self>) -> Div {
        let l = self.locale;
        let params = self.request_tab == 0;
        let fields = if params { &self.params } else { &self.rows };
        let title = if params {
            l.text("Query parameters", "查询参数")
        } else {
            l.text("Request headers", "请求头")
        };
        let json = !params && self.json;
        let add = if params {
            l.text("Add param", "添加参数")
        } else {
            l.text("Add header", "添加请求头")
        };
        let top = h_flex()
            .gap_1()
            .child(
                div()
                    .flex_1()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(if json {
                        title.to_owned()
                    } else {
                        field_count(l, fields.len())
                    }),
            )
            .when(!params, |v| {
                v.child(
                    button(
                        "replay-mode",
                        if json {
                            l.text("Edit as rows", "按行编辑")
                        } else {
                            l.text("Edit JSON", "编辑 JSON")
                        },
                    )
                    .disabled(self.busy())
                    .on_click(cx.listener(|s, _, w, cx| s.toggle_headers(w, cx))),
                )
            })
            .when(!json, |v| {
                v.child(
                    button("replay-add", add)
                        .disabled(self.busy())
                        .on_click(cx.listener(|s, _, w, cx| s.change_rows(None, w, cx))),
                )
            });
        let mut pane = v_flex().gap_2().child(top);
        if json {
            return pane.child(area(
                cx,
                "replay-headers",
                title,
                &self.headers,
                13.,
                self.busy(),
            ));
        }
        let key = l.text("Name", "名称");
        let value = l.text("Value", "值");
        let colors = ui::palette(cx);
        // Both rows and header divide the space left after the remove lane.
        let columns = |left: AnyElement, right: AnyElement| {
            h_flex()
                .items_stretch()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(
                    div()
                        .w(relative(0.37))
                        .min_w_0()
                        .border_r_1()
                        .border_color(cx.theme().table_row_border)
                        .child(left),
                )
                .child(div().flex_1().min_w_0().child(right))
        };
        let heading = |text: &'static str| h_flex().h_full().px_2().child(text).into_any_element();
        let mut table = v_flex()
            .w_full()
            .flex_shrink_0()
            .rounded(unit(8.))
            .border_1()
            .border_color(colors.soft)
            .bg(colors.field)
            .child(
                h_flex()
                    .h(unit(30.))
                    .rounded_t(unit(8.))
                    .bg(cx.theme().title_bar)
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(columns(heading(key), heading(value)))
                    .child(div().w(unit(34.))),
            );
        for (ix, row) in fields.iter().enumerate() {
            let name = if params { "param" } else { "header" };
            let cell = |input: &Entity<InputState>, part: &str, label: &'static str| {
                // Retain the input's own selection, IME and Tab behavior.
                div()
                    .id(("replay-cell", input.entity_id()))
                    .size_full()
                    .border_2()
                    .border_color(cx.theme().transparent)
                    .when(!self.busy(), |v| v.hover(|v| v.bg(cx.theme().muted)))
                    .when(input.focus_handle(cx).is_focused(w), |v| {
                        v.border_color(cx.theme().ring).bg(colors.field)
                    })
                    .child(
                        Input::new(input)
                            .id(SharedString::from(format!("{name}-{part}-{ix}")))
                            .appearance(false)
                            .size_full()
                            .px_2()
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_size(unit(13.))
                            .aria_label(format!("{label} {}", ix + 1))
                            .disabled(self.busy()),
                    )
                    .into_any_element()
            };
            table = table.child(
                h_flex()
                    .h(unit(39.))
                    .flex_shrink_0()
                    .border_t_1()
                    .border_color(cx.theme().table_row_border)
                    .child(columns(
                        cell(&row.key, "key", key),
                        cell(&row.value, "value", value),
                    ))
                    .child(
                        h_flex()
                            .justify_center()
                            .w(unit(34.))
                            .flex_shrink_0()
                            .child(
                                icon_button(
                                    ("replay-remove", row.key.entity_id()),
                                    Glyph::Trash,
                                    l.text("Remove", "删除"),
                                )
                                .size_7()
                                .disabled(self.busy())
                                .on_click(
                                    cx.listener(move |s, _, w, cx| s.change_rows(Some(ix), w, cx)),
                                ),
                            ),
                    ),
            );
        }
        pane = pane.child(table);
        pane.child(
            div()
                .pt_2()
                .text_xs()
                .text_color(cx.theme().muted_foreground)
                .child(if params {
                    l.text(
                        "Encoded values · Repeated fields and empty values keep their order.",
                        "保留原编码、同名参数顺序与空值。",
                    )
                } else {
                    l.text(
                        "Repeated fields keep their order. Transport headers are rebuilt.",
                        "同名字段按行保留，传输头将在发送时重建。",
                    )
                }),
        )
    }
    fn body_view(&self, cx: &mut Context<Self>) -> Div {
        let l = self.locale;
        let title = l.text("Body", "正文");
        let value = self.body.read(cx).value();
        let bytes = if self.binary {
            STANDARD
                .decode(value.as_bytes())
                .ok()
                .map(|data| data.len())
        } else {
            Some(value.len())
        };
        let mut pane = v_flex().gap_2();
        if let Some(r) = self
            .source()
            .map(|s| &s.request)
            .filter(|r| replay_body_incomplete(r))
        {
            let message = if r.body.is_none() {
                l.text(
                    "Cannot confirm the full body. Replace it to send.",
                    "无法确认正文是否完整，请完整替换后发送。",
                )
            } else if r.body_omitted() {
                l.text(
                    "Body not saved. Replace it to send.",
                    "正文未保存，请完整替换后发送。",
                )
            } else {
                l.text(
                    "Truncated body. Replace it to send.",
                    "正文已截断，请完整替换后发送。",
                )
            };
            let warning = div()
                .id("replay-body-warning")
                .role(Role::Status)
                .aria_label(message)
                .text_color(cx.theme().warning)
                .child(message);
            #[cfg(test)]
            let warning = warning.test_support();
            pane = pane.child(warning);
        }
        pane.child(
            h_flex()
                .gap_1()
                .child(div().flex_1().child(format!(
                        "{} · {}",
                        if self.binary { "Base64" } else { "UTF-8" },
                        bytes
                            .map(|n| format!("{n} B"))
                            .unwrap_or_else(|| "—".into())
                    )))
                .child(
                    button("replay-format", l.text("Format JSON", "格式化 JSON"))
                        .disabled(self.binary || self.busy())
                        .on_click(cx.listener(|s, _, w, cx| s.format(w, cx))),
                )
                .child(
                    button(
                        "replay-encoding",
                        if self.binary {
                            l.text("To text", "转为文本")
                        } else {
                            l.text("To Base64", "转为 Base64")
                        },
                    )
                    .disabled(self.busy())
                    .on_click(cx.listener(|s, _, w, cx| s.toggle_encoding(w, cx))),
                ),
        )
        .child(area(cx, "replay-body", title, &self.body, 12., self.busy()))
    }
    fn request(&self, short: bool, pad: f32, w: &Window, cx: &mut Context<Self>) -> Div {
        let l = self.locale;
        let tabs = TabBar::new("replay-request-tabs")
            .small()
            .selected_index(self.request_tab)
            .children(
                [
                    ("replay-tab-params", l.text("Params", "参数")),
                    ("replay-tab-headers", l.text("Headers", "请求头")),
                    ("replay-tab-body", l.text("Body", "正文")),
                    ("replay-tab-preview", l.text("Preview", "预览")),
                ]
                .into_iter()
                .enumerate()
                .map(|(ix, (id, name))| {
                    let text = match ix {
                        0 => format!("{name}  {}", self.params.len()),
                        1 if !self.json => format!("{name}  {}", self.rows.len()),
                        _ => name.into(),
                    };
                    Tab::new()
                        .aria_label(name)
                        .mr(unit(4.))
                        .rounded(cx.theme().radius)
                        .child(label(id, text))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.request_tab = ix;
                            s.error = None;
                            if ix == 3 {
                                s.refresh_preview(true, cx);
                            } else {
                                s.previews[1].clear();
                            }
                            cx.notify();
                        }))
                }),
            );
        let pane = match self.request_tab {
            2 => self.body_view(cx),
            3 => self.preview_view(true, cx),
            _ => self.fields_view(w, cx),
        };
        let help = if self.sensitive {
            l.text(
                "Include known credentials. Confirm each send. Check custom fields and body.",
                "将携带已知凭据，每次发送前需确认。请核对自定义字段和正文。",
            )
        } else {
            l.text(
                "Remove known credentials on send. Check custom fields and body.",
                "发送时移除已知凭据。请核对自定义字段和正文。",
            )
        };
        let footer = h_flex()
            .h(unit(if short { 46. } else { 47. }))
            .px(unit(pad))
            .flex_shrink_0()
            .gap_2()
            .child(
                Checkbox::new("replay-credentials")
                    .label(l.text("Include credentials", "携带凭据"))
                    .checked(self.sensitive)
                    .disabled(self.busy())
                    .on_change(cx.listener(|s, value, _, cx| {
                        s.sensitive = *value;
                        if s.request_tab == 3 {
                            s.refresh_preview(true, cx);
                        }
                        cx.notify();
                    })),
            )
            .child(div().flex_1())
            .child(
                Button::new("replay-original")
                    .outline()
                    .label(l.text("Send original", "发送原件"))
                    .track_focus(&self.original_focus)
                    .disabled(
                        self.busy()
                            || self
                                .source()
                                .is_none_or(|r| replay_body_incomplete(&r.request)),
                    )
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Action::Send(false)))),
            );
        v_flex()
            .size_full()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .bg(cx.theme().colors.list)
            .child(strip(44., pad - 6., cx).bg(cx.theme().tab_bar).child(tabs))
            .child(
                v_flex()
                    .id(("replay-form", self.request_tab))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll[self.request_tab])
                    .px(unit(pad))
                    .py_2()
                    .gap_2()
                    .child(pane.flex_shrink_0()),
            )
            .child(
                v_flex()
                    .flex_shrink_0()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .pt_1()
                    .child(
                        div()
                            .px(unit(pad))
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(help),
                    )
                    .child(footer),
            )
    }
}

pub(super) fn short_id(id: &str) -> String {
    id.chars().take(8).collect()
}

impl Render for Editor {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.install_code(cx);
        let size = w.viewport_size();
        self.reader_height =
            w.rem_size() * (21. / 16.) * if size.height < px(620.) { 7. } else { 10. };
        let compact = size.width <= px(930.);
        let pad = 18.;
        let fraction = self.split.unwrap_or(if compact { 0.51 } else { 0.54 });
        let max_left = (size.width - px(344.)).max(px(360.));
        let left = (size.width * fraction).round().clamp(px(360.), max_left);
        // Kit retains drag sizes in absolute points. Rebase them on a window
        // resize without replacing the user's preferred ratio with a clamp.
        if self.split_width != size.width {
            self.split_state = cx.new(|_| Default::default());
            self.split_width = size.width;
        }
        let center = h_resizable("replay-split")
            .with_state(&self.split_state)
            .on_resize(cx.listener(
                |s, state: &Entity<gpui_kit::component::ResizableState>, w, cx| {
                    s.split = state
                        .read(cx)
                        .sizes()
                        .first()
                        .map(|width| *width / w.viewport_size().width);
                    cx.notify();
                },
            ))
            .child(
                resizable_panel()
                    .size(left)
                    .fixed()
                    .size_range(px(360.)..max_left)
                    .child(self.request(compact, pad, w, cx)),
            )
            .child(
                resizable_panel()
                    .size_range(px(344.)..Pixels::MAX)
                    .child(self.results(pad, cx)),
            );
        v_flex()
            .size_full()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .text_size(unit(13.))
            .line_height(unit(22.))
            .bg(cx.theme().background)
            .child(self.context(cx))
            .child(
                self.command(compact, pad, cx)
                    .on_prepaint(Workspace::protect_toolbar),
            )
            .when_some(self.error, |v, msg| {
                v.child(
                    div()
                        .id("replay-notice")
                        .px(unit(pad))
                        .role(Role::Status)
                        .aria_label(msg)
                        .text_color(cx.theme().danger)
                        .child(msg),
                )
            })
            .when(self.phase == Phase::Stopped, |v| {
                let msg = self.locale.text(
                    "Stopped waiting. The server may have processed the request.",
                    "已停止等待，服务端可能已处理请求。",
                );
                v.child(
                    div()
                        .id("replay-notice")
                        .px(unit(pad))
                        .role(Role::Status)
                        .aria_label(msg)
                        .text_color(cx.theme().warning)
                        .child(msg),
                )
            })
            .child(div().flex_1().min_h_0().min_w_0().child(center))
    }
}

#[cfg(test)]
mod tests {
    use super::{Locale, field_count};

    #[test]
    fn field_count_uses_singular_only_for_one_in_english() {
        for (count, label) in ["0 fields", "1 field", "2 fields"].into_iter().enumerate() {
            assert_eq!(field_count(Locale::En, count), label);
            assert_eq!(field_count(Locale::ZhCn, count), format!("{count} 个字段"));
        }
    }
}
