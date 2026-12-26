use super::view::{label, short_id};
use super::*;

impl Preview {
    pub(super) fn clear(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.job = None;
        self.page = None;
        self.text = None;
    }
}

fn summary(r: &proxy::TrafficRecord) -> String {
    let code = r
        .response
        .as_ref()
        .map(|r| r.status_code.to_string())
        .unwrap_or_else(|| "—".into());
    let duration = r
        .timing
        .total_duration_ms
        .map(|ms| format!("{ms} ms"))
        .unwrap_or_else(|| "—".into());
    format!("{code}    {duration}")
}

fn headers(r: &proxy::TrafficRecord, request: bool) -> Headers {
    let fields = if request {
        Some(&r.request.headers)
    } else {
        r.response.as_ref().map(|r| &r.headers)
    };
    let mut result = Headers::new();
    for (name, values) in fields.into_iter().flatten() {
        result
            .entry(name.to_ascii_lowercase())
            .or_default()
            .extend(values.iter().cloned());
    }
    result
}

fn body_value(body: Option<&proxy::BodyRecord>, l: Locale) -> String {
    let Some(body) = body else {
        return "—".into();
    };
    let mark = if body.truncated {
        l.text(" · Truncated", " · 已截断")
    } else {
        ""
    };
    let text = match &body.content {
        proxy::BodyContent::Text(v) => v.chars().take(512).collect::<String>(),
        proxy::BodyContent::Base64(v) => v.chars().take(128).collect::<String>(),
        proxy::BodyContent::Binary(v) => STANDARD.encode(&v[..v.len().min(96)]),
        _ => String::new(),
    };
    format!(
        "{} B{mark}\n{text}{}",
        body.size,
        if body.size > text.len() { "…" } else { "" }
    )
}

impl Editor {
    // Use the inspector's bounded MIME pipeline for both panes. The outgoing
    // side is the validated wire projection, never the captured response.
    pub(super) fn refresh_preview(&mut self, request: bool, cx: &mut Context<Self>) {
        let ix = usize::from(request);
        self.previews[ix].clear();
        let Some(source) = self.source.clone() else {
            return;
        };
        let locale = self.locale;
        let record = if request {
            let Some(r) = source.as_proxy() else {
                return;
            };
            match self.candidate(r, true, self.max, cx) {
                Ok((_, request)) => {
                    let preview = proxy::TrafficRecord {
                        id: r.id.clone(),
                        request,
                        response: None,
                        timing: r.timing.clone(),
                        metadata: r.metadata.clone(),
                        ws_frame: None,
                        ws_frames: Vec::new(),
                    };
                    Arc::new(TrafficRecord::Proxy(Box::new(preview)))
                }
                Err((_, error)) => {
                    self.previews[ix].page = Some(body::Page {
                        error: Some(error.into()),
                        ..Default::default()
                    });
                    cx.notify();
                    return;
                }
            }
        } else {
            self.result.clone().unwrap_or(source)
        };
        let preview = &mut self.previews[ix];
        let (generation, mode, index) = (preview.generation, preview.mode, preview.index);
        let job = cx.background_spawn(async move {
            record
                .as_proxy()
                .map(|r| body_view::preview(r, request, mode, "", "", index, locale))
        });
        preview.job = Some(cx.spawn(async move |this, cx| {
            let page = job.await;
            if let Some(editor) = this.upgrade() {
                editor.update(cx, |s, cx| {
                    if s.previews[ix].generation == generation {
                        s.previews[ix].page = page;
                        cx.notify();
                    }
                });
            }
        }));
        cx.notify();
    }

