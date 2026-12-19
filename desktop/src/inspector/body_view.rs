use super::*;

pub(super) mod graphql;

fn size_label(body: &proxy::BodyRecord, captured: usize, locale: Locale) -> String {
    let truncated = body.truncated || body.size > captured;
    let size = if body.size < captured || (truncated && body.size == captured) {
        locale.text("unknown", "未知").to_owned()
    } else {
        format!("{} B", body.size)
    };
    let mark = if truncated {
        locale.text(" · Truncated", " · 已截断")
    } else {
        ""
    };
    match locale {
        Locale::En => format!("Captured {captured} B · Original {size}{mark}"),
        Locale::ZhCn => format!("已捕获 {captured} B · 原长 {size}{mark}"),
    }
}

fn image_preview(bytes: &[u8], mime: &str) -> Option<Arc<RenderImage>> {
    use image::{ImageFormat, ImageReader, Limits};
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
    reader.limits(limits);
    let mut pixels = reader.decode().ok()?.into_rgba8();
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
    let headers_text = pretty(headers);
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
        let state = if !omitted && empty {
            locale.text("Empty body", "正文为空")
        } else {
            locale.text("Body not retained or unavailable", "正文未保留或无法确认")
        };
        let size = if empty && !omitted { Some(0) } else { length }
            .map(|n| format!("{n} B"))
            .unwrap_or_else(|| locale.text("unknown", "未知").into());
        view.text = format!(
            "{headers_text}\n{state} · {} {size}",
            locale.text("Original", "原长")
        );
        return view;
    };
    let mime = mime
        .or_else(|| headers.get("content-type")?.first().map(String::as_str))
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    let bytes = match body::bytes(data) {
        Ok(bytes) => bytes,
        Err(_) => {
            view.text = headers_text;
            view.error = Some(locale.text("Invalid body encoding", "正文编码损坏").into());
            return view;
        }
    };
    let label = size_label(data, bytes.len(), locale);
    if bytes.is_empty() {
        if !data.truncated && data.size == 0 {
            view.text = locale.text("Empty body", "正文为空").into();
        }
    } else if mode == 0 && mime.starts_with("image/") {
        if !data.truncated && data.size == bytes.len() {
            view.image = image_preview(&bytes, &mime);
        }
        if view.image.is_none() {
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
    view.text = format!("{headers_text}\n{label}\n\n{}", view.text);
    view
}

#[derive(Default)]
pub(super) struct Navigation {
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

    fn matches_bar(&self, cx: &mut Cx) -> impl IntoElement {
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
                button("match-prev", self.t("Previous match", "上一处"))
                    .disabled(page.hits < 2)
                    .on_click(cx.listener(|s, _, w, cx| s.change_match(false, w, cx))),
            )
            .child(format!(
                "{position} / {}{}",
                page.hits,
                if page.limited { "+" } else { "" }
            ))
            .child(
                button("match-next", self.t("Next match", "下一处"))
                    .disabled(page.hits < 2)
                    .on_click(cx.listener(|s, _, w, cx| s.change_match(true, w, cx))),
            )
    }

    pub(super) fn body_view(&self, mut pane: Div, cx: &mut Cx) -> AnyElement {
        use std::sync::LazyLock;
        if let Some(r) = self.ins.record.as_ref().and_then(|r| r.as_proxy()) {
            if matches!(self.ins.tab, 1 | 2) {
                let body = if self.ins.tab == 1 {
                    r.request
                        .body
                        .as_ref()
                        .filter(|_| !r.request.body_omitted())
                } else {
                    r.response.as_ref().and_then(|r| r.body.as_ref())
                };
                let mut modes = h_flex().gap_1().flex_wrap();
                for (ix, name) in ["Pretty", "Raw", "Hex", "JSON"].into_iter().enumerate() {
                    modes = modes.child(
                        button(name, name)
                            .selected(ix == self.ins.mode)
                            .disabled(
                                ix == 3 && body.is_none_or(|b| b.truncated || b.size > body::LIMIT),
                            )
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.ins.mode = ix;
                                s.ins.path.clear();
                                s.ins.page = 0;
                                s.format(w, cx);
                                cx.notify()
                            })),
                    );
                }
                for (kind, en, zh) in [
                    (0, "Copy headers", "复制头部"),
                    (1, "Copy body", "复制正文"),
                    (2, "Copy hex", "复制十六进制"),
                ] {
                    modes = modes.child(
                        button(en, self.t(en, zh))
                            .disabled(kind != 0 && body.is_none())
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
                                    move |s, text, w, cx| {
                                        if generation != s.ins.request {
                                            return;
                                        }
                                        cx.write_to_clipboard(ClipboardItem::new_string(text));
                                        w.push_notification(s.t("Copied", "已复制"), cx)
                                    },
                                );
                            })),
                    );
                }
                pane = pane.child(modes).child(
                    h_flex()
                        .child(
                            div()
                                .flex_1()
                                .child(Input::new(&self.find).id("body-query").small()),
                        )
                        .child(
                            button("find", self.t("Search", "搜索")).on_click(cx.listener(
                                |s, _, w, cx| {
                                    s.ins.path.clear();
                                    s.ins.page = 0;
                                    s.format(w, cx)
                                },
                            )),
                        ),
                );
            }
            if self.ins.formatted.searching {
                pane = pane.child(self.matches_bar(cx));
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
        pane.child(
            uniform_list(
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
                                let hit =
                                    ix.checked_sub(s.ins.lines.len().saturating_sub(hits.len()));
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
                                    text =
                                        text.with_highlights(re.find_iter(line.as_ref()).map(|m| {
                                            (
                                                m.range(),
                                                HighlightStyle {
                                                    color: Some(if m.as_str().starts_with('"') {
                                                        cx.theme().success
                                                    } else {
                                                        cx.theme().info
                                                    }),
                                                    ..Default::default()
                                                },
                                            )
                                        }))
                                }
                                div()
                                    .h_6()
                                    .px_2()
                                    .text_xs()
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
            .track_scroll(&self.ins.navigation.scroll)
            .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained),
        )
        .into_any_element()
    }
}

#[cfg(test)]
mod tests;
