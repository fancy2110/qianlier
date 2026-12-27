use super::*;

fn field(key: &str, value: &str, equals: bool, w: &mut Window, cx: &mut Context<Editor>) -> Field {
    Field {
        key: cx.new(|cx| InputState::new(w, cx).default_value(key.to_owned())),
        value: cx.new(|cx| InputState::new(w, cx).default_value(value.to_owned())),
        equals,
        _changes: Vec::new(),
    }
}

fn pair(key: &str, value: &str, equals: bool) -> String {
    // Inputs show encoded components. Do not round-trip unrelated escapes,
    // empty segments, '+' or a bare flag through a form decoder.
    let key = key
        .replace('&', "%26")
        .replace('#', "%23")
        .replace('=', "%3D");
    if !equals && value.is_empty() {
        return key;
    }
    format!("{key}={}", value.replace('&', "%26").replace('#', "%23"))
}
impl Editor {
    pub(super) fn read_query(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.params.clear();
        let url = self.last_url.split('#').next().unwrap_or_default();
        if let Some((_, query)) = url.split_once('?') {
            for segment in query.split('&') {
                let (key, value) = segment.split_once('=').unwrap_or((segment, ""));
                self.params
                    .push(Self::param(key, value, segment.contains('='), w, cx));
            }
        }
    }
    fn param(
        key: &str,
        value: &str,
        equals: bool,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Field {
        let mut row = field(key, value, equals, w, cx);
        for input in [&row.key, &row.value] {
            row._changes
                .push(cx.subscribe_in(input, w, |s, _, e: &InputEvent, w, cx| {
                    if matches!(e, InputEvent::Change) {
                        s.write_query(w, cx);
                    }
                }));
        }
        row
    }
    fn write_query(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let (main, fragment) = self
            .last_url
            .split_at(self.last_url.find('#').unwrap_or(self.last_url.len()));
        let mut url = main.split('?').next().unwrap_or_default().to_owned();
        for (ix, row) in self.params.iter().enumerate() {
            url.push(if ix == 0 { '?' } else { '&' });
            url.push_str(&pair(
                &row.key.read(cx).value(),
                &row.value.read(cx).value(),
                row.equals,
            ));
        }
        url.push_str(fragment);
        if url != self.last_url {
            self.last_url = url.clone();
            self.sensitive = false;
            self.url.update(cx, |u, cx| u.set_value(url, w, cx));
        }
        cx.notify();
    }
    pub(super) fn change_rows(
        &mut self,
        remove: Option<usize>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let params = self.request_tab == 0;
        let fields = if params {
            &mut self.params
        } else {
            &mut self.rows
        };
        if let Some(ix) = remove {
            if ix < fields.len() {
                fields.remove(ix);
                // Removing a focused row must leave Tab on a surviving field.
                let next = fields.get(ix).or_else(|| fields.last());
                let target = next.map_or(&self.url, |row| &row.key);
                w.focus(&target.focus_handle(cx), cx);
            }
        } else {
            let row = if params {
                Self::param("", "", true, w, cx)
            } else {
                field("", "", true, w, cx)
            };
            w.focus(&row.key.focus_handle(cx), cx);
            fields.push(row);
            self.scroll[self.request_tab].scroll_to_bottom();
        }
        if params {
            self.write_query(w, cx);
        }
        cx.notify();
    }
    pub(super) fn read_headers(&mut self, fields: Headers, w: &mut Window, cx: &mut Context<Self>) {
        self.rows.clear();
        for (key, values) in fields {
            for value in values {
                self.rows.push(field(&key, &value, true, w, cx));
            }
        }
    }
    fn fields(&self, cx: &App) -> Option<Headers> {
        if self.json {
            return parse_headers(&self.headers.read(cx).value());
        }
        let mut headers = Headers::new();
        for row in &self.rows {
            let name = row.key.read(cx).value();
            let value = row.value.read(cx).value();
            if !valid_replay_header(&name, &value) {
                return None;
            }
            headers
                .entry(name.to_ascii_lowercase())
                .or_default()
                .push(value.to_string());
        }
        Some(headers)
    }
    pub(super) fn toggle_headers(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let Some(fields) = self.fields(cx) else {
            self.reject(
                1,
                self.locale.text("Invalid request header", "请求头无效"),
                w,
                cx,
            );
            return;
        };
        if self.json {
            self.read_headers(fields, w, cx);
        } else {
            self.headers
                .update(cx, |h, cx| h.set_value(display(&fields, true), w, cx));
        }
        self.json = !self.json;
        self.error = None;
        cx.notify();
    }
    pub(super) fn toggle_encoding(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let text = self.body.read(cx).value();
        let value = if self.binary {
            STANDARD
                .decode(text.as_bytes())
                .ok()
                .and_then(|v| String::from_utf8(v).ok())
        } else {
            Some(STANDARD.encode(text.as_bytes()))
        };
        if let Some(value) = value {
            self.body.update(cx, |b, cx| b.set_value(value, w, cx));
            self.binary = !self.binary;
            self.error = None;
        } else {
            self.reject(
                2,
                self.locale
                    .text("Invalid Base64 or UTF-8", "Base64 或 UTF-8 无效"),
                w,
                cx,
            );
        }
        cx.notify();
    }
    pub(super) fn format(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = serde_json::from_str::<Value>(&self.body.read(cx).value())
            .ok()
            .and_then(|v| body::pretty_json(&v).ok())
        {
            self.body.update(cx, |b, cx| b.replace_all(text, w, cx));
            self.error = None;
            w.focus(&self.body.focus_handle(cx), cx);
        } else {
            self.reject(
                2,
                self.locale
                    .text("Invalid or oversized JSON", "JSON 无效或过大"),
                w,
                cx,
            );
        }
        cx.notify();
    }
    fn reject(
        &mut self,
        tab: usize,
        message: &'static str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.error = Some(message);
        if tab < 3 {
            self.request_tab = tab;
        }
        let focus = match tab {
            1 if self.json => self.headers.focus_handle(cx),
            1 => self
                .rows
                .iter()
                .find_map(|row| {
                    let name = row.key.read(cx).value();
                    if !valid_replay_header(&name, "") {
                        Some(row.key.focus_handle(cx))
                    } else if !valid_replay_header(&name, &row.value.read(cx).value()) {
                        Some(row.value.focus_handle(cx))
                    } else {
                        None
                    }
                })
                .unwrap_or_else(|| self.method.focus_handle(cx)),
            2 => self.body.focus_handle(cx),
            4 => self.url.focus_handle(cx),
            _ => self.method.focus_handle(cx),
        };
        w.defer(cx, move |w, cx| w.focus(&focus, cx));
        cx.notify();
    }
    pub(super) fn candidate(
        &self,
        record: &proxy::TrafficRecord,
        edited: bool,
        max: usize,
        cx: &App,
    ) -> Result<(ReplayRequestInput, proxy::RequestRecord), (usize, &'static str)> {
        let l = self.locale;
        let mut input = ReplayRequestInput {
            source_id: record.id.clone(),
            include_sensitive_headers: self.sensitive,
            ..Default::default()
        };
        if edited {
            let method = self.method.read(cx).value().to_string();
            let url = self.url.read(cx).value().to_string();
            if !valid_replay_method(&method) {
                return Err((5, l.text("Invalid HTTP method", "HTTP 方法无效")));
            }
            if !valid_replay_url(&url) {
                return Err((
                    4,
                    l.text(
                        "Use an HTTP(S) URL without user information",
                        "请使用不含用户信息的 HTTP(S) 地址",
                    ),
                ));
            }
            input.method = Some(method);
            input.url = Some(url);
            let fields = self.fields(cx).ok_or((
                1,
                l.text(
                    "Check header names, values and JSON arrays",
                    "请核对请求头名称、值及 JSON 数组",
                ),
            ))?;
            input.headers = Some(
                fields
                    .into_iter()
                    .map(|(k, v)| (k, ReplayHeaderValue::Multi(v)))
                    .collect(),
            );
            let data = self.body.read(cx).value().to_string();
            input.body = Some(if self.binary {
                if STANDARD.decode(&data).is_err() {
                    return Err((2, l.text("Invalid Base64", "Base64 无效")));
                }
                ReplayBodyInput::Base64 { data }
            } else {
                ReplayBodyInput::Text { data }
            });
        }
        let request = replay_preview(record, input.clone(), max).map_err(|_| {
            (
                2,
                if replay_body_incomplete(&record.request) {
                    l.text(
                        "Enter a new, complete, nonempty body within the size limit.",
                        "请填写新的完整非空正文，长度不得超限。",
                    )
                } else {
                    l.text(
                        "Invalid request or body exceeds the capture limit.",
                        "请求无效或正文超过捕获上限。",
                    )
                },
            )
        })?;
        Ok((input, request))
    }
    pub(in crate::inspector::replay) fn prepare(
        &mut self,
        record: &proxy::TrafficRecord,
        edited: bool,
        max: usize,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(ReplayRequestInput, Identity)> {
        let (input, request) = match self.candidate(record, edited, max, cx) {
            Ok(value) => value,
            Err((tab, message)) => {
                self.reject(tab, message, w, cx);
                return None;
            }
        };
        let identity = Identity::from_request(&request)?;
        self.pending = Some(identity.clone());
        self.error = None;
        self.retrying = false;
        self.edited = edited;
        self.phase = if self.sensitive {
            Phase::Confirming
        } else {
            Phase::Sending
        };
        cx.notify();
        Some((input, identity))
    }
}
