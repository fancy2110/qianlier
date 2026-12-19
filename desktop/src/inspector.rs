mod replay;
use super::*;
mod filters;
use filters::Filters;
#[cfg(test)]
use gpui_kit::test::TestSupportExt;
use std::collections::HashSet;
use std::sync::LazyLock;

// The compatibility DTO includes full packets and WS payloads. Project one
// record at a time, retaining only the server-issued ID and summary fields.
#[derive(Clone, Default)]
struct Row {
    id: String,
    record_type: String,
    method: Option<String>,
    title: String,
    url: Option<String>,
    path: Option<String>,
    status_code: Option<u16>,
    app_label: Option<String>,
    app_id: Option<String>,
    device_id: Option<String>,
    tunnel: bool,
    inspection: Option<proxy::InspectionMode>,
    host: Option<String>,
    device_name: Option<String>,
    protocol: String,
    duration_ms: Option<u64>,
    response_size: Option<u64>,
    replay_of: Option<String>,
    capture: Option<Endpoints>,
}
#[derive(Clone)]
struct Endpoints {
    timestamp: i64,
    source: String,
    destination: String,
}
// The hot snapshot shares Arcs. Do not materialize a TrafficListRecord,
// which includes the full raw packet, protocol tree and WS payloads.
fn hot_summary(record: &TrafficRecord, capture: bool) -> Option<Row> {
    let id = qianlier::model::traffic::record_id(record)?;
    match record {
        TrafficRecord::Capture(raw) if capture => Some(Row {
            id: id.into(),
            record_type: "Capture".into(),
            method: None,
            title: if raw.destination.is_empty() {
                raw.protocol.clone()
            } else {
                raw.destination.clone()
            },
            url: None,
            path: None,
            status_code: None,
            app_label: None,
            app_id: None,
            device_id: None,
            tunnel: false,
            inspection: None,
            host: None,
            device_name: None,
            protocol: raw.protocol.clone(),
            duration_ms: None,
            response_size: Some(raw.size),
            replay_of: None,
            capture: Some(Endpoints {
                timestamp: raw.timestamp,
                source: raw.source.clone(),
                destination: raw.destination.clone(),
            }),
        }),
        TrafficRecord::Proxy(r) if !capture => Some(Row {
            id: id.into(),
            record_type: "Proxy".into(),
            method: Some(r.request.method.clone()),
            title: r.request.host.as_ref().unwrap_or(&r.request.path).clone(),
            url: Some(r.request.uri.clone()),
            path: Some(r.request.path.clone()),
            status_code: r.response.as_ref().map(|v| v.status_code),
            app_id: r.metadata.source_app.as_ref().map(|app| {
                app.bundle_id
                    .clone()
                    .unwrap_or_else(|| format!("pid:{}", app.pid.unwrap_or(0)))
            }),
            device_id: r.metadata.device_id.clone(),
            tunnel: r.metadata.source == proxy::TrafficSource::Tunnel
                || r.metadata.device_id.is_some(),
            inspection: r.metadata.inspection_mode,
            app_label: r.metadata.source_app.as_ref().and_then(|v| v.name.clone()),
            host: r.request.host.clone(),
            device_name: r.metadata.device_name.clone(),
            protocol: if r.metadata.tls_enabled {
                "HTTPS"
            } else {
                "HTTP"
            }
            .into(),
            duration_ms: r.timing.total_duration_ms,
            response_size: r.response.as_ref().and_then(|v| {
                v.content_length
                    .or_else(|| v.body.as_ref().map(|body| body.size as u64))
            }),
            replay_of: r.metadata.replay_of.clone(),
            capture: None,
        }),
        _ => None,
    }
}

// Cold history only contains proxy records. Copy display fields, never frames.
fn cold_summary(r: &TrafficListRecord) -> Row {
    Row {
        id: r.id.clone(),
        record_type: r.record_type.clone(),
        method: r.method.clone(),
        title: r.title.clone(),
        url: r.url.clone(),
        path: r.path.clone(),
        status_code: r.status_code,
        app_label: r.app_label.clone(),
        app_id: r.app_id.clone(),
        device_id: r.device_id.clone(),
        tunnel: r.source_type == "tunnel" || r.device_id.is_some(),
        inspection: match r.inspection_mode.as_deref() {
            Some("https_mitm") => Some(proxy::InspectionMode::HttpsMitm),
            Some("tls_passthrough") => Some(proxy::InspectionMode::TlsPassthrough),
            Some("raw_tcp") => Some(proxy::InspectionMode::RawTcp),
            Some("udp_unsupported") => Some(proxy::InspectionMode::UdpUnsupported),
            _ => None,
        },
        host: r.host.clone(),
        device_name: r.device_name.clone(),
        protocol: r.protocol.clone(),
        duration_ms: r.duration_ms,
        response_size: r.response_size,
        replay_of: r.replay_of.clone(),
        capture: None,
    }
}

#[derive(Default)]
pub(super) struct Inspector {
    filters: Filters,
    scopes: filters::Scopes,
    choices: Vec<(String, String)>,
    matched: usize,
    threads: replay::Threads,
    difference: Option<replay::Difference>,
    sending: bool,
    rows: Vec<Row>,
    groups: HashSet<String>,
    tree: bool,
    show_details: bool,
    revision: u64,
    selected: String,
    pub(super) ssl_feedback: Option<(bool, commands::ssl_proxying::HostUpdate)>,
    #[cfg(test)]
    ssl_result: Option<commands::ssl_proxying::HostUpdate>,
    record: Option<Arc<TrafficRecord>>,
    tab: usize,
    mode: usize,
    path: String,
    page: usize,
    formatted: body::Page,
    request: u64,
    lines: Vec<SharedString>,
}
const TABS: [(&str, &str); 9] = [
    ("Overview", "概览"),
    ("Request", "请求"),
    ("Response", "响应"),
    ("Timing", "耗时"),
    ("GraphQL", "GraphQL"),
    ("WS", "WS"),
    ("Tags", "标签"),
    ("Notes", "备注"),
    ("SSL", "SSL"),
];
fn pretty(value: impl serde::Serialize) -> String {
    serde_json::to_string_pretty(&value).unwrap_or_else(|e| e.to_string())
}

const DISPLAY_LIMIT: usize = 5000;
#[derive(Default)]
struct Projection {
    rows: Vec<Row>,
    matched: usize,
    choices: Vec<(String, String)>,
}

impl Row {
    fn protocol_label(&self) -> &str {
        use proxy::InspectionMode::*;
        match self.inspection {
            Some(HttpsMitm | TlsPassthrough) => "HTTPS",
            Some(RawTcp) => "TCP",
            Some(UdpUnsupported) => "UDP",
            _ => &self.protocol,
        }
    }
    fn origin(&self, locale: Locale) -> String {
        let source = if self.tunnel {
            locale.text("Tunnel", "隧道")
        } else {
            locale.text("Local", "本地")
        };
        let mut text = match self.inspection {
            Some(proxy::InspectionMode::HttpsMitm) => format!("🔓 HTTPS · MITM · {source}"),
            Some(proxy::InspectionMode::TlsPassthrough) => format!(
                "🔒 TLS · {} · {source}",
                locale.text("Pass-through", "透传")
            ),
            _ if self.protocol_label() == "HTTPS" => format!("🔒 HTTPS · {source}"),
            _ => format!("{} · {source}", self.protocol_label()),
        };
        for label in [
            self.device_name.as_ref().or(self.device_id.as_ref()),
            self.app_label.as_ref().or(self.app_id.as_ref()),
        ]
        .into_iter()
        .flatten()
        {
            text.push_str(" · ");
            text.push_str(label);
        }
        text
    }
    fn contains(&self, query: &str) -> bool {
        query.is_empty()
            || [
                Some(self.protocol_label()),
                self.method.as_deref(),
                Some(&self.title),
                self.url.as_deref(),
                self.path.as_deref(),
                self.app_label.as_deref(),
                self.host.as_deref(),
                self.device_name.as_deref(),
                self.capture.as_ref().map(|v| v.source.as_str()),
                self.capture.as_ref().map(|v| v.destination.as_str()),
            ]
            .into_iter()
            .flatten()
            .any(|text| text.to_lowercase().contains(query))
            || self
                .status_code
                .is_some_and(|n| n.to_string().contains(query))
    }
}

fn project(
    mut records: Vec<Row>,
    capture: bool,
    query: String,
    tree: bool,
    collapsed: HashSet<String>,
    filters: &Filters,
) -> Projection {
    let choices = if capture {
        vec![]
    } else {
        filters.choices(&records)
    };
    records.retain(|r| (capture || filters.matches(r)) && r.contains(&query));
    let matched = records.len();
    records.truncate(DISPLAY_LIMIT);
    if records.capacity() > DISPLAY_LIMIT {
        records.shrink_to_fit();
    }
    if tree && !capture {
        records.sort_by(|a, b| a.host.cmp(&b.host));
        let mut grouped = Vec::with_capacity(records.len());
        let mut records = records.into_iter().peekable();
        while let Some(first) = records.peek() {
            let host = first.host.clone();
            let key = host.as_deref().unwrap_or_default();
            let closed = collapsed.contains(key);
            let ix = grouped.len();
            grouped.push(Row::default());
            let mut count = 0;
            while let Some(row) = records.next_if(|r| r.host == host) {
                count += 1;
                if !closed {
                    grouped.push(row);
                }
            }
            grouped[ix] = Row {
                id: format!("group-{key}"),
                record_type: "Group".into(),
                title: format!("{} {}  ·  {count}", if closed { "▸" } else { "▾" }, key),
                host,
                ..Default::default()
            };
        }
        return Projection {
            rows: grouped,
            matched,
            choices,
        };
    }
    Projection {
        rows: records,
        matched,
        choices,
    }
}

