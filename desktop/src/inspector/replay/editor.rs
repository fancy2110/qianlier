use super::*;
use base64::{Engine, engine::general_purpose::STANDARD};
use commands::proxy::{
    ReplayBodyInput, ReplayHeaderValue, ReplayRequestInput, replay_body_incomplete, replay_preview,
    replay_url,
};
use gpui_kit::component::checkbox::Checkbox;
use std::collections::BTreeMap;

struct Editor {
    owner: WeakEntity<Workspace>,
    source_id: String,
    locale: Locale,
    method: Entity<InputState>,
    url: Entity<InputState>,
    headers: Entity<TextareaState>,
    json: bool,
    body: Entity<TextareaState>,
    binary: bool,
    body_warning: Option<&'static str>,
    sensitive: bool,
    error: Option<&'static str>,
}

type Headers = BTreeMap<String, Vec<String>>;

fn parse(text: &str, json: bool) -> Option<Headers> {
    if json {
        let values = serde_json::from_str::<BTreeMap<String, ReplayHeaderValue>>(text).ok()?;
        return Some(
            values
                .into_iter()
                .map(|(name, value)| {
                    (
                        name,
                        match value {
                            ReplayHeaderValue::Single(v) => vec![v],
                            ReplayHeaderValue::Multi(v) => v,
                        },
                    )
                })
                .collect(),
        );
    }
    let mut fields = Headers::new();
    for line in text.lines().filter(|line| !line.is_empty()) {
        let (key, value) = line.split_once(':')?;
        if key.is_empty() || key.trim() != key {
            return None;
        }
        fields
            .entry(key.to_owned())
            .or_default()
            .push(value.strip_prefix(' ').unwrap_or(value).into());
    }
    Some(fields)
}

fn display(fields: &Headers, json: bool) -> String {
    if json {
        return pretty(fields);
    }
    fields
        .iter()
        .flat_map(|(key, vs)| vs.iter().map(move |v| format!("{key}: {v}")))
        .collect::<Vec<_>>()
        .join("\n")
}

fn body_text(record: &proxy::TrafficRecord) -> (String, bool) {
    match record.request.body.as_ref().map(|body| &body.content) {
        Some(proxy::BodyContent::Text(value)) => (value.clone(), false),
        Some(proxy::BodyContent::Binary(data)) => (STANDARD.encode(data), true),
        Some(proxy::BodyContent::Base64(value)) => (value.clone(), true),
        _ => (String::new(), false),
    }
}

pub(super) fn open(record: &proxy::TrafficRecord, locale: Locale, w: &mut Window, cx: &mut Cx) {
    let r = &record.request;
    let method = if r.method.eq_ignore_ascii_case("WS") {
        "GET"
    } else {
        &r.method
    };
    let body_warning = replay_body_incomplete(r).then(|| {
        if r.body.is_none() {
            locale.text(
                "This record cannot confirm the full body. Enter a replacement to replay.",
                "旧记录无法确认正文是否完整。请输入替换正文后重放。",
            )
        } else if r.body_omitted() {
            locale.text(
                "The body was not saved. Enter a replacement to replay.",
                "正文未保存。请输入替换正文后重放。",
            )
        } else {
            locale.text(
                "The body was truncated. Enter a complete replacement to replay.",
                "正文已截断。请输入完整的替换正文后重放。",
            )
        }
    });
    // Do not prefill a captured prefix. Typing in the field must not
    // accidentally append a replacement to a fragment of the original.
    let (body, binary) = if body_warning.is_some() {
        (
            String::new(),
            matches!(
                r.body.as_ref().map(|b| &b.content),
                Some(proxy::BodyContent::Binary(_) | proxy::BodyContent::Base64(_))
            ),
        )
    } else {
        body_text(record)
    };
    let fields: Headers = r.headers.clone().into_iter().collect();
    let owner = cx.weak_entity();
    // JSON escaping keeps untrusted captured line breaks from creating fields.
    let editor = cx.new(|cx| Editor {
        owner,
        source_id: record.id.clone(),
        locale,
        method: cx.new(|cx| InputState::new(w, cx).default_value(method.to_owned())),
        url: cx.new(|cx| InputState::new(w, cx).default_value(replay_url(record))),
        headers: cx.new(|cx| TextareaState::new(w, cx).default_value(display(&fields, true))),
        json: true,
        body: cx.new(|cx| TextareaState::new(w, cx).default_value(body)),
        binary,
        body_warning,
        sensitive: false,
        error: None,
    });
    let focus = editor.read(cx).method.clone();
    w.open_dialog(cx, move |dialog, w, _| {
        dialog
            .title(locale.text("Replay request", "重放请求"))
            .w(w.rem_size() * 38.)
            .centered()
            .overlay_closable(false)
            .on_ok(|_, _, _| false)
            .child(editor.clone())
    });
    focus.update(cx, |field, cx| field.focus(w, cx));
}