    pub(super) fn install_code(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        for preview in &mut self.previews {
            if let Some(page) = &mut preview.page
                && !page.text.is_empty()
                && preview.text.is_none()
            {
                let text = std::mem::take(&mut page.text);
                preview.text = Some(cx.new(|cx| {
                    TextareaState::new(w, cx)
                        .soft_wrap(false)
                        .default_value(text)
                }));
            }
        }
    }
    pub(super) fn preview_view(&self, request: bool, cx: &mut Context<Self>) -> Div {
        let l = self.locale;
        let p = &self.previews[usize::from(request)];
        let mut row = h_flex().gap_1();
        for (mode, (id, title)) in [
            ("pretty", l.text("Pretty", "格式化")),
            ("raw", "Raw"),
            ("hex", "Hex"),
        ]
        .into_iter()
        .enumerate()
        {
            row = row.child(
                Button::new((id, usize::from(request)))
                    .small()
                    .ghost()
                    .label(title)
                    .selected(p.mode == mode)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        let p = &mut s.previews[usize::from(request)];
                        p.mode = mode;
                        p.index = 0;
                        s.refresh_preview(request, cx);
                    })),
            );
        }
        let mut pane = v_flex().gap_2().child(row);
        let Some(page) = &p.page else {
            return pane.child(l.text("Loading…", "正在加载…"));
        };
        if let Some(caption) = &page.caption {
            pane = pane.child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(caption.clone()),
            );
        }
        if let Some(error) = &page.error {
            pane = pane.child(div().text_color(cx.theme().warning).child(error.clone()));
        }
        if let Some(image) = &page.image {
            pane = pane.child(
                div().w_full().h(unit(165.)).child(
                    img(image.clone())
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                ),
            );
        }
        if let Some(text) = &p.text {
            let id = if request {
                "outgoing-source"
            } else {
                "incoming-source"
            };
            let field = div().id(id);
            #[cfg(test)]
            let field = field.test_support();
            pane = pane.child(
                field
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_size(unit(13.))
                    .child(
                        Textarea::new(text)
                            .aria_label(l.text("Source text", "正文源码"))
                            .readonly(true)
                            .appearance(false)
                            .bordered(false)
                            .h(unit(210.)),
                    ),
            );
        }
        if page.more || p.index > 0 {
            let mut pages = h_flex().gap_2();
            for (id, title, forward) in [
                ("earlier", l.text("Previous", "上一页"), false),
                ("later", l.text("Next", "下一页"), true),
            ] {
                pages = pages.child(
                    button(id, title)
                        .disabled(if forward { !page.more } else { p.index == 0 })
                        .on_click(cx.listener(move |s, _, _, cx| {
                            let p = &mut s.previews[usize::from(request)];
                            p.index = if forward {
                                p.index + 1
                            } else {
                                p.index.saturating_sub(1)
                            };
                            s.refresh_preview(request, cx);
                        })),
                );
            }
            pane = pane.child(pages);
        }
        pane
    }

    fn comparison(
        &self,
        source: &proxy::TrafficRecord,
        r: &proxy::TrafficRecord,
        cx: &mut Context<Self>,
    ) -> (Div, Div) {
        let l = self.locale;
        let delta = r
            .timing
            .total_duration_ms
            .zip(source.timing.total_duration_ms)
            .map(|(b, a)| format!("   {:+} ms", i128::from(b) - i128::from(a)))
            .unwrap_or_default();
        let col = |name: &str, r: &proxy::TrafficRecord, diff: &str| {
            v_flex()
                .min_w_0()
                .flex_1()
                .p_2()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("{name} #{}", short_id(&r.id))),
                )
                .child(format!("{}{diff}", summary(r)))
        };
        let heading = v_flex().gap_1().child(
            h_flex()
                .child(col(l.text("Source", "原会话"), source, ""))
                .child(col(l.text("Replay", "重放"), r, &delta).bg(cx.theme().accent)),
        );
        let mut links = h_flex().flex_wrap().gap_1();
        let names = [
            l.text("Method", "方法"),
            "URL",
            l.text("Request headers", "请求头"),
            l.text("Request body", "请求正文"),
            l.text("Response headers", "响应头"),
            l.text("Response body", "响应正文"),
        ];
        for (i, name) in names.iter().enumerate() {
            links = links.child(
                Button::new(("replay-jump", i))
                    .ghost()
                    .xsmall()
                    .selected(self.diff_index == i)
                    .label(*name)
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.diff_index = i;
                        s.response_scroll.set_offset(Default::default());
                        cx.notify();
                    })),
            );
        }
        let mut pane = v_flex().gap_2();
        let parts = |r: &proxy::TrafficRecord| {
            [
                r.request.method.clone(),
                replay_url(r),
                display(&headers(r, true), false),
                body_value(r.request.body.as_ref(), l),
                display(&headers(r, false), false),
                body_value(r.response.as_ref().and_then(|r| r.body.as_ref()), l),
            ]
        };
        let left = parts(source);
        let right = parts(r);
        for i in (self.diff_index..6).chain(0..self.diff_index) {
            let changed = match i {
                3 => thread::changed(source.request.body.as_ref(), r.request.body.as_ref()),
                5 => thread::changed(
                    source.response.as_ref().and_then(|r| r.body.as_ref()),
                    r.response.as_ref().and_then(|r| r.body.as_ref()),
                ),
                _ => left[i] != right[i],
            };
            let state = if changed {
                l.text("Changed", "有变化")
            } else {
                l.text("Same", "相同")
            };
            let value = |s: &String| {
                div()
                    .flex_1()
                    .min_w_0()
                    .p_2()
                    .font_family("Menlo")
                    .text_size(unit(12.))
                    .child(s.clone())
            };
            pane = pane
                .child(
                    div()
                        .bg(cx.theme().muted)
                        .px_2()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(format!("{}    {state}", names[i])),
                )
                .child(
                    h_flex()
                        .items_start()
                        .child(value(&left[i]))
                        .child(value(&right[i]).when(changed, |v| v.bg(cx.theme().accent))),
                );
        }
        (heading.child(links), pane)
    }
    pub(super) fn results(&self, pad: f32, cx: &mut Context<Self>) -> Div {
        let l = self.locale;
        let mut pane = v_flex()
            .size_full()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .track_focus(&self.result_focus);
        let Some(source) = self.source() else {
            return pane;
        };
        let Some(r) = self.response() else {
            return pane;
        };
        if let Phase::Failed([en, zh]) = self.phase {
            let message = l.text(en, zh);
            return pane
                .px(unit(pad))
                .py_2()
                .gap_2()
                .justify_end()
                .child(
                    div()
                        .id("replay-failure")
                        .role(Role::Status)
                        .aria_label(message)
                        .text_color(cx.theme().danger)
                        .child(message),
                )
                .child(
                    h_flex().child(
                        Button::new("replay-retry")
                            .track_focus(&self.retry_focus)
                            .primary()
                            .label(l.text("Retry", "重试"))
                            .on_click(cx.listener(|s, _, _, cx| cx.emit(Action::Send(s.edited)))),
                    ),
                );
        }
        let tabs = TabBar::new("replay-result-tabs")
            .underline()
            .small()
            .selected_index(self.result_tab)
            .children(
                [
                    (
                        "result-headers",
                        if self.result.is_some() {
                            l.text("Headers", "响应头")
                        } else {
                            l.text("Source headers", "原响应头")
                        },
                    ),
                    ("result-body", l.text("Body", "正文")),
                    ("result-diff", l.text("Diff", "对照")),
                ]
                .into_iter()
                .enumerate()
                .map(|(ix, (id, title))| {
                    Tab::new()
                        .aria_label(title)
                        .child(label(id, title))
                        .disabled(ix == 2 && self.result.is_none())
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.result_tab = ix;
                            s.response_scroll = Default::default();
                            if ix < 2 {
                                s.refresh_preview(false, cx);
                            } else {
                                s.previews[0].clear();
                            }
                            cx.notify();
                        }))
                }),
            );
        let status = if self.phase == Phase::Expired {
            "—".to_owned()
        } else if self.busy() {
            l.text("Pending…", "等待中…").to_owned()
        } else {
            summary(r)
        };
        pane = pane.child(
            h_flex()
                .h(unit(42.))
                .px(unit(pad - 6.))
                .flex_shrink_0()
                .bg(cx.theme().muted)
                .border_b_1()
                .border_color(cx.theme().border)
                .child(div().min_w_0().flex_1().child(tabs))
                .child(
                    div()
                        .id("replay-status")
                        .text_xs()
                        .role(Role::Status)
                        .aria_label(status.clone())
                        .child(status),
                ),
        );
        if !self.history.is_empty() || self.result.is_some() {
            let ix = self.history.iter().position(|id| *id == r.id);
            let mut bar = h_flex().px(unit(pad)).h_8().flex_shrink_0().gap_1();
            bar = bar.child(div().flex_1().truncate().text_xs().child(format!(
                "#{}    {}/{}",
                short_id(&r.id),
                ix.map_or(0, |n| n + 1),
                self.history.len()
            )));
            for (id, glyph, name, target) in [
                (
                    "replay-older",
                    Glyph::ChevronLeft,
                    l.text("Previous replay", "上一条重放"),
                    ix.map_or_else(|| self.history.len().checked_sub(1), |i| i.checked_sub(1)),
                ),
                (
                    "replay-newer",
                    Glyph::ChevronRight,
                    l.text("Next replay", "下一条重放"),
                    Some(ix.map_or(0, |i| i + 1)).filter(|i| *i < self.history.len()),
                ),
            ] {
                bar = bar.child(
                    icon_button(id, glyph, name)
                        .disabled(self.busy() || target.is_none())
                        .on_click(cx.listener(move |_, _, _, cx| {
                            if let Some(i) = target {
                                cx.emit(Action::History(i));
                            }
                        })),
                );
            }
            pane = pane.child(bar);
        }
        let mut content = v_flex().gap_2();
        if self.phase == Phase::Expired {
            content = content.child(l.text("Replay expired", "该重放已过期"));
        } else if self.result_tab == 2 {
            let (heading, values) = self.comparison(source, r, cx);
            pane = pane.child(heading.px(unit(pad)).flex_shrink_0());
            content = values;
        } else {
            if self.result_tab == 0 {
                content = content.child(div().font_weight(FontWeight::SEMIBOLD).child(format!(
                    "{}    {}",
                    l.text("Response", "响应"),
                    r.metadata.http_version
                )));
                for (key, values) in headers(r, false) {
                    for value in values {
                        content = content.child(
                            h_flex()
                                .items_start()
                                .gap_2()
                                .child(
                                    div()
                                        .w(relative(0.34))
                                        .text_color(cx.theme().muted_foreground)
                                        .child(key.clone()),
                                )
                                .child(
                                    div()
                                        .min_w_0()
                                        .flex_1()
                                        .font_family("Menlo")
                                        .text_xs()
                                        .child(value),
                                ),
                        );
                    }
                }
                content = content.child(
                    div()
                        .border_t_1()
                        .border_color(cx.theme().border)
                        .pt_2()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(l.text("Body", "正文")),
                );
            }
            content = content.child(self.preview_view(false, cx));
        }
        pane.child(
            div()
                .id("replay-response")
                .min_h_0()
                .flex_1()
                .overflow_y_scroll()
                .track_scroll(&self.response_scroll)
                .px(unit(pad))
                .py_2()
                .child(content),
        )
    }
}
