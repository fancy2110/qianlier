use super::*;
use ui::{Glyph, icon_button, unit};

pub(super) mod graphql;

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

fn image_preview(bytes: &[u8], mime: &str) -> Option<Arc<RenderImage>> {
    use image::{ColorType, DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
    if bytes.len() > body::LIMIT {
        return None;
    }
    let format = image::guess_format(bytes).ok()?;
    if !matches!(
        format,
        ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Gif | ImageFormat::WebP
    ) || ImageFormat::from_mime_type(mime) != Some(format)
    {
        return None;
    }
    let mut reader = ImageReader::with_format(std::io::Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(32 * 1024 * 1024);
    reader.limits(limits.clone());
    let mut decoder = reader.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    // ImageReader::decode budgets the source buffer only. Conversion to
    // RGBA can keep that buffer live alongside a larger destination.
    limits.reserve(decoder.total_bytes()).ok()?;
    if decoder.color_type() != ColorType::Rgba8 {
        limits
            .reserve_buffer(width, height, ColorType::Rgba8)
            .ok()?;
    }
    decoder.set_limits(limits).ok()?;
    let mut pixels = DynamicImage::from_decoder(decoder).ok()?.into_rgba8();
    // GPUI textures use BGRA. Only the first raster frame reaches the renderer.
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new([image::Frame::new(pixels)])))
}

fn empty_response(record: &proxy::TrafficRecord, r: &proxy::ResponseRecord) -> bool {
    r.content_length == Some(0)
        || matches!(r.status_code, 204 | 205 | 304)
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
            text: locale.text("No response", "未收到响应").into(),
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
            (locale.text("Body unavailable", "正文不可用"), length)
        };
        let size = original
            .map(|n| format!("{n} B"))
            .unwrap_or_else(|| locale.text("unknown", "未知").into());
        view.text = format!("{state} · {} {size}", locale.text("Original", "原长"));
        return view;
    };
    let mime = mime
        .filter(|value| !value.trim().is_empty())
        .or_else(|| {
            headers
                .iter()
                .find(|(key, _)| key.eq_ignore_ascii_case("content-type"))?
                .1
                .first()
                .map(String::as_str)
        })
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let image = mode == 0 && mime.starts_with("image/");
    let stored = body::stored_len(data);
    if image && stored > body::LIMIT {
        view.error = Some(
            locale
                .text("Image > 2 MiB. Use Hex.", "图片超过 2 MiB，请查看 Hex。")
                .into(),
        );
        view.text = format!("{}\n", size_label(data, stored, locale));
        return view;
    }
    let bytes = match body::bytes(data) {
        Ok(bytes) => bytes,
        Err(_) => {
            view.error = Some(locale.text("Invalid body encoding", "正文编码损坏").into());
            return view;
        }
    };
    let mut label = size_label(data, bytes.len(), locale);
    if bytes.is_empty() {
        view.text = if data.truncated || data.size > 0 {
            locale.text("No bytes retained", "未保留正文字节")
        } else {
            locale.text("Empty body", "正文为空")
        }
        .into();
    } else if image {
        if !data.truncated && data.size == bytes.len() {
            view.image = image_preview(&bytes, &mime);
        }
        if let Some(image) = &view.image {
            let size = image.size(0);
            label = format!("{mime} · {} × {} · {label}", size.width.0, size.height.0);
        } else {
            view.error = Some(
                locale
                    .text("Image unavailable. Use Hex.", "无法预览图片，请查看 Hex。")
                    .into(),
            );
        }
    } else if mode == 0 && std::str::from_utf8(&bytes).is_err() {
        view.text = locale
            .text(
                "Binary body. Open Hex to inspect bytes.",
                "二进制正文，请切换到 Hex 查看字节。",
            )
            .into();
    } else {
        view = body::format_bytes(data, &bytes, mode, path, query, page).unwrap_or_else(|error| {
            body::Page {
                error: Some(error),
                ..Default::default()
            }
        });
    }
    view.text = format!("{label}\n{}", view.text);
    view
}