impl Editor {
    fn headers(&self, cx: &App) -> Result<Headers, &'static str> {
        parse(&self.headers.read(cx).value(), self.json)
            .filter(|h| {
                h.iter().all(|(k, vs)| {
                    !k.contains(['\r', '\n', ':'])
                        && !vs.is_empty()
                        && vs.iter().all(|v| !v.contains(['\r', '\n']))
                })
            })
            .ok_or(self.locale.text(
                "Use a JSON object with strings or lists, or one header per line.",
                "请使用值为字符串或字符串数组的 JSON 对象，或每行填写一个请求头。",
            ))
    }

    fn submit(&mut self, edited: bool, w: &mut Window, cx: &mut Context<Self>) {
        let result = self.owner.update(cx, |s, cx| {
            let Some(record) = s
                .ins
                .record
                .as_ref()
                .and_then(|r| r.as_proxy())
                .filter(|r| r.id == self.source_id)
            else {
                return Err(self.locale.text("Session expired.", "记录已过期。"));
            };
            if self.body_warning.is_some() {
                let draft = self.body.read(cx).value();
                if !edited || draft.is_empty() || draft.as_ref() == body_text(record).0.as_str() {
                    return Err(self
                        .locale
                        .text("Enter a new, nonempty body.", "请填写新的非空正文。"));
                }
            }
            let mut input = ReplayRequestInput {
                source_id: record.id.clone(),
                include_sensitive_headers: self.sensitive,
                ..Default::default()
            };
            if edited {
                input.method = Some(self.method.read(cx).value().to_string());
                input.url = Some(self.url.read(cx).value().to_string());
                input.headers = Some(
                    self.headers(cx)?
                        .into_iter()
                        .map(|(k, v)| (k, ReplayHeaderValue::Multi(v)))
                        .collect(),
                );
                let data = self.body.read(cx).value().to_string();
                input.body = Some(if self.binary {
                    ReplayBodyInput::Base64 { data }
                } else {
                    ReplayBodyInput::Text { data }
                });
            }
            let invalid = self.locale.text(
                "Check the method, HTTP(S) URL, header syntax and body size or encoding.",
                "请检查方法、HTTP(S) 网址、请求头格式及正文大小或编码。",
            );
            let preview = replay_preview(record, input.clone(), s.settings.max_body_capture_size)
                .map_err(|_| invalid)?;
            let address = preview.uri.split(['?', '#']).next().unwrap_or_default();
            let address = address
                .split_once("://")
                .map(|(scheme, rest)| {
                    format!("{scheme}://{}", rest.split('/').next().unwrap_or_default())
                })
                .unwrap_or_default();
            w.close_dialog(cx);
            s.send_replay(input, address, w, cx);
            Ok(())
        });
        if let Ok(Err(error)) = result {
            self.error = Some(error);
            cx.notify();
        }
    }
}

impl Render for Editor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = self.locale;
        let method = l.text("Method", "方法");
        let headers = l.text("Request headers", "请求头");
        let body = if self.binary {
            l.text("Body (Base64)", "正文（Base64）")
        } else {
            l.text("Body", "正文")
        };
        let mode = if self.json {
            l.text("Edit as lines", "按行编辑")
        } else {
            l.text("Edit as JSON", "用 JSON 编辑")
        };
        let switch_mode = button("replay-mode", mode).on_click(cx.listener(|s, _, w, cx| {
            match s.headers(cx) {
                Ok(fields) => {
                    s.json = !s.json;
                    s.headers
                        .update(cx, |h, cx| h.set_value(display(&fields, s.json), w, cx));
                    s.error = None;
                }
                Err(e) => s.error = Some(e),
            }
            cx.notify();
        }));
        let target = h_flex()
            .gap_2()
            .child(
                v_flex().w_24().gap_1().child(method).child(
                    Input::new(&self.method)
                        .id("replay-method")
                        .aria_label(method),
                ),
            )
            .child(
                v_flex()
                    .flex_1()
                    .min_w_0()
                    .gap_1()
                    .child("URL")
                    .child(Input::new(&self.url).id("replay-url").aria_label("URL")),
            );
        let credentials = Checkbox::new("replay-credentials")
            .checked(self.sensitive)
            .label(l.text(
                "Include credential headers and query fields",
                "包含凭据请求头和查询参数",
            ))
            .on_change(cx.listener(|s, value, _, cx| {
                s.sensitive = *value;
                cx.notify();
            }));
        let actions = h_flex()
            .justify_end()
            .gap_2()
            .flex_wrap()
            .child(
                button("replay-cancel", l.text("Cancel", "取消"))
                    .on_click(|_, w, cx| w.close_dialog(cx)),
            )
            .child(
                Button::new("replay-original")
                    .disabled(self.body_warning.is_some())
                    .label(l.text("Send original", "发送原请求"))
                    .on_click(cx.listener(|s, _, w, cx| s.submit(false, w, cx))),
            )
            .child(
                Button::new("replay-edited")
                    .label(l.text("Send edits", "发送修改后的请求"))
                    .on_click(cx.listener(|s, _, w, cx| s.submit(true, w, cx))),
            );
        let help = l.text(
            "Check the destination, custom fields and body for secrets. Transport headers are rebuilt.",
            "请核对目标地址、自定义字段及正文中的敏感信息。传输头将自动重建。"
        );
        v_flex()
            .gap_2()
            .text_sm()
            .child(target)
            .child(h_flex().gap_2().child(headers).child(switch_mode))
            .child(area("replay-headers", headers, &self.headers, 8.))
            .child(body)
            .when_some(self.body_warning, |v, message| {
                let warning = div()
                    .id("replay-body-warning")
                    .role(Role::Status)
                    .aria_label(message)
                    .text_color(cx.theme().warning)
                    .child(message);
                #[cfg(test)]
                let warning = warning.test_support();
                v.child(warning)
            })
            .child(area("replay-body", body, &self.body, 6.))
            .child(credentials)
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(help),
            )
            .when_some(self.error, |v, error| {
                v.child(div().text_color(cx.theme().danger).child(error))
            })
            .child(actions)
    }
}

fn area(
    id: &'static str,
    label: &'static str,
    state: &Entity<TextareaState>,
    height: f32,
) -> impl IntoElement {
    let field = div().id(id);
    #[cfg(test)]
    let field = field.test_support();
    field.child(Textarea::new(state).aria_label(label).h(rems(height)))
}
