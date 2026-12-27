use super::*;
use crate::ui::{Glyph, icon_button};
use std::collections::HashMap;

#[derive(Default)]
pub(in crate::inspector) struct Threads(HashMap<String, Thread>);

#[derive(Default)]
struct Thread {
    children: Vec<String>,
    has_root: bool,
}

impl Threads {
    pub(super) fn children(&self, root: &str) -> &[String] {
        self.0.get(root).map_or(&[], |t| t.children.as_slice())
    }

    pub(in crate::inspector) fn from_rows(rows: &[Row]) -> Self {
        let mut groups = Self::default();
        for r in rows.iter().rev() {
            if let Some(root) = &r.replay_of
                && root != &r.id
            {
                groups
                    .0
                    .entry(root.clone())
                    .or_default()
                    .children
                    .push(r.id.clone());
            }
        }
        if !groups.0.is_empty() {
            for row in rows {
                if let Some(thread) = groups.0.get_mut(&row.id) {
                    thread.has_root = true;
                }
            }
        }
        groups
    }
}

pub(in crate::inspector) struct Difference {
    method: String,
    status: Option<u16>,
    delta_ms: Option<i128>,
    url: bool,
    headers: bool,
    body: bool,
    response_headers: bool,
    response_body: bool,
}

pub(super) fn changed(a: Option<&proxy::BodyRecord>, b: Option<&proxy::BodyRecord>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => {
            a.truncated != b.truncated || a.size != b.size || body::bytes(a) != body::bytes(b)
        }
        (None, None) => false,
        _ => true,
    }
}

impl Difference {
    // A freshly sent replay and explicit navigation within an open
    // comparison can reuse a resident original. Never page it in here.
    pub(in crate::inspector) async fn from_live_original(
        backend: &Backend,
        source: Option<Arc<TrafficRecord>>,
        child: &proxy::TrafficRecord,
    ) -> Option<Self> {
        let id = child.metadata.replay_of.as_ref()?;
        let is_root = |r: &Arc<TrafficRecord>| r.as_proxy().is_some_and(|r| &r.id == id);
        let original = if let Some(source) = source.filter(is_root) {
            source
        } else {
            let store = backend.state.traffic_store.lock().await;
            store.hot_records().iter().find(|r| is_root(r)).cloned()?
        };
        Some(Self::compare(original.as_proxy()?, child))
    }

    fn compare(root: &proxy::TrafficRecord, child: &proxy::TrafficRecord) -> Self {
        let a = &root.request;
        let b = &child.request;
        let ar = root.response.as_ref();
        let br = child.response.as_ref();
        Self {
            method: a.method.clone(),
            status: ar.map(|r| r.status_code),
            delta_ms: child
                .timing
                .total_duration_ms
                .zip(root.timing.total_duration_ms)
                .map(|(after, before)| i128::from(after) - i128::from(before)),
            url: commands::proxy::replay_url(root) != commands::proxy::replay_url(child),
            headers: a.headers != b.headers,
            body: changed(a.body.as_ref(), b.body.as_ref()),
            response_headers: ar.map(|r| &r.headers) != br.map(|r| &r.headers),
            response_body: changed(
                ar.and_then(|r| r.body.as_ref()),
                br.and_then(|r| r.body.as_ref()),
            ),
        }
    }
}

impl Workspace {
    fn compare_original(&mut self, w: &Window, cx: &mut Cx) {
        if self.ins.difference.is_some() {
            self.ins.show_difference = !self.ins.show_difference;
            cx.notify();
            return;
        }
        if self.ins.comparing {
            return;
        }
        let Some(child) = self.ins.record.clone() else {
            return;
        };
        let Some(root) = child.as_proxy().and_then(|r| r.metadata.replay_of.clone()) else {
            return;
        };
        let epoch = self.ins.selection_epoch;
        self.ins.comparing = true;
        cx.notify();
        let backend = self.backend.clone();
        self.run(
            w,
            cx,
            async move {
                // Release the store lock before decoding either body.
                let original = load_record(&backend, &root).await;
                Ok(original
                    .and_then(|r| Some(Difference::compare(r.as_proxy()?, child.as_proxy()?))))
            },
            move |s, diff, w, cx| {
                // Body formatting has its own generation. A tab change should
                // not cancel a comparison, but an A → B → A selection must.
                if s.ins.selection_epoch != epoch {
                    return;
                }
                s.ins.comparing = false;
                if diff.is_none() {
                    s.alert(s.t("Couldn’t load original", "无法加载原请求"), w, cx);
                }
                s.ins.show_difference = diff.is_some();
                s.ins.difference = diff;
            },
        );
    }

    fn show_difference(&mut self, tab: usize, w: &mut Window, cx: &mut Cx) {
        self.ins.tab = tab;
        self.ins.page = 0;
        self.ins.path.clear();
        self.format(w, cx);
        cx.notify();
    }