#[derive(Default)]
pub(super) struct Navigation {
    longest_header: Option<usize>,
    longest_line: Option<usize>,
    pub(super) current: usize,
    pub(super) scroll: UniformListScrollHandle,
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
        self.focus_match();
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
        self.navigation
            .scroll
            .scroll_to_item_strict(row, ScrollStrategy::Center);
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

    fn matches_bar(&self, short: bool, cx: &mut Cx) -> Div {
        let page = &self.ins.formatted;
        let position = if page.hits == 0 {
            0
        } else {
            self.ins.navigation.current + 1
        };
        h_flex()
            .gap_1()
            .flex_wrap()
            .child(
                if short {
                    icon_button(
                        "match-prev",
                        Glyph::ChevronUp,
                        self.t("Previous match", "上一处"),
                    )
                } else {
                    button("match-prev", self.t("Previous match", "上一处"))
                }
                .disabled(page.hits < 2)
                .on_click(cx.listener(|s, _, w, cx| s.change_match(false, w, cx))),
            )
            .child(format!(
                "{position} / {}{}",
                page.hits,
                if page.limited { "+" } else { "" }
            ))
            .child(
                if short {
                    icon_button(
                        "match-next",
                        Glyph::ChevronDown,
                        self.t("Next match", "下一处"),
                    )
                } else {
                    button("match-next", self.t("Next match", "下一处"))
                }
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

    pub(super) fn body_view(&self, frame: Div, short: bool, cx: &mut Cx) -> AnyElement {
        let card = || {
            v_flex()
                .min_h_0()
                .min_w_0()
                .bg(cx.theme().background)
                .overflow_hidden()
        };
        let mut extended_caption = false;
        let mut pane = card().flex_1();
        use gpui_kit::component::menu::DropdownMenu;
        use std::sync::LazyLock;
        if let Some(r) = self.ins.record.as_ref().and_then(|r| r.as_proxy()) {
            if matches!(self.ins.tab, 1 | 2) {
                let body = if self.ins.tab == 1 {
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
                let count = self.ins.formatted.headers.len();
                let open = self.ins.headers_open;
                let label = format!("{} {count}", self.t("Headers", "头字段"));
                let toggle = Button::new("toggle-headers")
                    .small()
                    .ghost()
                    .px_1()
                    .label(label)
                    .icon(ui::icon(if open {
                        Glyph::ChevronUp
                    } else {
                        Glyph::ChevronDown
                    }))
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
                let format = button("body-format", MODES[mode])
                    .icon(ui::icon(Glyph::ChevronDown))
                    .px_1()
                    .accessibility_label(self.t("Body format", "正文格式"))
                    .dropdown_menu_with_anchor(Anchor::TopRight, move |mut menu, _, _| {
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
                    });
                let mut modes = h_flex()
                    .flex_shrink_0()
                    .px_2()
                    .gap_1()
                    .h(unit(if short { 32. } else { 36. }))
                    .bg(cx.theme().sidebar)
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
                        body.is_none()
                    })
                    .on_click(cx.listener(move |s, _, w, cx| {
                        let Some(record) = s.ins.record.clone() else {
                            return;
                        };
                        let request = s.ins.tab == 1;
                        let generation = s.ins.request;
                        s.run(
                            w,
                            cx,
                            async move {
                                let r = record.as_proxy().ok_or("Session expired")?;
                                let (headers, body) = if request {
                                    (&r.request.headers, r.request.body.as_ref())
                                } else {
                                    let res = r.response.as_ref().ok_or("No response")?;
                                    (&res.headers, res.body.as_ref())
                                };
                                if kind == 0 {
                                    return Ok(headers
                                        .iter()
                                        .flat_map(|(k, vs)| {
                                            vs.iter().map(move |v| format!("{k}: {v}"))
                                        })
                                        .collect::<Vec<_>>()
                                        .join("\r\n"));
                                }
                                let bytes = body::bytes(body.ok_or("No body")?)?;
                                if kind == 2 {
                                    return Ok(body::hex(&bytes));
                                }
                                String::from_utf8(bytes)
                                    .map_err(|_| "Binary data. Use Copy hex.".to_string())
                            },
                            move |s, text, _, cx| {
                                if generation != s.ins.request {
                                    return;
                                }
                                cx.write_to_clipboard(ClipboardItem::new_string(text));
                                s.proxy_feedback(s.t("Copied", "已复制"), cx)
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
                    .child(format)
                    .child(
                        icon_button(
                            "toggle-find",
                            Glyph::Search,
                            self.t("Find in body · ⇧⌘F", "查找正文 · ⇧⌘F"),
                        )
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
                    .child(copies);
                pane = pane.child(modes);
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
                                    Input::new(&self.find)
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
                                bar.child(self.matches_bar(true, cx).text_xs())
                            }),
                    )
                });
            }
            if self.ins.formatted.searching && (!short || !self.ins.show_find) {
                pane = pane.child(self.matches_bar(short, cx));
            }
            let tree = matches!(self.ins.tab, 1 | 2) && self.ins.mode == 3;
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
                } else if r.ws_frames.is_empty() && r.ws_frame.is_none() {
                    nav = nav.child(self.t("No stored frames", "没有已记录的帧"));
                }
                pane = pane.child(nav);
            }
        }
        if let Some(e) = &self.ins.formatted.error {
            pane = pane.child(div().text_color(cx.theme().danger).child(e.clone()))
        }
        if let Some(image) = &self.ins.formatted.image {
            pane = pane.child(
                img(image.clone())
                    .w_full()
                    .h_40()
                    .object_fit(ObjectFit::Contain),
            );
        }
        let count = self.ins.lines.len() + self.ins.formatted.nodes.len();
        let rows = uniform_list(
            "body",
            count,
            cx.processor(|s, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|ix| {
                        if let Some(line) = s.ins.lines.get(ix) {
                            static SYNTAX: LazyLock<Result<regex::Regex, regex::Error>> =
                                LazyLock::new(|| {
                                    regex::Regex::new(
                                        r#""(?:[^"\\]|\\.)*"|\b(?:true|false|null|[0-9]+)\b"#,
                                    )
                                });
                            let mut text = StyledText::new(line.clone());
                            let hits = &s.ins.formatted.highlights;
                            let hit = ix.checked_sub(s.ins.lines.len().saturating_sub(hits.len()));
                            if let Some((hit, range)) =
                                hit.and_then(|n| hits.get(n).map(|range| (n, range)))
                            {
                                let active = hit == s.ins.navigation.current % body::PAGE;
                                text = text.with_highlights([(
                                    range.clone(),
                                    HighlightStyle {
                                        color: Some(if active {
                                            cx.theme().primary_foreground
                                        } else {
                                            cx.theme().foreground
                                        }),
                                        background_color: Some(if active {
                                            cx.theme().primary
                                        } else {
                                            cx.theme().muted
                                        }),
                                        ..Default::default()
                                    },
                                )]);
                            } else if let Ok(re) = &*SYNTAX {
                                text = text.with_highlights(re.find_iter(line.as_ref()).map(|m| {
                                    (
                                        m.range(),
                                        HighlightStyle {
                                            color: Some(if line[m.end()..].starts_with(':') {
                                                cx.theme().chart_5
                                            } else if m.as_str().starts_with('"') {
                                                cx.theme().success
                                            } else {
                                                cx.theme().info
                                            }),
                                            ..Default::default()
                                        },
                                    )
                                }))
                            }
                            h_flex()
                                .h(unit(21.))
                                .line_height(unit(21.))
                                .font_family(cx.theme().mono_font_family.clone())
                                .px_3()
                                .text_size(unit(13.))
                                .whitespace_nowrap()
                                .when(
                                    matches!(s.ins.tab, 1 | 2)
                                        && s.ins.formatted.caption.is_some()
                                        && !s.ins.formatted.searching
                                        && s.ins.mode < 2,
                                    |v| {
                                        v.child(
                                            div()
                                                .w_8()
                                                .mr_3()
                                                .text_right()
                                                .text_xs()
                                                .text_color(cx.theme().muted_foreground)
                                                .child((ix + 1).to_string()),
                                        )
                                    },
                                )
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
        .with_width_from_item(self.ins.navigation.longest_line)
        .track_scroll(&self.ins.navigation.scroll)
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained);
        let caption = self
            .ins
            .formatted
            .caption
            .clone()
            .filter(|_| extended_caption);
        let content = pane.child(rows).when_some(caption, |v, label| {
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