impl Inspector {
    fn begin_detail(&mut self, id: String) -> u64 {
        self.selected = id;
        self.ssl_feedback = None;
        self.record = None;
        self.difference = None;
        self.request += 1;
        self.lines.clear();
        self.formatted = body::Page::default();
        self.page = 0;
        self.path.clear();
        self.request
    }
    fn accepts_detail(&self, id: &str, request: u64) -> bool {
        self.request == request && self.selected == id
    }
    pub(super) fn reset(&mut self) {
        self.revision += 1;
        self.rows.clear();
        self.matched = 0;
        self.choices.clear();
        self.filters.open = None;
        self.show_details = false;
        self.threads = Default::default();
        self.groups.clear();
        self.begin_detail(String::new());
    }
    fn apply_rows(&mut self, revision: u64, projection: Projection, expired: Option<String>) {
        if revision != self.revision {
            return;
        }
        self.rows = projection.rows;
        self.matched = projection.matched;
        self.choices = projection.choices;
        if expired.as_ref() == Some(&self.selected) {
            self.begin_detail(String::new());
        }
    }
}

impl Workspace {
    pub(super) fn clear_sessions(&self, w: &mut Window, cx: &mut Cx) {
        let answer = w.prompt(
            PromptLevel::Warning,
            self.t("Delete all sessions and packets?", "清空所有会话和数据包？"),
            None,
            &[self.t("Cancel", "取消"), self.t("Delete", "删除")],
            cx,
        );
        cx.spawn_in(w, async move |this, cx| {
            if answer.await != Ok(1) {
                return;
            }
            if let Err(e) = this.update_in(cx, |s, w, cx| {
                s.ins.reset();
                cx.notify();
                let b = s.backend.clone();
                s.run(
                    w,
                    cx,
                    async move { Ok(b.clear_traffic().await) },
                    |s, result, w, cx| {
                        s.ins.reset();
                        s.notes.update(cx, |n, cx| n.set_value("", w, cx));
                        s.tags.update(cx, |n, cx| n.set_value("", w, cx));
                        s.refresh(w, cx);
                        if let Err(error) = result {
                            w.push_notification(error, cx)
                        } else {
                            cx.emit(WorkspaceEvent::Cleared)
                        }
                    },
                )
            }) {
                eprintln!("{e}")
            }
        })
        .detach();
    }

