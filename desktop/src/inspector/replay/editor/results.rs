use super::view::{label, short_id};
use super::*;

impl Preview {
    pub(super) fn clear(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.job = None;
        self.page = None;
        self.reader.clear();
    }
}

// The visible record can be older than the last replay, even during a new send.
fn history_caption(
    l: Locale,
    result: Option<&proxy::TrafficRecord>,
    history: &[String],
    index: Option<usize>,
    phase: Phase,
) -> (String, Option<String>) {
    let Some(record) = result else {
        return (
            format!("{} · {}", l.text("History", "历史"), history.len()),
            None,
        );
    };
    let position = format!(
        "#{}    {}/{}",
        short_id(&record.id),
        index.map_or(0, |i| i + 1),
        history.len()
    );
    let pending = matches!(phase, Phase::Confirming | Phase::Sending);
    if !pending && phase != Phase::Stopped {
        return (position, None);
    }
    let label = if history.last() == Some(&record.id) {
        l.text("Last result", "上次结果")
    } else {
        l.text("Selected result", "所选历史结果")
    };
    // Outside the pending phase the main identity line already shows this target.
    let target = pending.then(|| {
        Identity::from_request(&record.request).map_or_else(
            || record.request.method.clone(),
            |id| format!("{} · {}", id.method, id.address),
        )
    });
    (format!("{label}    {position}"), target)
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

fn body_value(body: Option<&proxy::BodyRecord>) -> String {
    let Some(body) = body else {
        return "—".into();
    };
    match &body.content {
        proxy::BodyContent::Text(v) => v.chars().take(512).collect::<String>(),
        proxy::BodyContent::Base64(v) => v.chars().take(128).collect::<String>(),
        proxy::BodyContent::Binary(v) => STANDARD.encode(&v[..v.len().min(96)]),
        _ => String::new(),
    }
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

    pub(super) fn preview_view(&self, request: bool, cx: &mut Context<Self>) -> Div {
        let l = self.locale;
        let p = &self.previews[usize::from(request)];
        let mut row = h_flex().h_11().gap_1().flex_shrink_0();
        for (mode, (id, title)) in [
            ("pretty", l.text("Pretty", "格式化")),
            ("raw", "Raw"),
            ("hex", "Hex"),
        ]
        .into_iter()
        .enumerate()
        {
            row = row.child(
                crate::ui::segment(
                    Button::new((id, usize::from(request)))
                        .small()
                        .ghost()
                        .label(title),
                    p.mode == mode,
                    cx,
                )
                .toggled(p.mode == mode)
                .h_7()
                .on_click(cx.listener(move |s, _, _, cx| {
                    let p = &mut s.previews[usize::from(request)];
                    p.mode = mode;
                    p.index = 0;
                    s.refresh_preview(request, cx);
                })),
            );
        }
        row = row
            .child(
                div()
                    .id(("replay-meta", usize::from(request)))
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .when_some(
                        p.page.as_ref().and_then(|page| page.caption.clone()),
                        |v, caption| {
                            v.tooltip(move |w, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(caption.clone())
                                    .build(w, cx)
                            })
                            .child(
                                p.page
                                    .as_ref()
                                    .and_then(|page| page.caption.clone())
                                    .unwrap_or_default(),
                            )
                        },
                    ),
            )
            .children(self.wrap_button(request, cx));
        let mut pane = v_flex().gap_1().child(row);
        let Some(page) = &p.page else {
            return pane.child(l.text("Loading…", "正在加载…"));
        };
        if page.partial {
            pane = pane.child(div().text_xs().text_color(cx.theme().warning).child(l.text(
                "Truncated · only captured bytes are shown.",
                "已截断，仅显示已采集字节。",
            )));
        }
        if let Some(error) = &page.error {
            pane = pane.child(div().text_color(cx.theme().warning).child(error.clone()));
        }
        if let Some((title, reason)) = page.notice {
            pane = pane
                .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                .child(reason);
        }
        if let Some(image) = &page.image {
            pane = pane.child(
                v_flex()
                    .w_full()
                    .h(unit(165.))
                    .id(("replay-media", usize::from(request)))
                    .child(body_view::MediaPreview {
                        request: p.generation,
                        image: image.clone(),
                        locale: l,
                    }),
            );
        }
        pane = pane.child(self.source_view(request, cx));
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
                        .child(name.to_owned()),
                )
                .child(format!("{}{diff}", summary(r)))
        };
        let heading = v_flex().gap_1().child(
            h_flex()
                .child(col(l.text("Source", "原会话"), source, ""))
                .child(
                    col(l.text("Replay", "重放"), r, &delta)
                        .bg(crate::ui::palette(cx).diff_surface),
                ),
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
                crate::ui::segment(
                    Button::new(("replay-jump", i)).ghost().xsmall(),
                    self.diff_index == i,
                    cx,
                )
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
                body_value(r.request.body.as_ref()),
                display(&headers(r, false), false),
                body_value(r.response.as_ref().and_then(|r| r.body.as_ref())),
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
            let value = |s: &String, record: &proxy::TrafficRecord| {
                let body = match i {
                    3 => record.request.body.as_ref(),
                    5 => record.response.as_ref().and_then(|r| r.body.as_ref()),
                    _ => None,
                };
                let clipped = body.is_some_and(|body| {
                    body.truncated
                        || match &body.content {
                            proxy::BodyContent::Text(text) | proxy::BodyContent::Base64(text) => {
                                text.len() > s.len()
                            }
                            proxy::BodyContent::Binary(b) => b.len() > 96,
                            _ => false,
                        }
                });
                div()
                    .flex_1()
                    .min_w_0()
                    .p_2()
                    .font_family(cx.theme().mono_font_family.clone())
                    .text_size(unit(12.))
                    .child(s.clone())
                    .when(clipped, |v| {
                        v.child(
                            div()
                                .text_color(cx.theme().muted_foreground)
                                .child(l.text("Partial preview", "仅显示部分内容")),
                        )
                    })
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
                    h_flex().items_start().child(value(&left[i], source)).child(
                        value(&right[i], r)
                            .when(changed, |v| v.bg(crate::ui::palette(cx).diff_surface)),
                    ),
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
        if let Phase::Failed(notice) = self.phase {
            let message = l.text(notice.guidance[0], notice.guidance[1]);
            let Some((attempt, _)) = &self.failure else {
                return pane;
            };
            let id = &attempt.identity;
            let heading = l.text(notice.title[0], notice.title[1]);
            let retry = format!("{} {} · {}", l.text("Retry", "重试"), id.method, id.address);
            let draft = self.method.read(cx).value();
            let draft = if valid_replay_method(&draft) {
                draft.to_string()
            } else {
                String::new()
            };
            let mut note = format!(
                "{} {} · {}",
                l.text("Previous request", "上次请求"),
                id.method,
                id.policy(l)
            );
            if !draft.is_empty() && draft != id.method {
                note.push_str(&match l {
                    Locale::En => format!(". Current {draft} draft not sent."),
                    Locale::ZhCn => format!("。当前 {draft} 草稿未发送。"),
                });
            } else {
                note.push_str(l.text(". Retry excludes later edits.", "。重试不含后续编辑。"));
            }
            return pane.px(unit(18.)).pt_3().child(
                v_flex()
                    .id("replay-failure")
                    .border_1()
                    .border_color(cx.theme().border)
                    .rounded_md()
                    .p_3()
                    .gap_2()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(cx.theme().danger)
                            .child(heading),
                    )
                    .child(message)
                    .child(
                        div()
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                            .child(note),
                    )
                    .child(
                        h_flex().child(
                            Button::new("replay-retry")
                                .track_focus(&self.retry_focus)
                                .primary()
                                .max_w_full()
                                .tooltip(retry.clone())
                                .label(retry)
                                .on_click(cx.listener(|_, _, _, cx| cx.emit(Action::Retry))),
                        ),
                    ),
            );
        }
        let tabs = TabBar::new("replay-result-tabs")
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
                    (
                        "result-body",
                        if self.result.is_none() {
                            l.text("Source body", "原响应正文")
                        } else {
                            l.text("Body", "正文")
                        },
                    ),
                    ("result-diff", l.text("Diff", "对照")),
                ]
                .into_iter()
                .enumerate()
                .map(|(ix, (id, title))| {
                    Tab::new()
                        .aria_label(title)
                        .mr(unit(4.))
                        .rounded(cx.theme().radius)
                        .child(label(id, title))
                        .disabled(ix == 2 && self.result.is_none())
                        .on_click(cx.listener(move |s, _, _, cx| {
                            s.result_tab = ix;
                            s.response_scroll = Default::default();
                            if ix < 2 {
                                if s.previews[0].page.is_none() {
                                    s.refresh_preview(false, cx);
                                }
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
            format!("{} · {}", r.request.method, summary(r))
        };
        pane = pane.child(
            h_flex()
                .h_11()
                .px(unit(pad - 6.))
                .flex_shrink_0()
                .bg(cx.theme().tab_bar)
                .border_b_1()
                .border_color(cx.theme().border)
                .child(div().min_w_0().flex_1().child(tabs))
                .when(self.result_tab != 2 || self.busy(), |v| {
                    v.child(
                        div()
                            .id("replay-status")
                            .text_xs()
                            .role(Role::Status)
                            .aria_label(status.clone())
                            .child(status),
                    )
                }),
        );
        let identity = self.pending.clone().or_else(|| {
            self.result
                .as_ref()
                .and_then(|_| Identity::from_request(&r.request))
        });
        if let Some(id) = identity {
            let target = if self.busy() || (self.phase == Phase::Stopped && self.result_tab == 2) {
                format!("{} {}", id.method, id.address)
            } else {
                id.address.clone()
            };
            let policy = format!(" · {}", id.policy(l));
            pane = pane.child(
                h_flex()
                    .px(unit(pad))
                    .py_1()
                    .text_xs()
                    .flex_shrink_0()
                    .child(
                        div()
                            .id("replay-identity")
                            .min_w_0()
                            .truncate()
                            .child(target.clone())
                            .tooltip(move |w, cx| {
                                gpui_kit::component::tooltip::Tooltip::new(target.clone())
                                    .build(w, cx)
                            }),
                    )
                    .child(div().flex_shrink_0().child(policy)),
            );
        }
        if !self.history.is_empty() || self.result.is_some() {
            let ix = self.history.iter().position(|id| *id == r.id);
            let mut bar = h_flex().px(unit(pad)).h_8().flex_shrink_0().gap_1();
            let (caption, target) = history_caption(
                l,
                self.result.as_ref().and_then(|r| r.as_proxy()),
                &self.history,
                ix,
                self.phase,
            );
            bar = bar.child(
                v_flex()
                    .min_w_0()
                    .flex_1()
                    .text_xs()
                    .line_height(unit(16.))
                    .child(div().truncate().child(caption))
                    .when_some(target, |v, text| {
                        v.child(
                            div()
                                .id("replay-history-target")
                                .truncate()
                                .font_weight(FontWeight::MEDIUM)
                                .child(text.clone())
                                .tooltip(move |w, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(text.clone())
                                        .build(w, cx)
                                }),
                        )
                    }),
            );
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
                                        .font_family(cx.theme().mono_font_family.clone())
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

#[cfg(test)]
mod tests {
    use super::{Locale, Phase, history_caption};

    #[test]
    fn pending_caption_identifies_only_the_displayed_replay() {
        let mut r = proxy::mock::create_mock_traffic_records().remove(0);
        r.id = "old".into();
        r.request.method = "PATCH".into();
        r.request.uri = "https://example.test/private?token=secret".into();
        let history = ["old".into(), "new".into()];
        let caption = |result, count, phase| {
            history_caption(Locale::En, result, &history[..count], Some(0), phase)
        };
        assert_eq!(
            caption(None, 0, Phase::Sending),
            ("History · 0".into(), None)
        );
        assert_eq!(
            caption(None, 2, Phase::Sending),
            ("History · 2".into(), None)
        );
        let target = Some("PATCH · https://example.test:443".to_owned());
        assert_eq!(
            caption(Some(&r), 1, Phase::Sending),
            ("Last result    #old    1/1".into(), target.clone())
        );
        assert_eq!(
            caption(Some(&r), 2, Phase::Sending),
            ("Selected result    #old    1/2".into(), target)
        );
        assert_eq!(
            caption(Some(&r), 2, Phase::Stopped),
            ("Selected result    #old    1/2".into(), None)
        );
        assert_eq!(
            caption(Some(&r), 2, Phase::Ready),
            ("#old    1/2".into(), None)
        );
    }
}
