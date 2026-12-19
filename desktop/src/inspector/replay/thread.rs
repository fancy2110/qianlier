use super::*;
use std::collections::HashMap;

#[derive(Default)]
pub(in crate::inspector) struct Threads(HashMap<String, Vec<String>>);

impl Threads {
    pub(in crate::inspector) fn from_rows(rows: &[Row]) -> Self {
        let mut groups = Self::default();
        for r in rows.iter().rev() {
            if let Some(root) = &r.replay_of
                && root != &r.id
            {
                groups.0.entry(root.clone()).or_default().push(r.id.clone());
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

fn changed(a: Option<&proxy::BodyRecord>, b: Option<&proxy::BodyRecord>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => {
            a.truncated != b.truncated || a.size != b.size || body::bytes(a) != body::bytes(b)
        }
        (None, None) => false,
        _ => true,
    }
}

impl Difference {
    pub(in crate::inspector) fn compare(
        root: &proxy::TrafficRecord,
        child: &proxy::TrafficRecord,
    ) -> Self {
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
        let children = self.ins.threads.0.get(root)?;
        let ix = children.iter().position(|id| id == &r.id);
        let mut bar = h_flex().gap_1().flex_wrap().text_xs();
        let jump = |id: &'static str, label: &'static str, target: Option<&String>| {
            let target = target.cloned();
            button(id, label)
                .disabled(target.is_none())
                .on_click(cx.listener(move |s, _, w, cx| {
                    if let Some(id) = &target {
                        s.select_detail(id.clone(), w, cx)
                    }
                }))
        };
        bar = bar
            .child(
                jump(
                    "replay-root",
                    self.t("Original", "原请求"),
                    self.ins.difference.as_ref().map(|_| root),
                )
                .selected(&r.id == root),
            )
            .child(jump(
                "replay-prev",
                self.t("Previous", "上一条"),
                ix.and_then(|n| n.checked_sub(1))
                    .and_then(|n| children.get(n)),
            ))
            .child(format!(
                "{} {}/{}",
                self.t("Replay", "重放"),
                ix.map_or(0, |n| n + 1),
                children.len()
            ))
            .child(jump(
                "replay-next",
                self.t("Next", "下一条"),
                children.get(ix.map_or(0, |n| n + 1)),
            ));
        if let Some(d) = &self.ins.difference {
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
                        .small()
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
                            .small()
                            .outline()
                            .label(format!("Δ {label}"))
                            .on_click(cx.listener(move |s, _, w, cx| {
                                s.show_difference(tab, w, cx);
                            })),
                    );
                }
            }
        } else if &r.id != root {
            bar = bar.child(self.t("Original expired", "原请求已过期"));
        }
        Some(bar)
    }
}