    pub(super) fn refresh(&mut self, w: &Window, cx: &Cx) {
        if !matches!(self.route, Route::Proxy | Route::Capture) {
            return;
        }
        let query = self.query.read(cx).value().to_lowercase();
        let b = self.backend.clone();
        let capture = self.route == Route::Capture;
        let tree = self.ins.tree;
        let groups = self.ins.groups.clone();
        let filters = self.ins.filters.clone();
        self.ins.revision += 1;
        let revision = self.ins.revision;
        let selected = self.ins.selected.clone();
        self.run(
            w,
            cx,
            async move {
                let (hot, mut records) = {
                    let store = b.state.traffic_store.lock().await;
                    let hot = store.hot_records().to_vec();
                    let cold = if capture {
                        vec![]
                    } else {
                        store.cold_summaries().iter().map(cold_summary).collect()
                    };
                    (hot, cold)
                };
                let mut rows = Vec::with_capacity(hot.len() + records.len());
                rows.extend(hot.iter().filter_map(|record| hot_summary(record, capture)));
                rows.append(&mut records);
                let records = rows;
                // Check membership before search, grouping or the 5,000-row cap.
                let expired = (!selected.is_empty() && !records.iter().any(|r| r.id == selected))
                    .then_some(selected);
                let threads = replay::Threads::from_rows(&records);
                Ok((
                    project(records, capture, query, tree, groups, &filters),
                    expired,
                    threads,
                ))
            },
            move |s, (rows, expired, threads), _, _| {
                if revision == s.ins.revision {
                    s.ins.threads = threads;
                }
                s.ins.apply_rows(revision, rows, expired)
            },
        );
    }
    fn select(&mut self, id: &str, w: &mut Window, cx: &mut Cx) {
        let Some(row) = self.ins.rows.iter().find(|r| r.id == id) else {
            return;
        };
        if row.record_type == "Group" {
            let key = row.host.clone().unwrap_or_default();
            if !self.ins.groups.remove(&key) {
                self.ins.groups.insert(key);
            }
            self.refresh(w, cx);
            return;
        }
        self.select_detail(row.id.clone(), w, cx);
    }
    fn select_detail(&mut self, id: String, w: &mut Window, cx: &mut Cx) {
        let request = self.ins.begin_detail(id.clone());
        cx.notify();
        let b = self.backend.clone();
        self.run(
            w,
            cx,
            async move {
                let (record, root) = {
                    let store = b.state.traffic_store.lock().await;
                    let record = store.get_by_id(&id);
                    let root = record
                        .as_ref()
                        .and_then(|r| r.as_proxy()?.metadata.replay_of.as_ref())
                        .and_then(|id| store.get_by_id(id));
                    (record, root)
                };
                let difference = root.as_ref().and_then(|root| {
                    Some(replay::Difference::compare(
                        root.as_proxy()?,
                        record.as_ref()?.as_proxy()?,
                    ))
                });
                Ok((id, record, difference))
            },
            move |s, (id, r, difference), w, cx| {
                if !s.ins.accepts_detail(&id, request) {
                    return;
                }
                let Some(r) = r else {
                    s.ins.selected.clear();
                    w.push_notification(s.t("Session expired", "记录已过期"), cx);
                    return;
                };
                if let Some(r) = r.as_proxy() {
                    s.notes.update(cx, |n, cx| {
                        n.set_value(r.metadata.notes.clone().unwrap_or_default(), w, cx)
                    });
                    s.tags
                        .update(cx, |n, cx| n.set_value(r.metadata.tags.join(", "), w, cx));
                }
                s.ins.difference = difference;
                s.ins.record = Some(Arc::new(r));
                if s.route == Route::Proxy {
                    s.format(w, cx);
                }
            },
        );
    }
    fn format(&mut self, w: &Window, cx: &Cx) {
        let Some(record) = self.ins.record.clone() else {
            return;
        };
        let (tab, mode, path, page) = (
            self.ins.tab,
            self.ins.mode,
            self.ins.path.clone(),
            self.ins.page,
        );
        let query = self.find.read(cx).value().to_string();
        self.ins.request += 1;
        let request = self.ins.request;
        self.ins.lines.clear();
        self.ins.formatted = body::Page::default();
        self.run(
            w,
            cx,
            async move {
                let mut view = body::Page::default();
                if let Some(r) = record.as_proxy() {
                    let req = &r.request;
                    match tab {
                        0 => {
                            view.text = format!(
                                "{}  {}\n{}\n\n{}",
                                req.method,
                                req.uri,
                                r.response
                                    .as_ref()
                                    .map(|v| v.status_code.to_string())
                                    .unwrap_or_default(),
                                pretty(&r.metadata)
                            )
                        }
                        1 | 2 => {
                            let (headers, body) = if tab == 1 {
                                (pretty(&req.headers), req.body.as_ref())
                            } else if let Some(res) = &r.response {
                                (pretty(&res.headers), res.body.as_ref())
                            } else {
                                ("—".into(), None)
                            };
                            if let Some(b) = body {
                                view = body::format_body(b, mode, &path, &query, page)
                                    .unwrap_or_else(|e| body::Page {
                                        error: Some(e),
                                        ..Default::default()
                                    });
                                view.text = format!(
                                    "{headers}\n{} B  {}\n\n{}",
                                    b.size,
                                    if b.truncated { "[truncated]" } else { "" },
                                    view.text
                                );
                            } else {
                                view.text = headers
                            }
                        }
                        3 => view.text = pretty(&r.timing),
                        4 => {
                            view.text = req
                                .body
                                .as_ref()
                                .and_then(|b| body::bytes(b).ok())
                                .and_then(|v| serde_json::from_slice::<Value>(&v).ok())
                                .filter(|v| {
                                    v.get("query").is_some() || v.get("operationName").is_some()
                                })
                                .map(pretty)
                                .unwrap_or_else(|| req.query.clone().unwrap_or_else(|| "—".into()))
                        }
                        5 => view = body::ws_page(r, page),
                        8 => {
                            view.text = format!(
                                "TLS  ·  {}\n{}",
                                r.metadata.tls_enabled,
                                pretty(&r.metadata)
                            )
                        }
                        _ => {}
                    }
                }
                let mut lines = vec![];
                for line in view.text.lines() {
                    let mut part = line;
                    while part.len() > 2048 {
                        let cut = part.floor_char_boundary(2048);
                        lines.push(SharedString::from(part[..cut].to_string()));
                        part = &part[cut..];
                    }
                    lines.push(SharedString::from(part.to_string()));
                }
                view.text.clear();
                view.text.shrink_to_fit();
                Ok((view, lines))
            },
            move |s, (view, lines), _, _| {
                if request == s.ins.request {
                    s.ins.formatted = view;
                    s.ins.lines = lines
                }
            },
        );
    }
    pub(super) fn har(&self, import: bool, w: &Window, cx: &Cx) {
        self.har_selection(import, None, w, cx)
    }
    fn har_selection(&self, import: bool, ids: Option<Vec<String>>, w: &Window, cx: &Cx) {
        let b = self.backend.clone();
        if import {
            let reply = cx.prompt_for_paths(PathPromptOptions {
                files: true,
                directories: false,
                multiple: false,
                prompt: None,
            });
            self.run(
                w,
                cx,
                async move {
                    let Some(file) = reply
                        .await
                        .map_err(|e| e.to_string())?
                        .map_err(|e| e.to_string())?
                        .and_then(|mut v| v.pop())
                    else {
                        return Ok(None);
                    };
                    let content = tokio::fs::read_to_string(file)
                        .await
                        .map_err(|e| e.to_string())?;
                    let count = commands::traffic::import_traffic_har(&b.state, content).await?;
                    b.notify_traffic_changed();
                    Ok(Some(count))
                },
                |s, n, w, cx| {
                    if let Some(n) = n {
                        s.refresh(w, cx);
                        w.push_notification(format!("HAR · {n}"), cx)
                    }
                },
            );
        } else {
            let reply = cx.prompt_for_new_path(
                &dirs::download_dir().unwrap_or_default(),
                Some("Qianlier.har"),
            );
            self.run(
                w,
                cx,
                async move {
                    let Some(file) = reply
                        .await
                        .map_err(|e| e.to_string())?
                        .map_err(|e| e.to_string())?
                    else {
                        return Ok(None);
                    };
                    let text = commands::traffic::export_traffic_har(&b.state, ids).await?;
                    tokio::fs::write(&file, text)
                        .await
                        .map_err(|e| e.to_string())?;
                    Ok(Some(file))
                },
                |s, saved, w, cx| {
                    if let Some(file) = saved {
                        cx.emit(WorkspaceEvent::HarExported(file));
                        w.push_notification(s.t("HAR saved", "已导出 HAR"), cx)
                    }
                },
            );
        }
    }
    pub(super) fn toggle_tree(&mut self, w: &mut Window, cx: &mut Cx) {
        if self.route == Route::Proxy {
            self.ins.tree = !self.ins.tree;
            self.refresh(w, cx);
            cx.notify();
        }
    }
    fn row(&self, ix: usize, cx: &mut Cx) -> impl IntoElement + use<> {
        let r = &self.ins.rows[ix];
        let group = r.record_type == "Group";
        let url = r.url.clone().unwrap_or_else(|| r.title.clone());
        let label = self.t("Copy URL", "复制 URL");
        let id = r.id.clone();
        let mut row = h_flex()
            .id(SharedString::from(r.id.clone()))
            .w_full()
            .min_w_0()
            .overflow_hidden()
            .h_8()
            .when(r.capture.is_none(), |d| d.h_11())
            .gap_2()
            .px_2()
            .text_xs()
            .hover(|v| v.bg(cx.theme().muted))
            .when(r.id == self.ins.selected, |v| v.bg(cx.theme().accent))
            .on_click(cx.listener(move |s, _, w, cx| s.select(&id, w, cx)));
        if group {
            row = row.child(div().truncate().child(r.title.clone()))
        } else {
            let status = r.status_code.map(|n| n.to_string()).unwrap_or_default();
            let title = if let Some(raw) = &r.capture {
                format!("{} → {}", raw.source, raw.destination)
            } else if self.ins.tree {
                r.path.clone().unwrap_or_default()
            } else {
                url.clone()
            };
            if let Some(raw) = &r.capture {
                let ms = raw.timestamp.rem_euclid(86_400_000);
                row = row.child(div().w_24().flex_shrink_0().child(format!(
                    "{:02}:{:02}:{:02}.{:03}",
                    ms / 3_600_000,
                    ms / 60_000 % 60,
                    ms / 1000 % 60,
                    ms % 1000
                )));
            }
            let origin = if r.capture.is_none() {
                r.origin(self.locale())
            } else {
                String::new()
            };
            row = row
                .when(r.capture.is_none(), |d| {
                    d.aria_label(format!(
                        "{} {status} {title} · {origin}",
                        r.method.as_deref().unwrap_or_default()
                    ))
                })
                .child(
                    div()
                        .w_12()
                        .flex_shrink_0()
                        .child(r.method.clone().unwrap_or_else(|| r.protocol.clone())),
                )
                .when(r.capture.is_none(), |row| {
                    row.child(
                        div()
                            .w_8()
                            .flex_shrink_0()
                            .when(r.status_code.is_some_and(|n| n >= 400), |d| {
                                d.text_color(cx.theme().danger)
                            })
                            .child(status),
                    )
                })
                .child(
                    v_flex()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().child(title))
                        .when(r.capture.is_none(), |d| {
                            d.child(
                                div()
                                    .truncate()
                                    .text_color(cx.theme().muted_foreground)
                                    .child(origin),
                            )
                        }),
                )
                .child(
                    div().text_color(cx.theme().muted_foreground).child(
                        r.duration_ms.map(|v| format!("{v} ms")).unwrap_or_else(|| {
                            format!("{} B", r.response_size.unwrap_or_default())
                        }),
                    ),
                );
        }
        #[cfg(test)]
        let row = row.test_support();
        row.context_menu(move |m, _, _| {
            let url = url.clone();
            m.item(PopupMenuItem::new(label).on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(url.clone()))
            }))
        })
    }
    pub(super) fn workbench(&self, w: &Window, cx: &mut Cx) -> AnyElement {
        let cap = self.route == Route::Capture;
        let compact = w.viewport_size().width < w.rem_size() * 52.;
        let bar = h_flex()
            .flex_shrink_0()
            .px_2()
            .py_1()
            .gap_1()
            .child(
                button(
                    "run",
                    if self.status == "Running" {
                        self.t("Stop", "停止")
                    } else {
                        self.t("Start", "启动")
                    },
                )
                .disabled(!self.can_toggle(cx))
                .on_click(cx.listener(|s, _, w, cx| s.toggle(w, cx))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(Input::new(&self.query).id("traffic-query").small()),
            )
            .when(!cap, |bar| {
                bar.child(self.filter_button(cx))
                    .child(
                        button("tree", self.t("Hosts", "按主机"))
                            .selected(self.ins.tree)
                            .on_click(cx.listener(|s, _, w, cx| s.toggle_tree(w, cx))),
                    )
                    .when(!compact, |bar| {
                        bar.child(
                            button("import", self.t("Import HAR…", "导入 HAR…"))
                                .on_click(cx.listener(|s, _, w, cx| s.har(true, w, cx))),
                        )
                        .child(
                            button("export", self.t("Export HAR…", "导出 HAR…"))
                                .on_click(cx.listener(|s, _, w, cx| s.har(false, w, cx))),
                        )
                    })
            })
            .child(
                button("clear", self.t("Clear…", "清空…")).on_click(cx.listener(|s, _, w, cx| {
                    s.clear_sessions(w, cx);
                })),
            );
        let count = if self.ins.matched > DISPLAY_LIMIT {
            format!("{DISPLAY_LIMIT} / {}", self.ins.matched)
        } else {
            self.ins.matched.to_string()
        };
        let count = div()
            .id("record-count")
            .role(Role::Status)
            .aria_label(count.clone())
            .flex_shrink_0()
            .child(count);
        #[cfg(test)]
        let count = count.test_support();
        let left = v_flex()
            .size_full()
            .child(
                h_flex()
                    .bg(cx.theme().muted)
                    .h_7()
                    .px_2()
                    .text_xs()
                    .child(div().flex_1().min_w_0().truncate().child(if cap {
                        self.t(
                            "UTC                 Protocol   Source → Destination   ·   Bytes",
                            "UTC                协议       源 → 目标   ·   字节",
                        )
                    } else {
                        self.t(
                            "Method    Status    URL / Source",
                            "方法         状态     URL / 来源",
                        )
                    }))
                    .child(count),
            )
            .when(self.ins.rows.is_empty(), |d| {
                d.child(
                    div()
                        .p_4()
                        .text_color(cx.theme().muted_foreground)
                        .child(self.t("No matching traffic", "暂无匹配流量")),
                )
            })
            .child(
                uniform_list(
                    "sessions",
                    self.ins.rows.len(),
                    cx.processor(|s, range: std::ops::Range<usize>, _, cx| {
                        range.map(|ix| s.row(ix, cx)).collect()
                    }),
                )
                .w_full()
                .min_w_0()
                .flex_1()
                .min_h_0(),
            );
        if compact
            && !cap
            && let Some(field) = self.ins.filters.open
        {
            return v_flex()
                .size_full()
                .child(bar)
                .child(div().flex_1().min_h_0().child(self.filter_panel(field, cx)))
                .child(div().px_2().text_xs().child(format!(
                    "{} · {}",
                    self.t("Matches", "匹配记录"),
                    self.ins.matched
                )))
                .into_any_element();
        }
        if compact {
            let details = self.ins.show_details && !self.ins.selected.is_empty();
            let tools = h_flex()
                .px_2()
                .gap_1()
                .flex_shrink_0()
                .child(
                    button(
                        "toggle-details",
                        if details {
                            self.t("Sessions", "会话列表")
                        } else {
                            self.t("Details", "查看详情")
                        },
                    )
                    .disabled(self.ins.selected.is_empty())
                    .on_click(cx.listener(move |s, _, _, cx| {
                        s.ins.show_details = !details;
                        cx.notify()
                    })),
                )
                .when(!cap, |tools| {
                    tools
                        .child(
                            button("import", self.t("Import HAR…", "导入 HAR…"))
                                .on_click(cx.listener(|s, _, w, cx| s.har(true, w, cx))),
                        )
                        .child(
                            button("export", self.t("Export HAR…", "导出 HAR…"))
                                .on_click(cx.listener(|s, _, w, cx| s.har(false, w, cx))),
                        )
                });
            let panel = if details {
                div()
                    .id("compact-detail")
                    .size_full()
                    .child(
                        div()
                            .w_full()
                            .min_h(rems(26.))
                            .h_full()
                            .flex_shrink_0()
                            .child(self.details(cx)),
                    )
                    .overflow_y_scrollbar()
                    .into_any_element()
            } else {
                left.into_any_element()
            };
            return v_flex()
                .size_full()
                .child(bar)
                .child(tools)
                .child(div().flex_1().min_h_0().child(panel))
                .into_any_element();
        }
        let rem = w.rem_size();
        let split = h_resizable("workbench")
            .child(
                resizable_panel()
                    .size(rem * 29.)
                    .size_range(rem * 16.0..rem * 64.)
                    .child(left),
            )
            .child(resizable_panel().size_range(rem * 24.0..px(10000.)).child(
                if let Some(field) = self.ins.filters.open {
                    self.filter_panel(field, cx)
                } else {
                    self.details(cx)
                },
            ));
        v_flex()
            .size_full()
            .child(bar)
            .child(div().flex_1().min_h_0().child(split))
            .into_any_element()
    }

    fn details(&self, cx: &mut Cx) -> AnyElement {
        let Some(record) = &self.ins.record else {
            return div()
                .p_4()
                .text_color(cx.theme().muted_foreground)
                .child(self.t("Select a row to inspect traffic", "选择一条记录查看详情"))
                .into_any_element();
        };
        if self.route == Route::Capture
            && !self.ins.selected.is_empty()
            && matches!(record.as_ref(), TrafficRecord::Capture(_))
        {
            return routes::capture::details(Arc::clone(record), self.ins.request, self.locale());
        }
        let mut pane = v_flex().size_full().min_w_0().gap_1();
        if let Some(r) = record.as_proxy() {
            let mut tabs = h_flex().gap_1().flex_wrap();
            for (ix, &(en, zh)) in TABS.iter().enumerate() {
                tabs = tabs.child(
                    button(en, self.t(en, zh))
                        .selected(self.ins.tab == ix)
                        .on_click(cx.listener(move |s, _, w, cx| {
                            s.ins.tab = ix;
                            s.ins.page = 0;
                            s.ins.path.clear();
                            s.format(w, cx);
                            cx.notify();
                        })),
                );
            }
            pane = pane.children(self.replay_thread(r, cx)).child(tabs);
            let mut tools = h_flex()
                .gap_1()
                .flex_wrap()
                .child(
                    button("curl", self.t("Copy cURL…", "复制 cURL…"))
                        .on_click(cx.listener(|s, _, w, cx| s.copy_curl(w, cx))),
                )
                .child(
                    button(
                        "replay",
                        if self.ins.sending {
                            self.t("Sending…", "发送中…")
                        } else {
                            self.t("Replay…", "重放…")
                        },
                    )
                    .disabled(self.ins.sending)
                    .on_click(cx.listener(|s, _, w, cx| {
                        s.dispatch(DesktopCommand::ReplaySelected, w, cx);
                    })),
                );
            tools = tools.child(
                button("export-selected", self.t("Export selected…", "导出所选…")).on_click(
                    cx.listener(|s, _, w, cx| {
                        s.har_selection(false, Some(vec![s.ins.selected.clone()]), w, cx)
                    }),
                ),
            );
            if let Some(host) = r
                .request
                .host
                .as_deref()
                .map(commands::ssl_proxying::normalize_host)
            {
                let enabled = self.settings.ssl_proxying_hosts.contains(&host);
                tools = tools.child(
                    button(
                        "ssl-host",
                        if enabled {
                            self.t("Remove SSL host", "移除 SSL 主机")
                        } else {
                            self.t("Add SSL host", "添加 SSL 主机")
                        },
                    )
                    .on_click(cx.listener(move |s, _, w, cx| {
                        let b = s.backend.clone();
                        let host = host.clone();
                        let selected = s.ins.selected.clone();
                        #[cfg(test)]
                        let injected = s.ins.ssl_result.take();
                        s.run(
                            w,
                            cx,
                            async move {
                                #[cfg(test)]
                                if let Some(result) = injected {
                                    let mut settings = b.state.settings.lock().await;
                                    settings.ssl_proxying_hosts.retain(|h| h != &host);
                                    if !enabled {
                                        settings.ssl_proxying_hosts.push(host);
                                    }
                                    return Ok((result, settings.clone()));
                                }
                                let result =
                                    commands::ssl_proxying::update_host(host, !enabled, &b.state)
                                        .await?;
                                Ok((result, commands::settings::get_settings(&b.state).await?))
                            },
                            move |s, (result, settings), _, cx| {
                                s.settings = settings;
                                cx.emit(WorkspaceEvent::SettingsSaved {
                                    restart_required: result.restart_required,
                                });
                                if s.ins.selected == selected {
                                    s.ins.ssl_feedback = Some((enabled, result));
                                }
                            },
                        );
                    })),
                );
            }
            pane = pane.child(tools);
            if let Some((enabled, result)) = &self.ins.ssl_feedback {
                let message = match (result.running, *enabled, result.decrypting) {
                    (false, _, _) => self.t(
                        "Saved for the next proxy start.",
                        "已保存，下次启动代理时应用。",
                    ),
                    (true, false, false) => self.t(
                        "Saved. Restart the proxy to inspect this host.",
                        "已保存，重启代理后才能解密此主机。",
                    ),
                    (true, true, true) => self.t(
                        "Host removed. Global HTTPS inspection still applies.",
                        "已移除主机，全局 HTTPS 解密仍生效。",
                    ),
                    (true, _, true) => self.t(
                        "Saved. New connections will use HTTPS inspection.",
                        "已保存，新连接将启用 HTTPS 解密。",
                    ),
                    (true, _, false) => self.t(
                        "Host removed. New connections will pass through.",
                        "已移除主机，新连接将直接转发。",
                    ),
                };

                let status = div()
                    .id("ssl-feedback")
                    .role(Role::Status)
                    .aria_label(message)
                    .text_xs()
                    .child(message);
                #[cfg(test)]
                let status = status.test_support();
                pane = pane.child(status);
            }
            if self.ins.tab == 6 || self.ins.tab == 7 {
                let tags = self.ins.tab == 6;
                let editor = if tags {
                    Input::new(&self.tags).id("edit-tags").into_any_element()
                } else {
                    Textarea::new(&self.notes).h(rems(9.)).into_any_element()
                };
                return pane
                    .child(editor)
                    .child(button("save", self.t("Save", "保存")).on_click(cx.listener(
                        move |s, _, w, cx| {
                            let b = s.backend.clone();
                            let id = s.ins.selected.clone();
                            let text = s.notes.read(cx).value().to_string();
                            let values = s
                                .tags
                                .read(cx)
                                .value()
                                .split(',')
                                .map(str::trim)
                                .filter(|v| !v.is_empty())
                                .map(str::to_owned)
                                .collect();
                            s.run(
                                w,
                                cx,
                                async move {
                                    if tags {
                                        b.state
                                            .traffic_store
                                            .lock()
                                            .await
                                            .update_tags(&id, values)
                                            .map_err(|e| e.to_string())?;
                                    } else {
                                        commands::traffic::update_traffic_notes(
                                            &b.state,
                                            id.clone(),
                                            text,
                                        )
                                        .await?;
                                    }
                                    b.notify_traffic_changed();
                                    let record = b.state.traffic_store.lock().await.get_by_id(&id);
                                    Ok((id, record))
                                },
                                |s, (id, record), w, cx| {
                                    if s.ins.selected == id {
                                        s.ins.record = record.map(Arc::new);
                                        if s.ins.record.is_none() {
                                            s.ins.begin_detail(String::new());
                                        }
                                        s.format(w, cx);
                                    }
                                    w.push_notification(s.t("Saved", "已保存"), cx);
                                },
                            );
                        },
                    )))
                    .into_any_element();
            }
            if matches!(self.ins.tab, 1 | 2) {
                let body = if self.ins.tab == 1 {
                    r.request.body.as_ref()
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
                                    |s, text, w, cx| {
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
            let tree = matches!(self.ins.tab, 1 | 2) && self.ins.mode == 3;
            if tree || self.ins.tab == 5 {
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
                                if let Ok(re) = &*SYNTAX {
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
                                    .label(label)
                                    .on_click(cx.listener(move |s, _, w, cx| {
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
            .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained),
        )
        .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::{Inspector, Projection, Row, TrafficRecord, hot_summary, project};
    fn records() -> Vec<Row> {
        proxy::mock::create_mock_traffic_records()
            .into_iter()
            .map(|r| hot_summary(&TrafficRecord::Proxy(Box::new(r)), false).unwrap())
            .collect()
    }
    #[test]
    fn protocol_is_searchable_independently_of_method_and_url() {
        let mut row = records().remove(0);
        row.method = Some("GET".into());
        row.url = Some("/relative".into());
        row.protocol = "HTTPS".into();
        row.host = Some("example.test".into());
        row.title = "example.test".into();
        assert_eq!(
            project(
                vec![row],
                false,
                "https".into(),
                false,
                Default::default(),
                &Default::default()
            )
            .matched,
            1
        );
    }
    #[test]
    fn counts_before_cap_and_cold_origin_matches_hot() {
        let samples = proxy::mock::create_mock_traffic_records();
        for mut sample in samples {
            sample.metadata.replay_of = Some("thread-root".into());
            let record = TrafficRecord::Proxy(Box::new(sample));
            let hot = hot_summary(&record, false).unwrap();
            let cold = super::cold_summary(&super::TrafficListRecord::from_record(&record));
            assert_eq!(
                hot.origin(crate::Locale::En),
                cold.origin(crate::Locale::En)
            );
            assert_eq!(hot.protocol_label(), cold.protocol_label());
            assert_eq!(hot.replay_of.as_deref(), Some("thread-root"));
            assert_eq!(cold.replay_of, hot.replay_of);
        }
        let mut row = records().remove(0);
        row.host = Some("many.test".into());
        let rows = (0..5001)
            .map(|i| Row {
                id: i.to_string(),
                ..row.clone()
            })
            .collect();
        let projected = project(
            rows,
            false,
            String::new(),
            true,
            ["many.test".into()].into(),
            &Default::default(),
        );
        assert_eq!(projected.matched, 5001);
        assert_eq!(projected.rows.len(), 1);
    }
    #[test]
    fn a_b_a_uses_generation_even_when_id_matches() {
        let mut state = Inspector::default();
        let first = state.begin_detail("a".into());
        let middle = state.begin_detail("b".into());
        let last = state.begin_detail("a".into());
        assert!(!state.accepts_detail("a", first));
        assert!(!state.accepts_detail("b", middle));
        assert!(state.accepts_detail("a", last));
    }
    #[test]
    fn clear_rejects_pending_rows_detail_and_body() {
        let mut state = Inspector::default();
        let before = state.revision;
        let request = state.begin_detail("a".into());
        state.lines.push("sensitive".into());
        state.reset();
        state.apply_rows(
            before,
            Projection {
                rows: records(),
                ..Default::default()
            },
            None,
        );
        assert!(state.rows.is_empty() && state.selected.is_empty() && state.lines.is_empty());
        assert!(!state.accepts_detail("a", request));
        assert_ne!(state.request, request);
    }
    #[test]
    fn search_hides_but_eviction_invalidates() {
        let rows = records();
        let id = rows[0].id.clone();
        let mut state = Inspector::default();
        let pending = state.begin_detail(id.clone());
        let hidden = project(
            rows,
            false,
            "nonexistent-query-123456789".into(),
            false,
            Default::default(),
            &Default::default(),
        );
        assert!(hidden.rows.is_empty());
        state.apply_rows(state.revision, hidden, None);
        assert!(state.accepts_detail(&id, pending));
        state.apply_rows(state.revision, Projection::default(), Some(id.clone()));
        assert!(!state.accepts_detail(&id, pending));
        assert!(state.selected.is_empty());
    }
}
#[cfg(test)]
mod interactions {
    use super::{TrafficRecord, Workspace};
    use crate::{DesktopCommand, Route, WorkspaceEvent, mount};
    use gpui_kit::{
        AnyWindowHandle, AppContext, Entity, SharedString, TestAppContext, component::Root, px,
        size, test::TestWindowExt,
    };
    use qianlier::{
        Backend,
        model::traffic::RawTraffic,
        settings::{DaoSettings, NetworkMode},
    };
    use std::{
        cell::RefCell,
        rc::Rc,
        sync::Arc,
        time::{Duration, Instant},
    };

    mod replay_ui;

    struct Harness {
        owner: Arc<Backend>,
        window: AnyWindowHandle,
        view: Entity<Workspace>,
        events: Rc<RefCell<Vec<WorkspaceEvent>>>,
        runtime: tokio::runtime::Runtime,
    }
    impl Harness {
        fn new(cx: &mut TestAppContext) -> Self {
            Self::sized(cx, 1220., 790.)
        }
        fn sized(cx: &mut TestAppContext, width: f32, height: f32) -> Self {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let owner = runtime.block_on(async { Arc::new(Backend::for_ui_tests()) });
            cx.update(gpui_kit::init);
            let mut view = None;
            let events = Rc::new(RefCell::new(vec![]));
            let received = events.clone();
            let window = cx
                .open_window(size(px(width), px(height)), |w, cx| {
                    let workspace = mount(
                        owner.clone(),
                        runtime.handle().clone(),
                        DaoSettings::default(),
                        w,
                        cx,
                    );
                    cx.subscribe(&workspace, move |_, _, e: &WorkspaceEvent, _| {
                        received.borrow_mut().push(e.clone())
                    })
                    .detach();
                    view = Some(workspace.clone());
                    Root::new(workspace, w, cx)
                })
                .into();
            let harness = Self {
                owner,
                window,
                view: view.unwrap(),
                events,
                runtime,
            };
            harness.wait(cx, |s| s.subscriptions.len() == 2);
            harness
        }
        fn click(&self, cx: &mut TestAppContext, id: impl Into<SharedString>) {
            cx.update_window(self.window, |_, w, cx| {
                w.render_frame(cx);
                w.click(id.into(), cx);
            })
            .unwrap();
            cx.run_until_parked();
        }
        fn dispatch(&self, cx: &mut TestAppContext, cmd: DesktopCommand) {
            cx.update_window(self.window, |_, w, cx| {
                self.view.update(cx, |s, cx| s.dispatch(cmd, w, cx));
            })
            .unwrap();
        }
        fn wait(&self, cx: &mut TestAppContext, ready: impl Fn(&Workspace) -> bool) {
            // Drive both runtimes on GPUI’s deterministic test thread.
            let deadline = Instant::now() + Duration::from_secs(8);
            loop {
                self.runtime.block_on(tokio::task::yield_now());
                cx.run_until_parked();
                if cx.update(|cx| ready(self.view.read(cx))) {
                    return;
                }
                if Instant::now() > deadline {
                    cx.update(|cx| {
                        let s = self.view.read(cx);
                        panic!(
                            "timed out: route={:?}, rows={}, selection={}, events={:?}",
                            s.route,
                            s.ins.rows.len(),
                            s.ins.selected,
                            self.events.borrow()
                        );
                    });
                }
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }
    fn packet(value: u8) -> TrafficRecord {
        TrafficRecord::Capture(RawTraffic {
            timestamp: 42,
            source: "local".into(),
            destination: "example.test".into(),
            protocol: "UDP".into(),
            raw_bytes: vec![value],
            size: 1,
            captured_length: 1,
            metadata: Default::default(),
            truncated: false,
            layers: vec![],
        })
    }
    #[gpui_kit::test]
    fn same_timestamp_clicks_filter_eviction_and_clear(cx: &mut TestAppContext) {
        let app = Harness::new(cx);
        let store = &app.owner.state.traffic_store;
        let rows = {
            let mut store = store.blocking_lock();
            store.add_traffic_record(packet(11));
            store.add_traffic_record(packet(22));
            store.list_records()
        };
        let (a, b) = (rows[1].id.clone(), rows[0].id.clone());
        assert_ne!(a, b);
        cx.update(|cx| {
            app.view
                .update(cx, |s, _| s.pages.capture.hold_enumeration())
        });
        app.click(cx, "Capture");
        app.wait(cx, |s| s.route == Route::Capture && s.ins.rows.len() == 2);
        for (id, byte) in [(&a, 11), (&b, 22), (&a, 11)] {
            app.click(cx, id.clone());
            app.wait(cx,|s|s.ins.selected==*id && matches!(s.ins.record.as_deref(),Some(TrafficRecord::Capture(raw)) if raw.raw_bytes==[byte]));
            cx.update(|cx| {
                let state = &app.view.read(cx).ins;
                assert!(state.lines.is_empty() && state.formatted.text.is_empty());
            });
            println!("capture {id} → {byte}");
        }
        store.blocking_lock().add_traffic_record(packet(33));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| {
            s.ins.rows.len() == 3 && s.ins.selected == a && s.ins.rows[2].id == a
        });
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            w.click("traffic-query", cx);
            w.input("hidden", cx);
        })
        .unwrap();
        app.wait(cx, |s| {
            s.ins.rows.is_empty() && s.ins.selected == a && s.ins.record.is_some()
        });
        {
            let mut store = store.blocking_lock();
            for _ in 0..4998 {
                store.add_traffic_record(packet(44))
            }
            assert!(store.get_by_id(&a).is_none());
            assert!(store.get_by_id(&b).is_some());
        }
        cx.update_window(app.window, |_, w, cx| {
            app.view
                .read(cx)
                .query
                .clone()
                .update(cx, |q, cx| q.set_value("", w, cx));
        })
        .unwrap();
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| {
            s.ins.rows.len() == 5000
                && s.ins.selected.is_empty()
                && s.ins.record.is_none()
                && s.ins.rows.iter().all(|r| {
                    r.capture.as_ref().is_some_and(|v| {
                        v.timestamp == 42 && v.source == "local" && v.destination == "example.test"
                    }) && r.response_size == Some(1)
                        && r.protocol == "UDP"
                })
        });
        app.click(cx, "clear");
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer("取消");
        cx.run_until_parked();
        assert_eq!(store.blocking_lock().len(), 5000);
        app.click(cx, "clear");
        cx.simulate_prompt_answer("删除");
        app.wait(cx, |s| {
            s.ins.rows.is_empty() && app.events.borrow().contains(&WorkspaceEvent::Cleared)
        });
        assert!(store.blocking_lock().is_empty());
        app.click(cx, "Proxy");
        app.wait(cx, |s| s.route == Route::Proxy && s.ins.selected.is_empty());
    }
    #[cfg(unix)]
    #[gpui_kit::test]
    fn status_tracks_live_ports_and_recovers_lag_across_routes(cx: &mut TestAppContext) {
        use qianlier::service::tunnel::BindPolicy;
        const CHILD: &str = "QIANLIER_STATUS_LAB";
        let Some(home) = std::env::var_os(CHILD) else {
            let dir = tempfile::tempdir().unwrap();
            let status = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact","inspector::interactions::status_tracks_live_ports_and_recovers_lag_across_routes","--nocapture"])
                .env(CHILD,dir.path()).env("HOME",dir.path()).env("XDG_CONFIG_HOME",dir.path())
                .env("XDG_DATA_HOME",dir.path()).status().unwrap();
            assert!(status.success() && dir.path().join("passed").exists());
            return;
        };
        assert!(DaoSettings::config_dir().starts_with(&home));
        let app = Harness::new(cx);
        let bind = || std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let sockets = [bind(), bind(), bind(), bind(), bind()];
        let [http, https, next, tls, gateway] =
            sockets.each_ref().map(|l| l.local_addr().unwrap().port());
        let gateway_owner = &app.owner.gateway;
        assert!(
            gateway_owner
                .bind_policy()
                .to_socket_addr()
                .unwrap()
                .ip()
                .is_loopback()
        );
        drop(sockets);
        app.runtime.block_on(async {
            gateway_owner
                .start_with_policy(BindPolicy {
                    host: "127.0.0.1".into(),
                    port: gateway,
                })
                .await
                .unwrap();
            gateway_owner.stop().await;
        });
        let save = |cx: &mut TestAppContext, plain, secure| {
            cx.update_window(app.window, |_, w, cx| {
                app.view.update(cx, |s, cx| {
                    s.patch_settings(w, cx, move |settings| {
                        settings.http_port = Some(plain);
                        settings.https_port = Some(secure);
                        settings.ssl_proxying_enabled = false;
                        settings.storage_enabled = false;
                        Ok(())
                    })
                });
            })
            .unwrap();
            app.wait(cx, |s| s.settings.http_port == Some(plain));
        };
        save(cx, http, https);
        app.click(cx, "run");
        app.wait(cx, |s| {
            s.status == "Running" && s.settings.network_mode == NetworkMode::Proxy
        });
        assert_eq!(gateway_owner.state().as_str(), "listening");
        save(cx, next, tls);
        assert_eq!(DaoSettings::load_from_file().https_port, Some(tls));
        app.click(cx, "Capture");
        assert_eq!(
            DaoSettings::load_from_file().network_mode,
            NetworkMode::Proxy
        );
        // The current-thread backend cannot consume until we yield. Deliberately
        // overrun both the 1,024-record relay and the 32-update telemetry queue.
        for _ in 0..1031 {
            app.owner.state.traffic_tx.send(packet(1)).unwrap();
        }
        app.wait(cx, |s| s.dropped == 7);
        let telemetry = app.owner.state.service.blocking_lock().dropped_traffic();
        for _ in 0..40 {
            telemetry.record(2);
        }
        app.wait(cx, |s| s.dropped == 87);
        cx.update(|cx| {
            let s = app.view.read(cx);
            assert_eq!(s.route, Route::Proxy);
            assert_eq!(
                s.service_label(),
                format!("运行中 · HTTP {http} / HTTPS {https} · 需重启")
            );
        });
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let status = w.find("service-status");
            assert!(status.visible());
            assert_eq!(
                status.label(),
                Some(
                    format!("运行中 · HTTP {http} / HTTPS {https} · 需重启 · 丢弃记录 87").as_str()
                )
            );
        })
        .unwrap();
        for route in ["Settings", "Proxy", "Settings", "Proxy"] {
            app.click(cx, route);
        }
        cx.update(|cx| {
            let s = app.view.read(cx);
            assert_eq!(s.subscriptions.len(), 2);
            assert_eq!(s.dropped, 87);
        });
        app.click(cx, "run");
        app.wait(cx, |s| s.status == "Idle" && s.running.is_none());
        app.click(cx, "run");
        app.wait(cx, |s| {
            s.dropped == 0 && s.service_label() == format!("运行中 · HTTP {next} / HTTPS {tls}")
        });
        telemetry.record(4);
        app.wait(cx, |s| s.dropped == 4);
        app.click(cx, "run");
        app.wait(cx, |s| s.status == "Idle");
        assert_eq!(gateway_owner.state().as_str(), "idle");
        app.click(cx, "Settings");
        app.click(cx, "mode-capture");
        app.wait(cx, |s| {
            s.settings.network_mode == NetworkMode::Capture && s.dropped == 0
        });
        assert_eq!(
            DaoSettings::load_from_file().network_mode,
            NetworkMode::Capture
        );
        let events = app.events.borrow();
        let transitions = events
            .iter()
            .filter_map(|e| match e {
                WorkspaceEvent::ServiceChanged(s) => Some(s.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(
            transitions,
            ["Starting", "Running", "Stopping", "Idle"].repeat(2)
        );
        std::fs::write(std::path::PathBuf::from(home).join("passed"), []).unwrap();
    }

    #[gpui_kit::test]
    fn service_failure_updates_without_traffic(cx: &mut TestAppContext) {
        let app = Harness::new(cx);
        app.runtime.block_on(async {
            let mut service = app.owner.state.service.lock().await;
            service.set_mode(NetworkMode::Vpn).unwrap();
            assert!(service.connect(&DaoSettings::default()).await.is_err());
        });
        app.wait(cx, |s| s.status().starts_with("Failed"));
        assert!(
            app.events
                .borrow()
                .contains(&WorkspaceEvent::ServiceChanged("Starting".into()))
        );
        assert!(!app.owner.revision.has_changed().unwrap());
    }

    #[gpui_kit::test]
    fn host_commands_dispatch_once_and_har_reports_only_success(cx: &mut TestAppContext) {
        let app = Harness::new(cx);
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("selected.har");
        let store = &app.owner.state.traffic_store;
        let fixture = proxy::mock::create_mock_traffic_records().remove(0);
        let id = fixture.id.clone();
        store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(fixture)));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.len() == 1);
        app.dispatch(cx, DesktopCommand::Search);
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(w.find("traffic-query").focused(), Some(true));
            w.input("empty-filter", cx);
        })
        .unwrap();
        app.wait(cx, |s| s.ins.rows.is_empty());
        app.dispatch(cx, DesktopCommand::ClearSearch);
        app.wait(cx, |s| s.ins.rows.len() == 1);
        app.dispatch(cx, DesktopCommand::ToggleTree);
        app.wait(cx, |s| s.ins.tree && s.ins.rows.len() == 2);
        let group = cx.update(|cx| app.view.read(cx).ins.rows[0].id.clone());
        app.click(cx, group.clone());
        app.wait(cx, |s| s.ins.rows.len() == 1);
        app.click(cx, group);
        app.wait(cx, |s| s.ins.rows.len() == 2);
        app.click(cx, id);
        app.wait(cx, |s| s.ins.record.is_some());
        app.dispatch(cx, DesktopCommand::ReplaySelected);
        app.click(cx, "replay-cancel");
        cx.run_until_parked();
        assert!(!cx.has_pending_prompt());
        assert_eq!(store.blocking_lock().len(), 1);
        app.dispatch(cx, DesktopCommand::ExportHar);
        assert!(cx.did_prompt_for_new_path());
        cx.simulate_new_path_selection(|_| None);
        assert!(!cx.did_prompt_for_new_path());
        app.wait(cx, |_| true);
        assert!(!file.exists());
        let exports = || {
            app.events
                .borrow()
                .iter()
                .filter(|e| matches!(e, WorkspaceEvent::HarExported(_)))
                .count()
        };
        assert_eq!(exports(), 0);
        app.dispatch(cx, DesktopCommand::ExportHar);
        cx.simulate_new_path_selection(|_| Some(dir.path().to_owned()));
        app.wait(cx, |_| {
            app.events
                .borrow()
                .iter()
                .any(|e| matches!(e, WorkspaceEvent::Notice(_)))
        });
        assert_eq!(exports(), 0);
        app.click(cx, "export-selected");
        cx.simulate_new_path_selection(|_| Some(file.clone()));
        app.wait(cx, |_| exports() == 1);
        assert!(
            app.events
                .borrow()
                .contains(&WorkspaceEvent::HarExported(file.clone()))
        );
        let data: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!(data["log"]["entries"].as_array().unwrap().len(), 1);
        app.click(cx, "clear");
        cx.simulate_prompt_answer("删除");
        app.wait(cx, |_| {
            app.events.borrow().contains(&WorkspaceEvent::Cleared)
        });
        let broken = dir.path().join("broken.har");
        std::fs::write(&broken, "broken").unwrap();
        app.dispatch(cx, DesktopCommand::ImportHar);
        cx.simulate_path_prompt_response(|_| Some(vec![broken]));
        app.wait(cx, |_| {
            app.events
                .borrow()
                .iter()
                .filter(|e| matches!(e, WorkspaceEvent::Notice(_)))
                .count()
                == 2
        });
        assert!(store.blocking_lock().is_empty());
        app.dispatch(cx, DesktopCommand::ImportHar);
        cx.simulate_path_prompt_response(|_| Some(vec![file]));
        app.wait(cx, |s| s.ins.rows.iter().any(|r| r.record_type == "Proxy"));
        assert_eq!(store.blocking_lock().len(), 1);
        assert_eq!(exports(), 1);
        app.dispatch(cx, DesktopCommand::CertificateGuide);
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer("关闭");
        app.wait(cx, |s| s.route == Route::Devices);
    }

    #[gpui_kit::test]
    fn ssl_host_feedback_and_restart_scope(cx: &mut TestAppContext) {
        use qianlier::commands::ssl_proxying::HostUpdate;
        let app = Harness::new(cx);
        let fixture = proxy::mock::create_mock_traffic_records().remove(0);
        let id = fixture.id.clone();
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(fixture)));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.len() == 1);
        app.click(cx, id);
        app.wait(cx, |s| s.ins.record.is_some());
        app.click(cx, "SSL");
        // Alternate addition and removal. The fourth result still needs a
        // restart for an unrelated change, but this host is no longer pending.
        for (i, (running, decrypting, restart_required, expected)) in [
            (true, false, true, "已保存，重启代理后才能解密此主机。"),
            (true, false, false, "已移除主机，新连接将直接转发。"),
            (true, true, false, "已保存，新连接将启用 HTTPS 解密。"),
            (true, false, true, "已移除主机，新连接将直接转发。"),
            (false, false, false, "已保存，下次启动代理时应用。"),
            (true, true, false, "已移除主机，全局 HTTPS 解密仍生效。"),
        ]
        .into_iter()
        .enumerate()
        {
            cx.update(|cx| {
                app.view.update(cx, |s, _| {
                    s.ins.ssl_result = Some(HostUpdate {
                        running,
                        decrypting,
                        restart_required,
                    })
                })
            });
            app.click(cx, "ssl-host");
            app.wait(cx, |s| {
                s.restart_required == restart_required
                    && app
                        .events
                        .borrow()
                        .iter()
                        .filter(|e| matches!(e, WorkspaceEvent::SettingsSaved { .. }))
                        .count()
                        == i + 1
            });
            cx.update_window(app.window, |_, w, cx| {
                w.render_frame(cx);
                let feedback = w.find("ssl-feedback");
                assert!(feedback.visible());
                assert_eq!(feedback.label(), Some(expected));
                println!(
                    "ssl-host step={} restart={} feedback={expected}",
                    i + 1,
                    restart_required
                );
            })
            .unwrap();
        }
    }

    #[gpui_kit::test]
    fn minimum_window_inspects_and_returns_to_selected_row(cx: &mut TestAppContext) {
        let app = Harness::sized(cx, 480., 320.);
        let mut row = proxy::mock::create_mock_traffic_records().remove(0);
        row.id = "compact".into();
        row.request.uri = format!("https://example.test/{}", "路径".repeat(1500));
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(row)));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.matched == 1);
        app.click(cx, "locale");
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let row = w.find("compact");
            assert!(row.visible() && row.bounds().right() <= px(480.));
        })
        .unwrap();
        app.click(cx, "compact");
        app.wait(cx, |s| s.ins.record.is_some());
        app.click(cx, "toggle-details");
        app.click(cx, "Request");
        app.click(cx, "toggle-details");
        app.click(cx, "filters");
        app.click(cx, "protocols");
        app.wait(cx, |s| !s.ins.choices.is_empty());
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let value = app.view.read(cx).ins.choices[0].0.clone();
            let id = format!("filter-Protocol-{value}");
            assert!(w.find(id.clone()).visible());
            w.click(id, cx);
        })
        .unwrap();
        app.click(cx, "filters");
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.find("compact").visible());
            assert_eq!(app.view.read(cx).ins.selected, "compact");
            assert_eq!(app.view.read(cx).ins.tab, 1);
            for id in [
                "run",
                "tree",
                "traffic-query",
                "filters",
                "clear",
                "toggle-details",
                "import",
                "export",
            ] {
                let item = w.find(id);
                assert!(
                    item.visible() && item.bounds().right() <= px(480.),
                    "{id} {:?}",
                    item.bounds()
                );
            }
        })
        .unwrap();
    }
    #[gpui_kit::test]
    fn proxy_scope_filters_compose_and_count_real_sessions(cx: &mut TestAppContext) {
        let app = Harness::new(cx);
        let store = &app.owner.state.traffic_store;
        let mut base = proxy::mock::create_mock_traffic_records().remove(0);
        base.request.host = Some("scope.example.test".into());
        base.request.uri = "https://scope.example.test/path".into();
        base.request.method = "GET".into();
        base.response.as_mut().unwrap().status_code = 201;
        base.metadata.tls_enabled = true;
        base.metadata.device_name = Some("Phone".into());
        base.metadata.device_id = Some("phone-1".into());
        base.metadata.source = proxy::TrafficSource::Tunnel;
        base.metadata.inspection_mode = Some(proxy::InspectionMode::HttpsMitm);
        base.set_source_app(proxy::SourceApp {
            name: Some("Browser".into()),
            bundle_id: Some("test.browser".into()),
            ..Default::default()
        });
        for i in 0..7 {
            let mut r = base.clone();
            r.id = format!("sample-{i}");
            match i {
                1 => {
                    r.metadata.source = proxy::TrafficSource::Proxy;
                    r.metadata.device_id = None;
                    r.metadata.device_name = None;
                }
                2 => r.metadata.device_id = Some("phone-2".into()),
                3 => r.metadata.source_app.as_mut().unwrap().bundle_id = Some("test.other".into()),
                4 => r.request.method = "POST".into(),
                5 => r.response.as_mut().unwrap().status_code = 404,
                6 => {
                    r.metadata.inspection_mode = None;
                    r.metadata.tls_enabled = false;
                }
                _ => {}
            }
            store
                .blocking_lock()
                .add_traffic_record(TrafficRecord::Proxy(Box::new(r)));
        }
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.matched == 7);
        app.click(cx, "sample-0");
        app.wait(cx, |s| s.ins.record.is_some());
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            let row = w.find("sample-0");
            let title = row.label().unwrap();
            assert!(
                title.contains("🔓 HTTPS · MITM") && title.contains("Phone · Browser"),
                "{title}"
            );
        })
        .unwrap();
        app.click(cx, "filters");
        for (ix, (tab, field, value)) in [
            ("scope", "Source", "Tunnel"),
            ("devices", "Device", "phone-1"),
            ("apps", "App", "test.browser"),
            ("methods", "Method", "GET"),
            ("statuses", "Status", "2xx"),
            ("protocols", "Protocol", "HTTPS"),
        ]
        .into_iter()
        .enumerate()
        {
            app.click(cx, tab);
            app.wait(cx, |s| s.ins.choices.iter().any(|v| v.0 == value));
            app.click(cx, format!("filter-{field}-{value}"));
            app.wait(cx, |s| s.ins.matched == 6 - ix);
        }
        app.click(cx, "filter-Protocol-HTTP");
        app.wait(cx, |s| s.ins.matched == 2);
        app.click(cx, "filters");
        app.click(cx, "tree");
        app.wait(cx, |s| s.ins.rows.len() == 3);
        app.click(cx, "group-scope.example.test");
        app.wait(cx, |s| s.ins.rows.len() == 1 && s.ins.matched == 2);
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert_eq!(w.find("record-count").label(), Some("2"));
        })
        .unwrap();
        base.id = "newer".into();
        store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(base)));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| {
            s.ins.matched == 3
                && s.ins.rows.len() == 1
                && s.ins.selected == "sample-0"
                && s.ins.record.is_some()
        });
        app.click(cx, "filters");
        app.click(cx, "scope-name");
        cx.update_window(app.window, |_, w, cx| w.input("Lab", cx))
            .unwrap();
        app.click(cx, "save-scope");
        app.click(cx, "reset-filters");
        app.wait(cx, |s| s.ins.matched == 8);
        app.click(cx, "use-scope-Lab");
        app.wait(cx, |s| s.ins.matched == 5);
        app.click(cx, "forget-scope-Lab");
        cx.update_window(app.window, |_, w, cx| {
            w.render_frame(cx);
            assert!(w.try_find("use-scope-Lab").is_none());
        })
        .unwrap();
        app.click(cx, "filters");
        app.click(cx, "clear");
        cx.simulate_prompt_answer("删除");
        app.wait(cx, |s| {
            s.ins.matched == 0
                && s.ins.rows.is_empty()
                && s.ins.selected.is_empty()
                && s.ins.record.is_none()
        });
    }
    #[gpui_kit::test]
    fn proxy_tree_filter_and_body_modes_share_the_selected_session(cx: &mut TestAppContext) {
        let app = Harness::new(cx);
        let mut fixture = proxy::mock::create_mock_traffic_records().remove(0);
        fixture.request.host = Some("paging.example.test".into());
        let data = serde_json::json!({"a/b~":(0..101).collect::<Vec<_>>()}).to_string();
        fixture.request.body = Some(proxy::BodyRecord::new_text(data.clone(), false));
        let id = fixture.id.clone();
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(fixture)));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.len() == 1);
        app.click(cx, id.clone());
        app.wait(cx, |s| s.ins.record.is_some());
        app.click(cx, "tree");
        app.wait(cx, |s| s.ins.rows.len() == 2);
        app.click(cx, "group-paging.example.test");
        app.wait(cx, |s| {
            s.ins.rows.len() == 1 && s.ins.rows[0].record_type == "Group" && s.ins.selected == id
        });
        app.click(cx, "group-paging.example.test");
        app.wait(cx, |s| s.ins.rows.len() == 2 && s.ins.rows[1].id == id);
        app.dispatch(cx, DesktopCommand::ToggleTree);
        app.wait(cx, |s| s.ins.rows.len() == 1 && s.ins.rows[0].id == id);
        app.click(cx, "traffic-query");
        cx.update_window(app.window, |_, w, cx| w.input("unmatched.invalid", cx))
            .unwrap();
        app.wait(cx, |s| s.ins.rows.is_empty() && s.ins.selected == id);
        app.dispatch(cx, DesktopCommand::ClearSearch);
        app.wait(cx, |s| s.ins.rows.len() == 1 && s.ins.rows[0].id == id);
        app.click(cx, "Request");
        app.click(cx, "Pretty");
        app.wait(cx, |s| {
            s.ins.lines.iter().any(|line| line.contains("\"a/b~\": ["))
        });
        app.click(cx, "Raw");
        app.wait(cx, |s| s.ins.lines.iter().any(|line| line.as_ref() == data));
        app.click(cx, "Hex");
        app.wait(cx, |s| {
            s.ins
                .lines
                .iter()
                .any(|line| line.contains("7b 22 61 2f 62 7e"))
        });
        app.click(cx, "JSON");
        app.wait(cx, |s| s.ins.formatted.nodes.len() == 1);
        app.click(cx, "node-/a~1b~0");
        app.wait(cx, |s| {
            s.ins.formatted.nodes.len() == 100 && s.ins.formatted.more
        });
        app.click(cx, "next");
        app.wait(cx, |s| {
            s.ins.page == 1
                && s.ins.formatted.nodes.len() == 1
                && s.ins.formatted.nodes[0].0 == "/a~1b~0/100"
        });
        app.click(cx, "up");
        app.wait(cx, |s| {
            s.ins.page == 0 && s.ins.path.is_empty() && s.ins.formatted.nodes.len() == 1
        });
        app.click(cx, "body-query");
        cx.update_window(app.window, |_, w, cx| w.input("100", cx))
            .unwrap();
        app.click(cx, "find");
        app.wait(cx, |s| {
            s.ins.formatted.nodes.len() == 1
                && s.ins.formatted.nodes[0].0 == "/a~1b~0/100"
                && s.ins.selected == id
        });
    }

    #[gpui_kit::test]
    fn stored_ws_frames_survive_refresh_and_page_in_both_directions(cx: &mut TestAppContext) {
        let app = Harness::new(cx);
        let mut tracker = proxy::tunnel::WsConnectionTracker::new(
            "ws.example.test".into(),
            ([127, 0, 0, 1], 1234).into(),
            ([127, 0, 0, 1], 5678).into(),
            None,
        );
        tracker.observe(b"\x81\x85\x37\xfa\x21\x3d\x7f\x9f\x4d\x51\x58", true);
        tracker.observe(b"\x82\x02\x01\x02", false);
        for _ in 2..101 {
            tracker.observe(b"\x89\x00", false);
        }
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        tracker.finish(&tx);
        let record = rx.try_recv().unwrap();
        assert_eq!(record.ws_frames[0].payload_bytes, b"Hello");
        let id = record.id.clone();
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(record)));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.len() == 1);
        app.click(cx, id);
        app.wait(cx, |s| s.ins.record.is_some());
        app.click(cx, "WS");
        let first = |s: &Workspace| s.ins.tab == 5 && s.ins.page == 0 && s.ins.formatted.more;
        app.wait(cx, first);
        cx.update(|cx| {
            let s = app.view.read(cx);
            let lines = &s.ins.lines;
            assert_eq!(lines[0].as_ref(), "#0  C → S  Text  5 B");
            assert_eq!(lines[1].as_ref(), "\"Hello\"");
            assert_eq!(lines[2].as_ref(), "#1  S → C  Binary  2 B");
            assert!(lines[3].contains("01 02"));
            assert_eq!(lines.last().unwrap().as_ref(), "#99  S → C  Ping  0 B");
        });
        app.click(cx, "next");
        app.wait(cx, |s| s.ins.page == 1 && s.ins.lines.len() == 1);
        cx.update(|cx| {
            let s = app.view.read(cx);
            assert_eq!(s.ins.lines[0].as_ref(), "#100  S → C  Ping  0 B");
            assert!(!s.ins.formatted.more);
        });
        app.click(cx, "prev");
        app.wait(cx, first);
    }

    #[gpui_kit::test]
    fn save_notes_and_tags_without_clobbering_each_other(cx: &mut TestAppContext) {
        let app = Harness::new(cx);
        let fixture = proxy::mock::create_mock_traffic_records().remove(0);
        let id = fixture.id.clone();
        app.owner
            .state
            .traffic_store
            .blocking_lock()
            .add_traffic_record(TrafficRecord::Proxy(Box::new(fixture)));
        app.dispatch(cx, DesktopCommand::Refresh);
        app.wait(cx, |s| s.ins.rows.len() == 1);
        app.click(cx, id);
        app.wait(cx, |s| s.ins.record.is_some());
        app.click(cx, "Tags");
        cx.update_window(app.window, |_, w, cx| {
            app.view
                .read(cx)
                .tags
                .clone()
                .update(cx, |n, cx| n.set_value("", w, cx));
        })
        .unwrap();
        app.click(cx, "edit-tags");
        cx.update_window(app.window, |_, w, cx| w.input("alpha, beta", cx))
            .unwrap();
        app.click(cx, "save");
        app.wait(cx, |s| {
            s.ins
                .record
                .as_ref()
                .and_then(|r| r.as_proxy())
                .is_some_and(|p| p.metadata.tags == ["alpha", "beta"])
        });
        app.click(cx, "Notes");
        cx.update_window(app.window, |_, w, cx| {
            app.view
                .read(cx)
                .notes
                .clone()
                .update(cx, |n, cx| n.set_value("备注", w, cx));
        })
        .unwrap();
        app.click(cx, "save");
        app.wait(cx, |s| {
            s.ins
                .record
                .as_ref()
                .and_then(|r| r.as_proxy())
                .is_some_and(|p| {
                    p.metadata.notes.as_deref() == Some("备注")
                        && p.metadata.tags == ["alpha", "beta"]
                })
        });
        cx.update_window(app.window, |_, w, cx| {
            app.view
                .read(cx)
                .notes
                .clone()
                .update(cx, |n, cx| n.set_value("", w, cx));
        })
        .unwrap();
        app.click(cx, "save");
        app.wait(cx, |s| {
            s.ins
                .record
                .as_ref()
                .and_then(|r| r.as_proxy())
                .is_some_and(|p| p.metadata.notes.is_none() && p.metadata.tags == ["alpha", "beta"])
        });
    }
}
