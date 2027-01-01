use super::*;
#[cfg(test)]
use gpui_kit::base::TestTextExt as _;
#[cfg(test)]
use gpui_kit::test::TestSupportExt;
use ui::{Glyph, icon_button, unit};

pub(super) mod graphql;

fn history_status(id: &'static str, label: String) -> AnyElement {
    let line = div()
        .id(id)
        .max_w_full()
        .role(Role::Status)
        .aria_label(label.clone())
        .text_xs()
        .child(label);
    #[cfg(test)]
    let line = line.test_support();
    line.into_any_element()
}

fn size_label(body: &proxy::BodyRecord, captured: usize, locale: Locale) -> String {
    let truncated = body.truncated || body.size > captured;
    if !truncated {
        return format!("{captured} B");
    }
    let size = if body.size < captured || (truncated && body.size == captured) {
        locale.text("unknown", "未知").to_owned()
    } else {
        format!("{} B", body.size)
    };
    let mark = locale.text(" · Truncated", " · 已截断");
    match locale {
        Locale::En => format!("Captured {captured} B · Original {size}{mark}"),
        Locale::ZhCn => format!("已捕获 {captured} B · 原长 {size}{mark}"),
    }
}

use std::sync::LazyLock;
static SYNTAX: LazyLock<Result<regex::Regex, regex::Error>> =
    LazyLock::new(|| regex::Regex::new(r#""(?:[^"\\]|\\.)*"|\b(?:true|false|null|[0-9]+)\b"#));
static CODE: LazyLock<Result<regex::Regex, regex::Error>> = LazyLock::new(|| {
    regex::Regex::new(
        r##"(?i)<!--.*?-->|//.*|/\*.*?\*/|"(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*'|</?[a-z!][\w:-]*|[\w-]+\s*[:=]|#[a-f0-9]{3,8}\b|\b(?:async|await|const|function|import|export|from|return|let|var|new|if|else|true|false|null|[0-9]+)\b"##,
    )
});

mod content;
pub(super) mod history;
mod media;
pub(super) use media::Preview as MediaPreview;
pub(super) mod source;
use media::image_preview;

fn protocol(record: &proxy::TrafficRecord, locale: Locale) -> Option<(&'static str, &'static str)> {
    Some(match record.response.as_ref()?.status_code {
        304 => (
            locale.text("304 · Not modified", "304 · 资源未修改"),
            locale.text(
                "No body was transferred. The client can use its cached copy.",
                "本次未传输正文，客户端可使用已缓存的资源。",
            ),
        ),
        100..=199 => (
            locale.text("Informational response", "信息性响应"),
            locale.text(
                "A 1xx response carries no HTTP body.",
                "1xx 响应不携带 HTTP 正文。",
            ),
        ),
        204 => (
            "204 · No Content",
            locale.text(
                "The server completed the request without a body.",
                "服务器已完成请求，未返回正文。",
            ),
        ),
        205 => (
            "205 · Reset Content",
            locale.text(
                "The server asked the client to reset the view. No body was sent.",
                "服务器要求重置视图，未返回正文。",
            ),
        ),
        _ if record.request.method == "HEAD" => (
            "HEAD",
            locale.text(
                "Headers describe the resource. A HEAD response carries no body.",
                "头字段描述资源，HEAD 响应不传输正文。",
            ),
        ),
        _ => return None,
    })
}

fn passthrough_notice(
    record: &proxy::TrafficRecord,
    locale: Locale,
) -> Option<(&'static str, &'static str)> {
    (record.request.method == "CONNECT"
        && record.metadata.inspection_mode == Some(proxy::InspectionMode::TlsPassthrough))
    .then(|| {
        (
            locale.text("TLS pass-through", "TLS 透传"),
            locale.text(
                "This connection was not decrypted, so there is no URL, request or response content.",
                "此连接未解密，因此没有 URL、请求或响应内容。",
            ),
        )
    })
}

fn captured(r: &proxy::TrafficRecord, request: bool, locale: Locale) -> Option<&proxy::BodyRecord> {
    if !request && protocol(r, locale).is_some() {
        return None;
    }
    let body = if request {
        r.request
            .body
            .as_ref()
            .filter(|_| !r.request.body_omitted())
    } else {
        r.response
            .as_ref()
            .filter(|r| !r.body_omitted)
            .and_then(|r| r.body.as_ref())
    };
    body.filter(|b| body::stored_len(b) > 0)
}

fn empty_response(record: &proxy::TrafficRecord, r: &proxy::ResponseRecord) -> bool {
    r.content_length == Some(0)
        || matches!(r.status_code, 100..=199 | 204 | 205 | 304)
        || record.request.method.eq_ignore_ascii_case("HEAD")
}

pub(super) fn preview(
    record: &proxy::TrafficRecord,
    request: bool,
    mode: usize,
    path: &str,
    query: &str,
    page: usize,
    locale: Locale,
) -> body::Page {
    if let Some(notice) = passthrough_notice(record, locale) {
        return body::Page {
            notice: Some(notice),
            ..Default::default()
        };
    }
    if !request && let Some(notice) = protocol(record, locale) {
        let caption = if record
            .response
            .as_ref()
            .is_some_and(|r| matches!(r.status_code, 204 | 205))
        {
            locale.text("Empty body · 0 B", "无正文 · 0 B")
        } else {
            locale.text("Transferred 0 B", "本次传输 0 B")
        };
        return body::Page {
            notice: Some(notice),
            caption: Some(caption.to_owned()),
            ..Default::default()
        };
    }
    let (headers, body, mime, length, omitted) = if request {
        let r = &record.request;
        (
            &r.headers,
            r.body.as_ref(),
            r.content_type.as_deref(),
            r.content_length,
            r.body_omitted(),
        )
    } else if let Some(r) = &record.response {
        (
            &r.headers,
            r.body.as_ref(),
            r.content_type.as_deref(),
            r.content_length,
            r.body_omitted,
        )
    } else {
        return body::Page {
            notice: Some((
                locale.text("No response", "未收到响应"),
                locale.text("No response body is available.", "无可用响应正文。"),
            )),
            ..Default::default()
        };
    };

    let mut view = body::Page::default();
    let Some(data) = body.filter(|_| !omitted) else {
        let empty = if request {
            length == Some(0)
        } else {
            record
                .response
                .as_ref()
                .is_some_and(|r| empty_response(record, r))
        };
        let (state, original) = if omitted {
            let known = body.filter(|b| b.size > 0).map(|b| b.size as u64);
            (
                locale.text("Body not retained", "正文未保留"),
                length.or(known),
            )
        } else if empty {
            (locale.text("Empty body", "正文为空"), Some(0))
        } else {
            (locale.text("Body not captured", "未采集正文"), length)
        };
        let size = original
            .map(|n| format!("{n} B"))
            .unwrap_or_else(|| locale.text("unknown", "未知").into());
        view.caption = Some(format!("{} {size}", locale.text("Original", "原长")));
        view.notice = Some((locale.text("Body", "正文"), state));
        return view;
    };
    content::Format {
        mode,
        path,
        query,
        page,
        locale,
    }
    .render(headers, mime, data)
}

#[derive(Default)]
pub(super) struct Navigation {
    longest_header: Option<usize>,
    longest_line: Option<usize>,
    pub(super) source: Option<source::Layout>,
    pub(super) reflowing: bool,
    pub(super) focus: Option<FocusHandle>,
    reveal: Option<(u64, usize, usize)>,
    pub(super) current: usize,
    pub(super) loading: bool,
    pub(super) scroll: UniformListScrollHandle,
}

fn styled_line(
    page: &body::Page,
    len: usize,
    current: usize,
    ix: usize,
    line: SharedString,
    start: usize,
    cx: &App,
) -> StyledText {
    let palette = ui::palette(cx);
    let mut text = StyledText::new(line.clone());
    let hits = &page.highlights;
    let hit = ix.checked_sub(len.saturating_sub(hits.len()));
    if let Some((hit, range)) = hit.and_then(|n| hits.get(n).map(|range| (n, range))) {
        let range =
            range.start.saturating_sub(start)..range.end.saturating_sub(start).min(line.len());
        if range.is_empty() {
            return text;
        }
        let active = hit == current % body::PAGE;
        text = text.with_highlights([(
            range,
            HighlightStyle {
                color: Some(if active {
                    cx.theme().primary_foreground
                } else {
                    cx.theme().foreground
                }),
                background_color: Some(if active {
                    cx.theme().primary
                } else {
                    palette.search_hit
                }),
                ..Default::default()
            },
        )]);
    } else if let Ok(re) = if page.code { &*CODE } else { &*SYNTAX } {
        text = text.with_highlights(re.find_iter(line.as_ref()).map(|m| {
            (
                m.range(),
                HighlightStyle {
                    color: Some(
                        if line[m.end()..].starts_with(':') || m.as_str().ends_with([':', '=']) {
                            palette.code_key
                        } else if m.as_str().starts_with(['"', '\'']) {
                            palette.code_string
                        } else if m.as_str().starts_with(|ch: char| ch.is_ascii_digit()) {
                            palette.code_number
                        } else {
                            palette.code_literal
                        },
                    ),
                    ..Default::default()
                },
            )
        }))
    }
    text
}

impl Inspector {
    pub(super) fn install_body(
        &mut self,
        request: u64,
        view: body::Page,
        lines: Vec<SharedString>,
        target: usize,
    ) {
        if self.request != request {
            return;
        }
        self.navigation.longest_header = view
            .headers
            .iter()
            .enumerate()
            .max_by_key(|(_, (key, value))| key.len().max(20) + value.len())
            .map(|(ix, _)| ix);
        self.navigation.longest_line = lines
            .iter()
            .enumerate()
            .max_by_key(|(_, line)| line.len())
            .map(|(ix, _)| ix);
        self.lines = lines;
        self.formatted = view;
        self.navigation.current = target.min(self.formatted.hits.saturating_sub(1));
        if let Some((generation, line, byte)) = self.navigation.reveal.take()
            && generation == request
        {
            self.move_to(line, byte, ScrollStrategy::Center);
        } else {
            self.focus_match();
        }
    }

    fn focus_match(&self) {
        let row = if self.formatted.searching && self.formatted.hits > 0 {
            self.lines
                .len()
                .saturating_sub(self.formatted.highlights.len())
                + self.navigation.current % body::PAGE
        } else {
            0
        };
        let byte = self
            .formatted
            .highlights
            .get(self.navigation.current % body::PAGE)
            .map_or(0, |hit| hit.start);
        self.move_to(row, byte, ScrollStrategy::Center);
    }
}

impl Workspace {
    fn change_match(&mut self, forward: bool, w: &Window, cx: &mut Cx) {
        let count = self.ins.formatted.hits;
        if count == 0 {
            return;
        }
        let current = self.ins.navigation.current;
        let target = if forward {
            (current + 1) % count
        } else {
            (current + count - 1) % count
        };
        if target / body::PAGE != self.ins.page {
            self.ins.page = target / body::PAGE;
            self.format_at(w, cx, target);
        } else {
            self.ins.navigation.current = target;
            self.ins.focus_match();
        }
        cx.notify();
    }

    fn matches_bar(&self, cx: &mut Cx) -> Div {
        let page = &self.ins.formatted;
        let position = if page.hits == 0 {
            0
        } else {
            self.ins.navigation.current + 1
        };
        h_flex()
            .gap_1()
            .flex_wrap()
            .when_some(
                page.match_lines
                    .get(self.ins.navigation.current % body::PAGE)
                    .copied(),
                |bar, (line, byte)| {
                    let generation = self.ins.request;
                    bar.child(
                        Button::new("show-source-line")
                            .small()
                            .ghost()
                            .label(format!("{} {line}", self.t("Go to line", "转到行")))
                            .tooltip(self.t("Show this match in context", "在正文中定位此匹配"))
                            .on_click(cx.listener(move |s, _, w, cx| {
                                if generation != s.ins.request {
                                    return;
                                }
                                s.close_find(w, cx);
                                s.ins.navigation.reveal = Some((s.ins.request, line - 1, byte));
                            })),
                    )
                },
            )
            .child(
                icon_button(
                    "match-prev",
                    Glyph::ChevronUp,
                    self.t("Previous match", "上一处"),
                )
                .disabled(page.hits < 2)
                .on_click(cx.listener(|s, _, w, cx| s.change_match(false, w, cx))),
            )
            .child(format!(
                "{position} / {}{}",
                page.hits,
                if page.limited { "+" } else { "" }
            ))
            .child(
                icon_button(
                    "match-next",
                    Glyph::ChevronDown,
                    self.t("Next match", "下一处"),
                )
                .disabled(page.hits < 2)
                .on_click(cx.listener(|s, _, w, cx| s.change_match(true, w, cx))),
            )
    }

    pub(crate) fn find_body(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.route != Route::Proxy {
            return;
        }
        if self.ins.record.is_none() {
            w.push_notification(self.t("Select a session first", "请先选择会话"), cx);
            return;
        }
        self.ins.show_details = true;
        if !matches!(self.ins.tab, 1 | 2) {
            self.select_detail_tab(2, w, cx);
        }
        if self
            .ins
            .record
            .as_ref()
            .and_then(|r| r.as_proxy())
            .and_then(|r| captured(r, self.ins.tab == 1, self.locale()))
            .is_none()
        {
            cx.notify();
            return;
        }
        // Search the captured bytes when the preview has no source text.
        if self.ins.formatted.image.is_some() && !self.ins.formatted.code {
            self.ins.mode = 2;
            self.ins.page = 0;
            self.format(w, cx);
        }
        self.ins.show_find = true;
        self.ins.headers_open = false;
        self.find.update(cx, |q, cx| q.focus(w, cx));
        cx.notify();
    }

    fn close_find(&mut self, w: &mut Window, cx: &mut Cx) {
        self.ins.show_find = false;
        self.find.update(cx, |q, cx| q.set_value("", w, cx));
        self.ins.page = 0;
        self.format(w, cx);
        w.focus(&self.find_button, cx);
        cx.notify();
    }

    pub(crate) fn find_event(
        &mut self,
        _: &Entity<InputState>,
        event: &InputEvent,
        w: &mut Window,
        cx: &mut Cx,
    ) {
        if self.route != Route::Proxy || !self.ins.show_find || !matches!(self.ins.tab, 1 | 2) {
            return;
        }
        match event {
            InputEvent::Change => {
                self.ins.path.clear();
                self.ins.page = 0;
                self.format(w, cx);
            }
            InputEvent::PressEnter { shift, .. } => self.change_match(!shift, w, cx),
            _ => {}
        }
    }

    pub(super) fn body_view(
        &self,
        frame: Div,
        short: bool,
        width: Pixels,
        w: &Window,
        cx: &mut Cx,
    ) -> AnyElement {
        use gpui_kit::base::ElementExt as _;
        use gpui_kit::component::scroll::{Scrollbar, ScrollbarMode};
        let card = || {
            v_flex()
                .min_h_0()
                .min_w_0()
                .bg(cx.theme().background)
                .overflow_hidden()
        };
        let mut extended_caption = false;
        #[cfg(test)]
        let mut pane = card().id("response-detail-pane").test_support().flex_1();
        #[cfg(not(test))]
        let mut pane = card().flex_1();

        if let Some(r) = self.ins.record.as_ref().and_then(|r| r.as_proxy()) {
            if matches!(self.ins.tab, 1 | 2) {
                let protocol_only = self.ins.tab == 2 && protocol(r, self.locale()).is_some();
                let body = captured(r, self.ins.tab == 1, self.locale());
                let count = self.ins.formatted.headers.len();
                let open = self.ins.headers_open;
                let label = format!(
                    "{} ({count})",
                    if open {
                        self.t("Hide headers", "收起头字段")
                    } else {
                        self.t("Headers", "头字段")
                    }
                );
                let toggle = Button::new("toggle-headers")
                    .small()
                    .ghost()
                    .h_8()
                    .label(label)
                    .tooltip(if open {
                        self.t("Hide headers", "收起头字段")
                    } else {
                        self.t("Show headers", "展开头字段")
                    })
                    .aria_expanded(open)
                    .selected(open)
                    .toggled(open)
                    .on_click(cx.listener(|s, _, w, cx| {
                        if s.ins.show_find {
                            s.close_find(w, cx);
                        }
                        s.ins.headers_open = !s.ins.headers_open;
                        cx.notify();
                    }));
                extended_caption = self.ins.formatted.image.is_some()
                    || (body.is_some()
                        && (width < w.rem_size() * 27.
                            || self
                                .ins
                                .formatted
                                .caption
                                .as_ref()
                                .is_some_and(|label| label.len() > 16)))
                    || body.is_some_and(|b| b.truncated || b.size > body::stored_len(b));
                let size = self
                    .ins
                    .formatted
                    .caption
                    .as_deref()
                    .filter(|_| !extended_caption);
                const MODES: [&str; 4] = ["Pretty", "Raw", "Hex", "JSON"];
                let mode = self.ins.mode;
                let owner = cx.weak_entity();
                let epoch = self.ins.selection_epoch;
                let tab = self.ins.tab;
                let json_disabled = body.is_none_or(|b| {
                    b.truncated || b.size > body::LIMIT || body::stored_len(b) > body::LIMIT
                });
                let format = Button::new("body-format")
                    .small()
                    .h_8()
                    .label(MODES[mode])
                    .disabled(body.is_none())
                    .tooltip(if body.is_some() {
                        self.t("Choose body format", "选择正文格式")
                    } else {
                        self.t("No captured bytes to format", "没有可格式化的采集字节")
                    })
                    .accessibility_label(self.t("Body format", "正文格式"));
                let format = if body.is_none() {
                    format.into_any_element()
                } else {
                    ui::dropdown(format, &self.menu_focus.format, move |mut menu, _, _| {
                        for (ix, name) in MODES.iter().enumerate() {
                            let owner = owner.clone();
                            menu = menu.item(
                                PopupMenuItem::new(*name)
                                    .checked(ix == mode)
                                    .disabled(ix == 3 && json_disabled)
                                    .on_click(move |_, w, cx| {
                                        if let Some(owner) = owner.upgrade() {
                                            owner.update(cx, |s, cx| {
                                                if s.ins.selection_epoch != epoch
                                                    || s.ins.tab != tab
                                                {
                                                    return;
                                                }
                                                s.ins.mode = ix;
                                                s.ins.path.clear();
                                                s.ins.page = 0;
                                                s.format(w, cx);
                                                cx.notify();
                                            });
                                        }
                                    }),
                            );
                        }
                        menu
                    })
                    .into_any_element()
                };
                let mut modes = h_flex()
                    .flex_shrink_0()
                    .px_2()
                    .gap_1()
                    .h(unit(if short { 32. } else { 44. }))
                    .bg(cx.theme().title_bar)
                    .border_b_1()
                    .border_color(cx.theme().border)
                    .child(toggle);
                let mut copies = h_flex().gap_1();
                for (kind, en, zh) in [
                    (0, "Copy headers", "复制头部"),
                    (1, "Copy body", "复制正文"),
                    (2, "Copy hex", "复制十六进制"),
                ] {
                    let copy = icon_button(
                        en,
                        if kind == 2 {
                            Glyph::Binary
                        } else if kind == 1 {
                            Glyph::Clipboard
                        } else {
                            Glyph::Copy
                        },
                        self.t(en, zh),
                    )
                    .disabled(if kind == 0 {
                        count == 0
                    } else {
                        body.is_none_or(|b| {
                            body::stored_len(b) > body::LIMIT
                                || b.truncated
                                || b.size != body::stored_len(b)
                        })
                    })
                    .on_click(cx.listener(move |s, _, w, cx| {
                        let Some(record) = s.ins.record.clone() else {
                            return;
                        };
                        let request = s.ins.tab == 1;
                        let locale = s.locale();
                        let generation = s.ins.request;
                        s.run(
                            w,
                            cx,
                            async move { Ok(content::clipboard(&record, request, kind, locale)) },
                            move |s, result, w, cx| {
                                if generation != s.ins.request
                                    || s.replaying()
                                    || s.in_network_tool()
                                {
                                    return;
                                }
                                match result {
                                    Ok(text) => {
                                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                                        s.proxy_feedback(s.t("Copied", "已复制"), w, cx);
                                    }
                                    Err(error) => {
                                        s.failure(s.t("Copy failed", "复制失败"), error, w, cx)
                                    }
                                }
                            },
                        );
                    }));
                    if kind == 0 {
                        if open {
                            modes = modes.child(copy).child(
                                icon_button(
                                    "full-headers",
                                    Glyph::Maximize,
                                    self.t("View full headers…", "查看完整头字段…"),
                                )
                                .disabled(count == 0)
                                .on_click(cx.listener(
                                    |s, _, w, cx| {
                                        let text = s
                                            .ins
                                            .formatted
                                            .headers
                                            .iter()
                                            .map(|(k, v)| format!("{k}: {v}"))
                                            .collect::<Vec<_>>()
                                            .join("\r\n");
                                        let label = if s.ins.tab == 1 {
                                            s.t("Request headers", "请求头")
                                        } else {
                                            s.t("Response headers", "响应头")
                                        };
                                        s.inspect_text(label, text, w, cx);
                                    },
                                )),
                            );
                        }
                    } else {
                        copies = copies.child(copy);
                    }
                }
                modes = modes
                    .child(div().w_px().h_4().mx_1().bg(cx.theme().border))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(cx.theme().muted_foreground)
                            .font_family(cx.theme().mono_font_family.clone())
                            .text_xs()
                            .children(size.map(str::to_owned)),
                    )
                    .when(!protocol_only, |bar| {
                        bar.when(
                            body.is_some()
                                && self.ins.navigation.source.is_some()
                                && (!self.ins.formatted.offer_hex
                                    || self.ins.formatted.code
                                    || body.is_some_and(|b| b.truncated)),
                            |bar| {
                                let on = self.ins.wrapping();
                                bar.child(
                                    button("body-wrap", self.t("Wrap", "换行"))
                                        .selected(on)
                                        .toggled(on)
                                        .tooltip(self.t(
                                            "Soft wrap · When off, focus the body and use ⌘← / ⌘→",
                                            "软换行 · 关闭后聚焦正文，按 ⌘← / ⌘→ 到行首或行尾",
                                        ))
                                        .on_click(cx.listener(|s, _, _, cx| {
                                            let anchor = s.ins.source_anchor();
                                            let side = usize::from(s.ins.tab == 2);
                                            s.ins.no_wrap[side] = !s.ins.no_wrap[side];
                                            s.ins.restore_anchor(anchor);
                                            cx.notify();
                                        })),
                                )
                            },
                        )
                        .child(format)
                        .child(
                            icon_button(
                                "toggle-find",
                                Glyph::Search,
                                self.t("Find in body · ⇧⌘F", "查找正文 · ⇧⌘F"),
                            )
                            .disabled(body.is_none())
                            .track_focus(&self.find_button)
                            .selected(self.ins.show_find)
                            .on_click(cx.listener(|s, _, w, cx| {
                                if s.ins.show_find {
                                    s.close_find(w, cx)
                                } else {
                                    s.find_body(w, cx)
                                }
                            })),
                        )
                        .child(copies)
                    });
                pane = pane.child(modes.on_prepaint(Self::protect_body_tools));
                if open {
                    let headers = uniform_list(
                        format!("headers-{}-{tab}", self.ins.selected),
                        count,
                        cx.processor(move |s, range: std::ops::Range<usize>, _, cx| {
                            range
                                .map(|ix| {
                                    let (key, value) = &s.ins.formatted.headers[ix];
                                    let tooltip = format!("{key}: {value}");
                                    h_flex()
                                        .id(("http-header", ix))
                                        .whitespace_nowrap()
                                        .min_w_full()
                                        .h(unit(if short { 21. } else { 28. }))
                                        .px_3()
                                        .gap_2()
                                        .border_b_1()
                                        .border_color(cx.theme().border.opacity(0.5))
                                        .font_family(cx.theme().mono_font_family.clone())
                                        .text_xs()
                                        .child(
                                            div()
                                                .min_w(unit(140.))
                                                .flex_shrink_0()
                                                .text_color(cx.theme().muted_foreground)
                                                .child(key.clone()),
                                        )
                                        .child(div().flex_shrink_0().child(value.clone()))
                                        .tooltip(move |w, cx| {
                                            gpui_kit::component::tooltip::Tooltip::new(
                                                tooltip.clone(),
                                            )
                                            .build(w, cx)
                                        })
                                })
                                .collect()
                        }),
                    )
                    .with_width_from_item(self.ins.navigation.longest_header)
                    .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
                    .w_full()
                    .h(unit(if short { 21. } else { 28. })
                        * count.clamp(1, if short { 3 } else { 4 }) as f32);
                    if count > 0 {
                        pane = pane.child(div().flex_shrink_0().child(headers));
                    } else {
                        pane = pane.child(
                            div()
                                .px_3()
                                .text_xs()
                                .child(self.t("No headers", "暂无头部字段")),
                        );
                    }
                }
                pane = pane.when(self.ins.show_find, |v| {
                    v.child(
                        h_flex()
                            .capture_action(cx.listener(
                                |s, _: &gpui_kit::component::input::Escape, w, cx| {
                                    s.close_find(w, cx);
                                    cx.stop_propagation();
                                },
                            ))
                            .px_2()
                            .h_8()
                            .gap_1()
                            .flex_shrink_0()
                            .border_b_1()
                            .border_color(cx.theme().border.opacity(0.6))
                            .child(
                                div().flex_1().min_w_0().child(
                                    crate::ui::field(&self.find, 31., cx)
                                        .id("body-query")
                                        .small()
                                        .aria_label(self.t("Search body", "搜索正文"))
                                        .cleanable(true),
                                ),
                            )
                            .child(
                                icon_button(
                                    "find",
                                    Glyph::Search,
                                    self.t("Search body", "搜索正文"),
                                )
                                .on_click(cx.listener(
                                    |s, _, w, cx| {
                                        s.ins.path.clear();
                                        s.ins.page = 0;
                                        s.format(w, cx)
                                    },
                                )),
                            )
                            .when(short && self.ins.formatted.searching, |bar| {
                                bar.child(self.matches_bar(cx).text_xs())
                            }),
                    )
                });
            }
            if self.ins.formatted.searching && (!short || !self.ins.show_find) {
                pane = pane.child(self.matches_bar(cx));
            }
            let tree = matches!(self.ins.tab, 1 | 2)
                && self.ins.mode == 3
                && self.ins.formatted.notice.is_none();
            if (tree && !self.ins.formatted.searching) || self.ins.tab == 5 {
                let mut nav = h_flex();
                if tree {
                    nav = nav.child(
                        button("up", "↑")
                            .disabled(self.ins.path.is_empty())
                            .on_click(cx.listener(|s, _, w, cx| {
                                if let Some(ix) = s.ins.path.rfind('/') {
                                    s.ins.path.truncate(ix)
                                }
                                s.ins.page = 0;
                                s.format(w, cx)
                            })),
                    );
                }
                nav =
                    nav.child(button("prev", "‹").disabled(self.ins.page == 0).on_click(
                        cx.listener(|s, _, w, cx| {
                            s.ins.page = s.ins.page.saturating_sub(1);
                            s.format(w, cx)
                        }),
                    ))
                    .child((self.ins.page + 1).to_string())
                    .child(
                        button("next", "›")
                            .disabled(!self.ins.formatted.more)
                            .on_click(cx.listener(|s, _, w, cx| {
                                s.ins.page += 1;
                                s.format(w, cx)
                            })),
                    );
                if tree {
                    nav = nav.child(div().flex_1().truncate().child(self.ins.path.clone()));
                }
                pane = pane.child(nav);
            }
        }
        if self.ins.navigation.loading {
            pane = pane.child(
                div()
                    .p_3()
                    .text_color(cx.theme().muted_foreground)
                    .child(self.t("Loading…", "正在加载…")),
            );
        }
        if self.ins.tab == 2
            && let Some(original) = self.ins.back_to_304.as_ref()
        {
            let pair = format!(
                "{} · #{} · 200\n{} · #{} · 304",
                self.t("Earlier body", "历史正文"),
                self.ins.selected,
                self.t("Back to", "返回"),
                original.id
            );
            let evidence = self.ins.history_evidence.map(|e| e.text(self.locale()));
            let recheck = self.ins.history_report.map(|report| {
                format!(
                    "{} · {}",
                    self.t("Click recheck", "点击复查"),
                    report.recheck.text(self.locale())
                )
            });
            let request = self.ins.request;
            let epoch = self.ins.selection_epoch;
            let captured_at = self
                .ins
                .record
                .as_ref()
                .and_then(|r| r.as_proxy())
                .map(|r| r.timing.start_time)
                // HTTP dates are defined through year 9999. Imports may carry invalid timestamps.
                .filter(|ms| (1..253_402_300_800_000).contains(ms))
                .and_then(|ms| std::time::UNIX_EPOCH.checked_add(Duration::from_millis(ms)))
                .map(httpdate::fmt_http_date);
            pane = pane.child(
                h_flex()
                    .flex_shrink_0()
                    .px_2()
                    .gap_2()
                    .flex_wrap()
                    .items_center()
                    .child(
                        icon_button(
                            "return-304",
                            Glyph::ArrowLeft,
                            self.t("Back to 304", "返回 304"),
                        )
                        .on_click(cx.listener(move |s, _, w, cx| {
                            if epoch == s.ins.selection_epoch && request == s.ins.request {
                                s.return_to_304(w, cx);
                            }
                        })),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .text_xs()
                            .child(history_status("history-return-ids", pair))
                            .when_some(evidence, |v, text| {
                                v.child(history_status("history-evidence", text))
                            })
                            .when_some(recheck, |v, text| {
                                v.child(history_status("history-recheck", text))
                            })
                            .when_some(captured_at, |v, date| {
                                v.child(div().text_color(cx.theme().muted_foreground).child(date))
                            }),
                    ),
            );
        }
        if let Some((title, description)) = self.ins.formatted.notice {
            let mut note = v_flex()
                .p_3()
                .gap_2()
                .items_start()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                .child(div().w_full().child(description));
            if self.ins.tab == 2
                && let Some(report) = self.ins.history_report
                && self
                    .ins
                    .record
                    .as_deref()
                    .and_then(TrafficRecord::as_proxy)
                    .and_then(|r| r.response.as_ref())
                    .is_some_and(|r| r.status_code == 304)
            {
                let request = self.ins.request;
                let sequence = self.ins.history_sequence;
                let focus = self.ins.history_focus.as_ref();
                let retrying = self.ins.history_retry == Some(sequence);
                let linked = self.ins.formatted.previous.is_some();
                if let Some(id) = self.ins.formatted.previous.clone() {
                    let target = format!("#{id} · 200");
                    let label = if self.ins.history_changed {
                        self.t(
                            "Candidate changed or busy · check again",
                            "候选已变化或正忙，重新核对",
                        )
                    } else {
                        self.t("View earlier 200 response", "查看历史 200 响应")
                    };
                    note = note.child(
                        h_flex()
                            .w_full()
                            .flex_wrap()
                            .gap_1()
                            .child(
                                Button::new("previous-response")
                                    .small()
                                    .outline()
                                    .label(label)
                                    .when_some(focus, |button, focus| button.track_focus(focus))
                                    .on_click(cx.listener(move |s, _, w, cx| {
                                        s.open_previous_response(id.clone(), request, w, cx);
                                    })),
                            )
                            .child(history_status("history-target-id", target)),
                    );
                    if !self.ins.history_changed
                        && let Some(evidence) = self.ins.history_evidence
                    {
                        note = note.child(history_status(
                            "history-match-evidence",
                            evidence.text(self.locale()),
                        ));
                    }
                } else if report.recheck != history::Counts::default() && report.recheck.failed == 0
                {
                    // Retain the existing capture advice for a disappeared or mismatched link.
                    let hint_text = self.t(
                        "No verified earlier response. Disable browser caching and reload to capture the body.",
                        "未找到可确认的历史响应。可禁用浏览器缓存后重新加载，以采集正文。",
                    );
                    let hint = div()
                        .id("previous-response-recovery-hint")
                        .role(Role::Status)
                        .aria_label(hint_text)
                        .w_full()
                        .text_color(cx.theme().muted_foreground)
                        .child(hint_text);
                    #[cfg(test)]
                    let hint = hint.test_support().test_text(hint_text);
                    note = note.child(hint);
                }
                let retry = !linked && report.retryable();
                let status = if retrying {
                    self.t("Checking stored responses…", "正在核对已存响应…")
                        .to_owned()
                } else if self.ins.history_changed {
                    let mut changed = report;
                    changed.changed = true;
                    changed.text(self.locale(), false)
                } else {
                    report.text(self.locale(), linked)
                };
                let status_row = div()
                    .id("history-scope")
                    .role(Role::Status)
                    .aria_label(status.clone())
                    .w_full()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .when_some(focus.filter(|_| !linked && !retry), |row, focus| {
                        row.track_focus(focus).focus(|v| v.bg(cx.theme().accent))
                    })
                    .child(status);
                #[cfg(test)]
                let status_row = status_row.test_support();
                note = note.child(status_row);
                if retry {
                    note = note.child(
                        Button::new("retry-history")
                            .small()
                            .outline()
                            .label(if retrying {
                                self.t("Checking…", "正在核对…")
                            } else {
                                self.t("Retry lookup", "重试查找")
                            })
                            .when_some(focus, |button, focus| button.track_focus(focus))
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.retry_history(request, sequence, w, cx)
                            })),
                    );
                }
            }
            let detail_scroll_area = note
                .flex_1()
                .min_h_0()
                .id("response-detail-scroll")
                .track_scroll(&self.ins.response_scroll);
            #[cfg(test)]
            let detail_scroll = detail_scroll_area
                .test_support()
                .overflow_y_scroll()
                .vertical_scrollbar(&self.ins.response_scroll);
            #[cfg(not(test))]
            let detail_scroll = detail_scroll_area
                .overflow_y_scroll()
                .vertical_scrollbar(&self.ins.response_scroll);
            pane = pane.child(detail_scroll);
            return frame.child(pane).into_any_element();
        }
        if self.ins.formatted.offer_hex {
            let request = self.ins.request;
            pane = pane.child(h_flex().px_2().child(
                button("view-hex", self.t("View Hex", "查看 Hex")).on_click(cx.listener(
                    move |s, _, w, cx| {
                        if request != s.ins.request {
                            return;
                        }
                        s.ins.mode = 2;
                        s.ins.path.clear();
                        s.ins.page = 0;
                        if s.ins.show_find {
                            s.close_find(w, cx)
                        } else {
                            s.format(w, cx)
                        }
                        cx.notify();
                    },
                )),
            ));
        }
        if let Some(e) = &self.ins.formatted.error {
            pane = pane.child(
                div()
                    .px_3()
                    .py_1()
                    .text_color(cx.theme().danger)
                    .child(e.clone()),
            )
        }
        if self
            .ins
            .navigation
            .source
            .as_ref()
            .is_some_and(|layout| layout.limited)
        {
            pane = pane.child(div().text_xs().px_2().child(self.t(
                "Display limit reached. Search to narrow results.",
                "已达显示上限，请使用搜索缩小范围。",
            )));
        }
        let compact_image =
            short && self.ins.formatted.image.is_some() && self.ins.navigation.source.is_some();
        if let Some(image) = &self.ins.formatted.image
            && !(self.ins.formatted.searching
                || (short && (self.ins.show_find || self.ins.headers_open)))
        {
            let source = !self.ins.lines.is_empty() || self.ins.formatted.searching;
            pane = pane.child(
                v_flex()
                    .min_h_0()
                    .when_else(
                        source,
                        |v| {
                            if short {
                                v.h(unit(42.)).p_1()
                            } else if width < w.rem_size() * 36. {
                                v.h(unit(112.)).p_2()
                            } else {
                                v.h(unit(164.)).p_2()
                            }
                        },
                        |v| v.flex_1().p_2(),
                    )
                    .when(compact_image, |v| {
                        v.relative().child(
                            div()
                                .absolute()
                                .left_3()
                                .top_1()
                                .text_xs()
                                .max_w(width / 3.)
                                .truncate()
                                .text_color(cx.theme().muted_foreground)
                                .children(self.ins.formatted.caption.clone()),
                        )
                    })
                    .child(media::Preview {
                        request: self.ins.request,
                        image: image.clone(),
                        locale: self.locale(),
                    }),
            );
        }
        let source = self.ins.navigation.source.as_ref();
        let count = source.map_or_else(
            || self.ins.lines.len() + self.ins.formatted.nodes.len(),
            |layout| layout.count(self.ins.wrapping()),
        );
        let horizontal = self.ins.mode == 2
            || (!self.ins.wrapping() && source.is_some_and(|layout| layout.overflows()));
        let rows = uniform_list(
            "body",
            count,
            cx.processor(|s, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|ix| {
                        if let Some(layout) = &s.ins.navigation.source {
                            layout.row(ix, &s.ins, cx)
                        } else if let Some(line) = s.ins.lines.get(ix) {
                            let text = styled_line(
                                &s.ins.formatted,
                                s.ins.lines.len(),
                                s.ins.navigation.current,
                                ix,
                                line.clone(),
                                0,
                                cx,
                            );
                            #[cfg(test)]
                            let text = text.test_text(line.clone());
                            h_flex()
                                .h(unit(21.))
                                .line_height(unit(21.))
                                .font_family(cx.theme().mono_font_family.clone())
                                .px_3()
                                .text_size(unit(13.))
                                .whitespace_nowrap()
                                .child(text)
                                .into_any_element()
                        } else {
                            let (path, label) =
                                s.ins.formatted.nodes[ix - s.ins.lines.len()].clone();
                            Button::new(SharedString::from(format!("node-{path}")))
                                .small()
                                .ghost()
                                .selected(
                                    s.ins.formatted.searching
                                        && ix - s.ins.lines.len()
                                            == s.ins.navigation.current % body::PAGE,
                                )
                                .label(label)
                                .on_click(cx.listener(move |s, _, w, cx| {
                                    if s.ins.formatted.searching {
                                        s.find.update(cx, |q, cx| q.set_value("", w, cx));
                                    }
                                    s.ins.path = path.clone();
                                    s.ins.page = 0;
                                    s.format(w, cx)
                                }))
                                .into_any_element()
                        }
                    })
                    .collect()
            }),
        )
        .flex_1()
        .min_h_0()
        .when(horizontal, |list| list.pb_3())
        .with_width_from_item(if source.is_some() {
            None
        } else {
            self.ins.navigation.longest_line
        })
        .track_scroll(&self.ins.navigation.scroll)
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained);
        let rows = if matches!(self.ins.tab, 1 | 2) && self.ins.mode != 3 {
            let scroll = &self.ins.navigation.scroll;
            v_flex()
                .id("body-source")
                .test_support()
                // A resizable pane can be narrower than its requested size,
                // including while its divider is moving. Trust actual bounds.
                .on_prepaint(cx.processor(|s, bounds: Bounds<Pixels>, w, cx| {
                    if bounds.size.width > Pixels::ZERO {
                        s.reflow(source::Metrics::new(bounds.size.width, w, cx), w, cx);
                    }
                }))
                .when_some(self.ins.navigation.focus.as_ref(), |pane, focus| {
                    pane.track_focus(focus)
                })
                .focus(|v| v.border_color(cx.theme().ring))
                .border_2()
                .border_color(cx.theme().background)
                .on_key_down(cx.listener(Self::source_keys))
                .flex_1()
                .min_h_0()
                .min_w_0()
                .relative()
                .child(rows)
                .child(Scrollbar::new(scroll).mode(ScrollbarMode::Always))
                .into_any_element()
        } else {
            rows.into_any_element()
        };
        let caption = self
            .ins
            .formatted
            .caption
            .clone()
            .filter(|_| extended_caption && !compact_image);
        let content = pane
            .when(count > 0, |v| v.child(rows))
            .when_some(caption, |v, label| {
                v.child(
                    div()
                        .flex_shrink_0()
                        .text_size(unit(10.5))
                        .text_color(cx.theme().muted_foreground)
                        .px_3()
                        .py_1()
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .child(label),
                )
            });
        frame.child(content).into_any_element()
    }
}

#[cfg(test)]
mod tests;