    pub(in crate::inspector) fn replay_thread(
        &self,
        r: &proxy::TrafficRecord,
        cx: &mut Cx,
    ) -> Option<Div> {
        let root = r.metadata.replay_of.as_ref().unwrap_or(&r.id);
        let thread = self.ins.threads.0.get(root)?;
        let children = &thread.children;
        let ix = children.iter().position(|id| id == &r.id);
        let mut bar = h_flex()
            .gap_1()
            .px_1()
            .flex_wrap()
            .text_xs()
            .flex_shrink_0();
        let jump = |id: &'static str, label: &'static str, target: Option<&String>| {
            let target = target.cloned();
            button(id, label)
                .xsmall()
                .disabled(target.is_none())
                .on_click(cx.listener(move |s, _, w, cx| {
                    if let Some(id) = &target {
                        let back = s
                            .ins
                            .record
                            .as_ref()
                            .and_then(|r| r.as_proxy())
                            .filter(|r| r.metadata.replay_of.as_ref() == Some(id))
                            .map(|r| r.id.clone());
                        let compare_live = back.is_none() && s.ins.show_difference;
                        s.open_detail(id.clone(), compare_live, w, cx);
                        s.ins.return_to = back;
                    }
                }))
        };
        bar = bar
            .child(
                jump(
                    "replay-root",
                    self.t("Original", "原请求"),
                    (thread.has_root && &r.id != root).then_some(root),
                )
                .selected(&r.id == root),
            )
            .child(jump(
                "replay-prev",
                self.t("Previous", "上一条"),
                ix.and_then(|n| n.checked_sub(1))
                    .and_then(|n| children.get(n)),
            ))
            .child(match ix {
                Some(n) => format!("{} {}/{}", self.t("Replay", "重放"), n + 1, children.len()),
                None => format!("{} × {}", self.t("Replay", "重放"), children.len()),
            })
            .child(jump(
                "replay-next",
                self.t("Next", "下一条"),
                children.get(ix.map_or(0, |n| n + 1)),
            ));
        if let Some(back) = self
            .ins
            .return_to
            .as_ref()
            .filter(|id| children.contains(id))
        {
            let target = Some(back.clone());
            bar = bar.child(
                icon_button(
                    "replay-return",
                    Glyph::ArrowLeft,
                    self.t("Back to replay", "返回重放"),
                )
                .on_click(cx.listener(move |s, _, w, cx| {
                    if let Some(id) = &target {
                        let back = s
                            .ins
                            .record
                            .as_ref()
                            .and_then(|r| r.as_proxy())
                            .filter(|r| r.metadata.replay_of.as_ref() == Some(id))
                            .map(|r| r.id.clone());
                        let compare_live = back.is_none() && s.ins.show_difference;
                        s.open_detail(id.clone(), compare_live, w, cx);
                        s.ins.return_to = back;
                    }
                })),
            );
        }
        if !thread.has_root {
            bar = bar.child(self.t("Original expired", "原请求已过期"));
        } else if &r.id != root {
            let label = if self.ins.comparing {
                self.t("Comparing…", "对照中…")
            } else if self.ins.show_difference {
                self.t("Hide diff", "收起对照")
            } else {
                self.t("Compare", "对照")
            };
            bar = bar.child(
                button("replay-compare", label)
                    .xsmall()
                    .outline()
                    .disabled(self.ins.comparing)
                    .on_click(cx.listener(|s, _, w, cx| s.compare_original(w, cx))),
            );
        }
        if thread.has_root
            && self.ins.show_difference
            && let Some(d) = &self.ins.difference
        {
            let status = |s: Option<u16>| s.map(|n| n.to_string()).unwrap_or_else(|| "—".into());
            bar = bar.child(format!(
                "{} {} → {} {}",
                d.method,
                status(d.status),
                r.request.method,
                status(r.response.as_ref().map(|r| r.status_code))
            ));
            if let Some(delta) = d.delta_ms {
                bar = bar.child(
                    Button::new("diff-timing")
                        .xsmall()
                        .outline()
                        .label(format!("Δ {delta:+} ms"))
                        .on_click(cx.listener(|s, _, w, cx| s.show_difference(3, w, cx))),
                );
            }
            for (id, tab, changed, label) in [
                ("diff-url", 0, d.url, "URL"),
                (
                    "diff-headers",
                    1,
                    d.headers,
                    self.t("Request headers", "请求头"),
                ),
                ("diff-body", 1, d.body, self.t("Request body", "请求正文")),
                (
                    "diff-response-headers",
                    2,
                    d.response_headers,
                    self.t("Response headers", "响应头"),
                ),
                (
                    "diff-response-body",
                    2,
                    d.response_body,
                    self.t("Response body", "响应正文"),
                ),
            ] {
                if changed {
                    bar = bar.child(
                        Button::new(id)
                            .xsmall()
                            .outline()
                            .label(format!("Δ {label}"))
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.show_difference(tab, w, cx);
                            })),
                    );
                }
            }
        }
        Some(bar)
    }
}
