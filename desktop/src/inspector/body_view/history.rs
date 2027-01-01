//! A 304 never borrows bytes. Only link to a separately inspectable capture.
use super::*;
use body::representation::{Headers, values};

#[cfg(test)]
thread_local! {
    static COLD_DETAIL_TRACE: std::cell::RefCell<ColdDetailTrace> = std::cell::RefCell::new(ColdDetailTrace::default());
}

#[cfg(test)]
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct ColdDetailTrace {
    attempted_ids: Vec<String>,
    loaded_ids: Vec<String>,
    matched_ids: Vec<String>,
}

fn single<'a>(headers: &'a Headers, name: &'a str) -> Option<&'a str> {
    let mut fields = values(headers, name);
    let first = fields.next()?;
    (fields.next().is_none() && !first.is_empty()).then_some(first)
}

fn eligible(r: &proxy::TrafficRecord) -> bool {
    let m = &r.metadata;
    r.request.method == "GET"
        && r.request.host.as_ref().is_some_and(|host| !host.is_empty())
        && m.connection_id.as_ref().is_some_and(|v| !v.is_empty())
        && m.replay_of.is_none()
        && (m.source == proxy::TrafficSource::Proxy
            || (m.source == proxy::TrafficSource::Tunnel
                && m.device_id.as_ref().is_some_and(|v| !v.is_empty())))
        && !r.request.body_omitted()
        && r.request
            .body
            .as_ref()
            .is_none_or(|b| !b.truncated && b.size == 0)
        && r.request.headers.iter().all(|(k, v)| {
            !matches!(
                k.to_ascii_lowercase().as_str(),
                "range" | "if-range" | "if-match" | "if-unmodified-since"
            ) && !v.is_empty()
                && !v
                    .iter()
                    .any(|s| matches!(s.trim(), "<binary>" | "[redacted]"))
        })
}

fn validator(req: &Headers, previous: &Headers, current: &Headers) -> bool {
    if values(req, "if-none-match").next().is_some() {
        let Some(tag) = single(req, "if-none-match") else {
            return false;
        };
        // No wildcard, lists or weak comparisons: this links to exact bytes.
        tag.len() >= 2
            && tag.starts_with('"')
            && tag.ends_with('"')
            && tag[1..tag.len() - 1]
                .bytes()
                .all(|b| b == 0x21 || (0x23..=0x7e).contains(&b))
            && single(previous, "etag") == Some(tag)
            && single(current, "etag") == Some(tag)
            && values(current, "last-modified")
                .all(|v| single(previous, "last-modified") == Some(v))
    } else {
        let Some(date) = single(req, "if-modified-since") else {
            return false;
        };
        httpdate::parse_http_date(date).is_ok()
            && single(previous, "last-modified") == Some(date)
            && single(current, "last-modified") == Some(date)
            && values(previous, "etag").eq(values(current, "etag"))
    }
}

pub(in crate::inspector) fn matches(
    current: &proxy::TrafficRecord,
    old: &proxy::TrafficRecord,
) -> bool {
    let (Some(now), Some(then)) = (&current.response, &old.response) else {
        return false;
    };
    let (a, b) = (&current.metadata, &old.metadata);
    let (r, p) = (&current.request, &old.request);
    if now.status_code != 304
        || then.status_code != 200
        || current.metadata.connection_id != old.metadata.connection_id
        || r.uri != p.uri
        || !eligible(current)
        || !eligible(old)
        || current.id == old.id
        || old.timing.start_time >= current.timing.start_time
        || old
            .timing
            .end_time
            .is_none_or(|end| end > current.timing.start_time)
        || a.client_addr != b.client_addr
        || a.server_addr != b.server_addr
        || a.source != b.source
        || a.device_id != b.device_id
        || a.source_app != b.source_app
        || a.tls_enabled != b.tls_enabled
        || a.inspection_mode != b.inspection_mode
        || a.tunnel_type != b.tunnel_type
        || r.scheme != p.scheme
        || r.host != p.host
        || r.path != p.path
        || r.query != p.query
        || then.body_omitted
        || then.body.is_none()
        || now.body_omitted
        || now
            .body
            .as_ref()
            .is_some_and(|v| v.truncated || v.size != 0)
    {
        return false;
    }
    // Compare all remaining request fields, including duplicate values,
    // credentials, cookies and custom account headers, even without Vary.
    for k in r.headers.keys().chain(p.headers.keys()) {
        if !k.eq_ignore_ascii_case("if-none-match")
            && !k.eq_ignore_ascii_case("if-modified-since")
            && r.headers.get(k) != p.headers.get(k)
        {
            return false;
        }
    }
    for h in [&now.headers, &then.headers] {
        for key in values(h, "vary").flat_map(|v| v.split(',')).map(str::trim) {
            if key.is_empty() || key == "*" || !values(&r.headers, key).eq(values(&p.headers, key))
            {
                return false;
            }
        }
        if values(h, "content-range").next().is_some() {
            return false;
        }
    }
    for key in [
        "content-type",
        "content-encoding",
        "content-language",
        "vary",
    ] {
        if values(&now.headers, key).next().is_some()
            && !values(&now.headers, key).eq(values(&then.headers, key))
        {
            return false;
        }
    }
    if !validator(&r.headers, &then.headers, &now.headers) {
        return false;
    }
    let Some(payload) = &then.body else {
        return false;
    };
    !payload.truncated
        && payload.size > 0
        && payload.size == body::stored_len(payload)
        && then.content_length.is_none_or(|n| n == payload.size as u64)
        && values(&now.headers, "content-length").all(|s| s.parse::<usize>() == Ok(payload.size))
        && payload.size <= body::LIMIT
        && body::bytes(payload).is_ok_and(|bytes| {
            bytes.len() == payload.size
                && body::representation::decode(&then.headers, &bytes, true).is_ok()
        })
}

const COLD_LIMIT: usize = 4;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(in crate::inspector) struct Counts {
    pub(in crate::inspector) hot: usize,
    pub(in crate::inspector) cold: usize,
    pub(in crate::inspector) checked: usize,
    pub(in crate::inspector) missing: usize,
    pub(in crate::inspector) failed: usize,
}

impl Counts {
    pub(in crate::inspector) fn add(&mut self, other: Self) {
        self.hot += other.hot;
        self.cold += other.cold;
        self.checked += other.checked;
        self.missing += other.missing;
        self.failed += other.failed;
    }

    pub(super) fn text(self, locale: Locale) -> String {
        let Self {
            hot,
            cold,
            checked,
            missing,
            failed,
        } = self;
        locale.text(
            &format!("Hot {hot} · Cold reads {cold} · Checked {checked} · Missing {missing} · Failed {failed}"),
            &format!("热记录 {hot} · 冷详情读取 {cold} · 已验配 {checked} · 缺失 {missing} · 读取失败 {failed}"),
        ).to_owned()
    }
}

#[derive(Clone, Copy, Default, Debug)]
pub(in crate::inspector) struct Report {
    pub(in crate::inspector) initial: Counts,
    pub(in crate::inspector) recheck: Counts,
    pub(in crate::inspector) more: bool,
    pub(in crate::inspector) changed: bool,
    pub(in crate::inspector) inapplicable: bool,
    pub(in crate::inspector) origin_expired: bool,
}

impl Report {
    pub(in crate::inspector) fn retryable(self) -> bool {
        !self.origin_expired
            && !self.inapplicable
            && (self.changed
                || self.initial.failed + self.recheck.failed > 0
                || self.initial.missing + self.recheck.missing > 0)
    }

    pub(in crate::inspector) fn text(self, locale: Locale, hit: bool) -> String {
        if self.origin_expired {
            return locale
                .text(
                    "This 304 changed. Select the current record to verify it.",
                    "原 304 已变化，请重新选择当前记录核实。",
                )
                .into();
        }
        if self.inapplicable {
            return locale
                .text(
                    "Request evidence is insufficient for this lookup.",
                    "本次请求证据不足，无法查找。",
                )
                .into();
        }
        let outcome = if hit {
            locale.text("Earlier 200 verified.", "已核实历史 200 响应。")
        } else if self.initial.failed + self.recheck.failed > 0 {
            locale.text(
                "Some details could not be read. No match verified in this check.",
                "部分详情读取失败，本次未能核实匹配。",
            )
        } else if self.changed {
            locale.text(
                "Records changed during lookup. Check again.",
                "查找期间记录已变化，请重新核对。",
            )
        } else if self.initial.missing + self.recheck.missing > 0 {
            locale.text(
                "A candidate detail is missing. This check was incomplete.",
                "候选详情缺失，本次核对不完整。",
            )
        } else if self.recheck.checked > 0 {
            locale.text(
                "The selected response no longer matches.",
                "所选响应复查时已不匹配。",
            )
        } else if self.more {
            locale.text(
                "No match in the checked candidates.",
                "本次已查候选均未匹配。",
            )
        } else if self.initial.checked == 0 {
            locale.text(
                "No candidates passed this request’s filters.",
                "本次请求筛选后没有候选。",
            )
        } else {
            locale.text(
                "All candidates checked for this request failed verification.",
                "本次筛选的候选均已核对，证据不匹配。",
            )
        };
        let mut parts = vec![outcome.to_owned()];
        if self.more {
            parts.push(
                locale
                    .text(
                        "Other candidates in storage order were not checked.",
                        "按存储顺序仍有候选未查。",
                    )
                    .into(),
            );
        }
        parts.push(format!(
            "{} · {}",
            locale.text("Lookup", "初查"),
            self.initial.text(locale)
        ));
        if self.recheck != Counts::default() {
            parts.push(format!(
                "{} · {}",
                locale.text("Click recheck", "点击复查"),
                self.recheck.text(locale)
            ));
        }
        parts.join("\n")
    }
}

#[derive(Default)]
pub(in crate::inspector) struct Lookup {
    pub(in crate::inspector) hit: Option<HistoryRecord>,
    pub(in crate::inspector) report: Report,
    pub(in crate::inspector) revision: Option<u64>,
}

#[derive(Clone, Copy)]
pub(in crate::inspector) struct Evidence {
    app_recorded: bool,
    strong_tag: bool,
}

impl Evidence {
    // Call only for an already matched pair. Never copy header values,
    // executable paths, cookies or the request target into the explanation.
    pub(in crate::inspector) fn verified(current: &proxy::TrafficRecord) -> Self {
        let app_recorded = current.metadata.source_app.as_ref().is_some_and(|app| {
            app.name.as_deref().is_some_and(|s| !s.trim().is_empty())
                || app
                    .bundle_id
                    .as_deref()
                    .is_some_and(|s| !s.trim().is_empty())
                || app.pid.is_some()
        });
        Self {
            app_recorded,
            strong_tag: single(&current.request.headers, "if-none-match").is_some(),
        }
    }

    pub(super) fn text(self, locale: Locale) -> String {
        let app = if self.app_recorded {
            locale.text("Recorded app fields agree", "已记录的来源应用字段一致")
        } else {
            locale.text("Source app unverified", "来源应用未核实")
        };
        let validator = if self.strong_tag {
            locale.text("strong ETag", "强 ETag")
        } else {
            "Last-Modified"
        };
        format!("{} · {validator} · {app}", locale.text(
            "GET 200 completed before this request · same connection, target and request headers except validators",
            "本次请求前完成的 GET 200 · 同一连接、目标与请求头（校验条件除外）"))
    }
}

fn hot_candidate(current: &proxy::TrafficRecord, r: &proxy::TrafficRecord) -> bool {
    r.request.method == "GET"
        && r.request.uri == current.request.uri
        && r.response
            .as_ref()
            .is_some_and(|response| response.status_code == 200)
        && r.timing.start_time < current.timing.start_time
        && r.metadata.device_id == current.metadata.device_id
        && r.metadata.source_app == current.metadata.source_app
}

pub(in crate::inspector) async fn previous(
    backend: &Backend,
    current: &proxy::TrafficRecord,
    source: &HistoryRecord,
) -> Lookup {
    let mut result = Lookup::default();
    if current.id != source.id
        || !eligible(current)
        || !current.response.as_ref().is_some_and(|now| {
            now.status_code == 304
                && !now.body_omitted
                && now
                    .body
                    .as_ref()
                    .is_none_or(|body| !body.truncated && body.size == 0)
                && validator(&current.request.headers, &now.headers, &now.headers)
        })
    {
        result.report.inapplicable = true;
        return result;
    }
    let (hot, cold) = {
        let store = backend.state.traffic_store.lock().await;
        if !source.current_in(&store) {
            result.report.changed = true;
            return result;
        }
        result.revision = Some(store.change_revision());
        let current_app_id = current.metadata.source_app.as_ref().map(|app| {
            app.bundle_id
                .clone()
                .unwrap_or_else(|| format!("pid:{}", app.pid.unwrap_or(0)))
        });
        let current_app_label = current
            .metadata
            .source_app
            .as_ref()
            .and_then(|app| app.name.clone());
        let cold = store
            .cold_summaries()
            .iter()
            .filter(|v| {
                v.status_code == Some(200)
                    && v.method.as_deref() == Some("GET")
                    && v.url.as_ref() == Some(&current.request.uri)
                    && v.start_time < current.timing.start_time
                    && v.device_id == current.metadata.device_id
                    // These are existing list projections. A difference proves
                    // source_app inequality; equality remains only a coarse
                    // filter because path and other fields may still differ.
                    && v.app_id == current_app_id
                    && v.app_label == current_app_label
            })
            .take(COLD_LIMIT + 1)
            .map(|v| v.id.clone())
            .collect::<Vec<_>>();
        (store.hot_records().to_vec(), cold)
    };
    let mut candidates = hot.iter();
    while let Some(record) = candidates.next() {
        let Some(r) = record.as_proxy() else { continue };
        if !hot_candidate(current, r) {
            continue;
        }
        result.report.initial.hot += 1;
        result.report.initial.checked += 1;
        if matches(current, r) {
            // Matching may decompress data. A replacement or move to cold
            // while unlocked is inconclusive, not a mismatch. Keep searching.
            let store = backend.state.traffic_store.lock().await;
            if !store
                .hot_records()
                .iter()
                .any(|item| Arc::ptr_eq(item, record))
            {
                result.report.changed = true;
                continue;
            }
            result.hit = HistoryRecord::track(&store, &r.id);
            result.report.more = !cold.is_empty()
                || candidates
                    .any(|item| item.as_proxy().is_some_and(|r| hot_candidate(current, r)));
            return result;
        }
    }
    let total = cold.len();
    result.report.more = total > COLD_LIMIT;
    for (index, id) in cold.into_iter().take(COLD_LIMIT).enumerate() {
        let (record, candidate) = {
            let store = backend.state.traffic_store.lock().await;
            if !source.current_in(&store) {
                result.report.changed = true;
                result.report.more = true;
                return result;
            }
            let Some(candidate) = HistoryRecord::track(&store, &id) else {
                result.report.changed = true;
                continue;
            };
            if store
                .hot_records()
                .iter()
                .any(|r| r.as_proxy().is_some_and(|r| r.id == id))
            {
                result.report.changed = true;
                continue;
            }
            result.report.initial.cold += 1;
            #[cfg(test)]
            COLD_DETAIL_TRACE.with(|trace| trace.borrow_mut().attempted_ids.push(id.clone()));
            (store.try_get_by_id(&id), candidate)
        };
        let record = match record {
            Ok(Some(record)) => record,
            Ok(None) => {
                result.report.initial.missing += 1;
                continue;
            }
            Err(_) => {
                result.report.initial.failed += 1;
                continue;
            }
        };
        let Some(record) = record.as_proxy().filter(|r| r.id == id) else {
            result.report.initial.failed += 1;
            continue;
        };
        #[cfg(test)]
        COLD_DETAIL_TRACE.with(|trace| trace.borrow_mut().loaded_ids.push(record.id.clone()));
        result.report.initial.checked += 1;
        if matches(current, record) {
            if candidate.guard().is_none() {
                result.report.changed = true;
                continue;
            }
            #[cfg(test)]
            COLD_DETAIL_TRACE.with(|trace| trace.borrow_mut().matched_ids.push(record.id.clone()));
            result.hit = Some(candidate);
            result.report.more = index + 1 < total;
            break;
        }
    }
    result
}

#[cfg(test)]
mod cold_history_tests {
    use super::{COLD_DETAIL_TRACE, ColdDetailTrace, matches, previous};
    use qianlier::model::traffic::{TrafficRecord, TrafficStore};
    const CANDIDATE_COUNT: usize = 5;
    const HOT_LIMIT: usize = 5_000;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    enum Scenario {
        FirstCandidateMatches,
        FifthCandidateMatches,
        NoCandidateMatches,
        FifthStillOutsideFourAfterDetailRejections,
    }

    // Rust drops struct fields in declaration order: drop the backend (and
    // its SQLite connection) before TempDir removes the database directory.
    struct IsolatedCase {
        backend: qianlier::Backend,
        _directory: tempfile::TempDir,
        current: proxy::TrafficRecord,
        ordered_candidates: Vec<String>,
        expected_id: String,
    }

    fn history_pair() -> (proxy::TrafficRecord, proxy::TrafficRecord) {
        let mut old = proxy::mock::create_mock_traffic_records().remove(0);
        old.id = "cold-history-seed".into();
        old.request.method = "GET".into();
        old.request.uri = "https://history.example.test/resource?revision=7".into();
        old.request.scheme = Some("https".into());
        old.request.host = Some("history.example.test".into());
        old.request.path = "/resource".into();
        old.request.query = Some("revision=7".into());
        old.request.headers.clear();
        old.request.body = None;
        old.request.content_length = None;
        old.metadata.source = proxy::TrafficSource::Proxy;
        old.metadata.connection_id = Some("cold-history-connection".into());
        old.metadata.device_id = None;
        old.metadata.source_app = None;
        old.metadata.replay_of = None;
        old.timing.start_time = 1_800_000_000_000;
        old.timing.end_time = Some(old.timing.start_time + 50);

        let response_body = proxy::BodyRecord::new_text("cold-history-original-body".into(), false);
        let response = old.response.as_mut().expect("mock response exists");
        response.status_code = 200;
        response.headers.clear();
        response
            .headers
            .insert("etag".into(), vec!["\"cold-v7\"".into()]);
        response.body = Some(response_body.clone());
        response.body_omitted = false;
        response.content_length = Some(response_body.size as u64);

        let mut current = old.clone();
        current.id = "cold-history-current-304".into();
        current
            .request
            .headers
            .insert("if-none-match".into(), vec!["\"cold-v7\"".into()]);
        current.timing.start_time = old.timing.start_time + 20_000;
        current.timing.end_time = Some(current.timing.start_time + 30);
        let response = current.response.as_mut().expect("mock response exists");
        response.status_code = 304;
        response.headers.clear();
        response
            .headers
            .insert("etag".into(), vec!["\"cold-v7\"".into()]);
        response.body = None;
        response.body_omitted = false;
        response.content_length = None;

        (old, current)
    }

    async fn seeded_case(scenario: Scenario) -> IsolatedCase {
        let directory = tempfile::Builder::new()
            .prefix("qianlier-cold-history-")
            .tempdir_in(std::env::temp_dir())
            .expect("create isolated cold-history directory");
        let backend = qianlier::Backend::for_ui_tests();
        *backend.state.traffic_store.lock().await =
            TrafficStore::new_in(directory.path(), false, true);

        let (seed, mut current) = history_pair();
        if !matches!(scenario, Scenario::FirstCandidateMatches) {
            current.metadata.source_app = Some(proxy::SourceApp {
                name: Some("cold-history-app".into()),
                ..proxy::SourceApp::default()
            });
        }
        let expected_id = match scenario {
            Scenario::FirstCandidateMatches => "cold-history-e",
            Scenario::FifthCandidateMatches => "cold-history-a",
            Scenario::NoCandidateMatches => "",
            Scenario::FifthStillOutsideFourAfterDetailRejections => "cold-history-a",
        }
        .to_owned();

        {
            let mut store = backend.state.traffic_store.lock().await;
            for index in 0..CANDIDATE_COUNT {
                let mut candidate = seed.clone();
                candidate.id = format!("cold-history-{}", (b'a' + index as u8) as char);
                candidate.request.headers.clear();
                candidate.timing.start_time += index as u64 * 1_000;
                candidate.timing.end_time = Some(candidate.timing.start_time + 50);
                let matches_scenario = match scenario {
                    Scenario::FirstCandidateMatches => index == CANDIDATE_COUNT - 1,
                    Scenario::FifthCandidateMatches => index == 0,
                    Scenario::NoCandidateMatches => false,
                    Scenario::FifthStillOutsideFourAfterDetailRejections => index == 0,
                };
                if matches_scenario {
                    candidate.metadata.source_app = current.metadata.source_app.clone();
                } else if scenario == Scenario::FirstCandidateMatches {
                    candidate
                        .request
                        .headers
                        .insert("x-tenant".into(), vec!["other".into()]);
                } else if scenario == Scenario::FifthStillOutsideFourAfterDetailRejections {
                    candidate.metadata.source_app = current.metadata.source_app.clone();
                    if index != 0 {
                        candidate
                            .request
                            .headers
                            .insert("x-tenant".into(), vec!["other".into()]);
                    }
                } else if !matches_scenario {
                    candidate.metadata.source_app = Some(proxy::SourceApp {
                        name: Some("different-recorded-app".into()),
                        ..proxy::SourceApp::default()
                    });
                }
                store.add_traffic_record(TrafficRecord::Proxy(Box::new(candidate)));
            }

            // Count retention moves the five 200 candidates to the cold tier;
            // these later 404s then remain newer but cannot pass the selector's
            // status coarse filter.
            for index in 0..(HOT_LIMIT + CANDIDATE_COUNT) {
                let mut filler = seed.clone();
                filler.id = format!("cold-history-filler-{index:05}");
                filler.timing.start_time += 30_000 + index as u64;
                filler.timing.end_time = Some(filler.timing.start_time + 20);
                let response = filler.response.as_mut().expect("mock response exists");
                response.status_code = 404;
                response.body = None;
                response.body_omitted = false;
                response.content_length = None;
                store.add_traffic_record(TrafficRecord::Proxy(Box::new(filler)));
            }

            store.add_traffic_record(TrafficRecord::Proxy(Box::new(current.clone())));
        }

        let ordered_candidates = {
            let store = backend.state.traffic_store.lock().await;
            assert_eq!(store.hot_len(), HOT_LIMIT);
            assert!(store.hot_records().iter().any(|record| {
                record
                    .as_proxy()
                    .is_some_and(|record| record.id == current.id)
            }));
            assert!(directory.path().join("body_spill.db").is_file());
            let candidates = store
                .cold_summaries()
                .iter()
                .filter(|summary| {
                    summary.status_code == Some(200)
                        && summary.method.as_deref() == Some("GET")
                        && summary.url.as_ref() == Some(&current.request.uri)
                        && summary.start_time < current.timing.start_time
                        && summary.device_id == current.metadata.device_id
                })
                .map(|summary| summary.id.clone())
                .collect::<Vec<_>>();
            assert_eq!(candidates.len(), CANDIDATE_COUNT);
            assert_eq!(
                candidates,
                (b'a'..=b'e')
                    .rev()
                    .map(|id| format!("cold-history-{}", id as char))
                    .collect::<Vec<_>>()
            );

            for id in &candidates {
                let restored = store
                    .get_by_id(id)
                    .expect("cold detail is readable from spill");
                let record = restored.as_proxy().expect("spill restored a proxy record");
                let body = record
                    .response
                    .as_ref()
                    .and_then(|response| response.body.as_ref())
                    .expect("cold response body is present");
                assert!(!body.truncated && body.size > 0);
                assert_eq!(
                    record.metadata.connection_id,
                    current.metadata.connection_id
                );
            }
            candidates
        };

        IsolatedCase {
            backend,
            _directory: directory,
            current,
            ordered_candidates,
            expected_id,
        }
    }

    async fn assert_scenario(scenario: Scenario, expected: Option<&str>) {
        let case = seeded_case(scenario).await;
        let bodies_and_matches = {
            let store = case.backend.state.traffic_store.lock().await;
            case.ordered_candidates
                .iter()
                .map(|id| {
                    let restored = store.get_by_id(id).expect("cold detail remains readable");
                    let record = restored.as_proxy().expect("cold detail is proxy traffic");
                    let body = record
                        .response
                        .as_ref()
                        .and_then(|response| response.body.as_ref())
                        .expect("cold detail has its captured response body");
                    (id.clone(), body.size, matches(&case.current, record))
                })
                .collect::<Vec<_>>()
        };
        let expected_matching_id =
            (!case.expected_id.is_empty()).then_some(case.expected_id.as_str());
        assert_eq!(
            bodies_and_matches
                .iter()
                .filter(|(_, _, is_match)| *is_match)
                .map(|(id, _, _)| id.as_str())
                .collect::<Vec<_>>(),
            expected_matching_id.into_iter().collect::<Vec<_>>()
        );

        COLD_DETAIL_TRACE.with(|trace| *trace.borrow_mut() = ColdDetailTrace::default());
        let source = {
            let store = case.backend.state.traffic_store.lock().await;
            super::HistoryRecord::track(&store, &case.current.id).expect("retained 304")
        };
        let result = previous(&case.backend, &case.current, &source).await;
        let selected = result.hit.map(|hit| hit.id);
        let trace = COLD_DETAIL_TRACE.with(|trace| trace.borrow().clone());
        let (expected_attempted_ids, expected_loaded_ids, expected_matched_ids) = match scenario {
            Scenario::FirstCandidateMatches => (
                vec!["cold-history-e"],
                vec!["cold-history-e"],
                vec!["cold-history-e"],
            ),
            Scenario::FifthCandidateMatches => (
                vec!["cold-history-a"],
                vec!["cold-history-a"],
                vec!["cold-history-a"],
            ),
            Scenario::NoCandidateMatches => (vec![], vec![], vec![]),
            Scenario::FifthStillOutsideFourAfterDetailRejections => (
                vec![
                    "cold-history-e",
                    "cold-history-d",
                    "cold-history-c",
                    "cold-history-b",
                ],
                vec![
                    "cold-history-e",
                    "cold-history-d",
                    "cold-history-c",
                    "cold-history-b",
                ],
                vec![],
            ),
        };
        println!(
            "scenario={scenario:?}; current_hot=true; raw_cold_order={:?}; spill_details=(id,body_bytes,full_match)={bodies_and_matches:?}; selector_attempted_ids={:?}; selector_loaded_ids={:?}; selector_matched_ids={:?}; selected={selected:?}",
            case.ordered_candidates, trace.attempted_ids, trace.loaded_ids, trace.matched_ids
        );
        assert_eq!(result.report.initial.cold, expected_attempted_ids.len());
        assert_eq!(result.report.initial.checked, expected_loaded_ids.len());
        assert_eq!(
            result.report.more,
            matches!(
                scenario,
                Scenario::FirstCandidateMatches
                    | Scenario::FifthStillOutsideFourAfterDetailRejections
            )
        );
        assert_eq!(trace.attempted_ids, expected_attempted_ids);
        assert_eq!(trace.loaded_ids, expected_loaded_ids);
        assert_eq!(trace.matched_ids, expected_matched_ids);
        assert_eq!(selected.as_deref(), expected);
    }

    async fn probe_cold(
        count: usize,
        missing: Option<usize>,
        failure: Option<usize>,
        hit: Option<usize>,
    ) -> super::Lookup {
        let directory = tempfile::tempdir().unwrap();
        let backend = qianlier::Backend::for_ui_tests();
        let (seed, current) = history_pair();
        assert!(matches(&current, &seed));
        let mut store = TrafficStore::new_in(directory.path(), false, true);
        for index in (0..count).rev() {
            let mut candidate = seed.clone();
            candidate.id = format!("cold-{index}");
            if Some(index) != hit {
                candidate
                    .request
                    .headers
                    .insert("x-tenant".into(), vec!["other".into()]);
            }
            store.ui_test_seed_cold(&candidate).unwrap();
            if Some(index) == missing || Some(index) == failure {
                store
                    .ui_test_break_cold_detail(&candidate.id, Some(index) == missing)
                    .unwrap();
                match store.try_get_by_id(&candidate.id) {
                    Ok(None) => assert_eq!(Some(index), missing),
                    Err(_) => assert_eq!(Some(index), failure),
                    Ok(Some(_)) => panic!("expected a missing or corrupt detail"),
                }
            }
        }
        store.add_traffic_record(TrafficRecord::Proxy(Box::new(current.clone())));
        let source = super::HistoryRecord::track(&store, &current.id).unwrap();
        *backend.state.traffic_store.lock().await = store;
        COLD_DETAIL_TRACE.with(|trace| *trace.borrow_mut() = ColdDetailTrace::default());
        let lookup = previous(&backend, &current, &source).await;
        let reads = lookup.report.initial.cold;
        COLD_DETAIL_TRACE.with(|trace| {
            assert_eq!(
                trace.borrow().attempted_ids,
                (0..reads).map(|n| format!("cold-{n}")).collect::<Vec<_>>()
            );
        });
        lookup
    }

    #[tokio::test]
    async fn zero_through_five_distinguish_filtered_empty_complete_and_limited() {
        for count in 0..=5 {
            let lookup = probe_cold(count, None, None, None).await;
            let report = lookup.report;
            assert!(lookup.hit.is_none());
            assert_eq!(
                report.initial,
                super::Counts {
                    cold: count.min(4),
                    checked: count.min(4),
                    ..Default::default()
                }
            );
            assert_eq!(report.more, count > 4);
            assert!(!report.retryable());
            let en = report.text(crate::Locale::En, false);
            let zh = report.text(crate::Locale::ZhCn, false);
            assert_eq!(en.contains("No candidates"), count == 0);
            assert_eq!(zh.contains("候选均已核对"), (1..=4).contains(&count));
            assert_eq!(zh.contains("仍有候选未查"), count > 4);
        }
    }

    #[tokio::test]
    async fn missing_and_corrupt_details_consume_slots_without_reading_fifth_match() {
        let lookup = probe_cold(5, Some(0), Some(1), Some(4)).await;
        assert!(lookup.hit.is_none());
        let report = lookup.report;
        assert_eq!(
            report.initial,
            super::Counts {
                hot: 0,
                cold: 4,
                checked: 2,
                missing: 1,
                failed: 1
            }
        );
        assert!(report.more && report.retryable());
        let text = report.text(crate::Locale::En, false);
        assert!(text.contains("could not be read") && text.contains("not checked"));
        let missing = probe_cold(1, Some(0), None, None).await.report;
        assert!(
            missing
                .text(crate::Locale::ZhCn, false)
                .contains("详情缺失")
        );
        assert!(missing.retryable());
    }

    #[tokio::test]
    async fn verified_hit_after_corrupt_detail_retains_counts_and_sanitized_evidence() {
        let lookup = probe_cold(5, None, Some(0), Some(1)).await;
        assert_eq!(lookup.hit.unwrap().id, "cold-1");
        let report = lookup.report;
        assert_eq!(
            report.initial,
            super::Counts {
                hot: 0,
                cold: 2,
                checked: 1,
                missing: 0,
                failed: 1
            }
        );
        assert!(report.more);
        assert!(report.text(crate::Locale::ZhCn, true).starts_with("已核实"));
        let evidence = super::Evidence::verified(&history_pair().1).text(crate::Locale::En);
        assert!(evidence.contains("ETag") && evidence.contains("Source app unverified"));
        assert!(!evidence.contains("cold-v7") && !evidence.contains("example.test"));
    }

    #[tokio::test]
    async fn missing_validator_is_inapplicable_without_cold_reads() {
        let directory = tempfile::tempdir().unwrap();
        let backend = qianlier::Backend::for_ui_tests();
        let (seed, mut current) = history_pair();
        current.request.headers.clear();
        let mut store = TrafficStore::new_in(directory.path(), false, true);
        store.ui_test_seed_cold(&seed).unwrap();
        store.add_traffic_record(TrafficRecord::Proxy(Box::new(current.clone())));
        let source = super::HistoryRecord::track(&store, &current.id).unwrap();
        *backend.state.traffic_store.lock().await = store;
        let lookup = previous(&backend, &current, &source).await;
        assert!(lookup.report.inapplicable && lookup.hit.is_none());
        assert_eq!(lookup.report.initial, super::Counts::default());
    }

    #[tokio::test]
    async fn cold_history_selects_first_full_match() {
        assert_scenario(Scenario::FirstCandidateMatches, Some("cold-history-e")).await;
    }

    #[tokio::test]
    async fn cold_history_selects_only_full_match_after_four_rejections() {
        assert_scenario(Scenario::FifthCandidateMatches, Some("cold-history-a")).await;
    }

    #[tokio::test]
    async fn cold_history_rejects_when_all_full_matches_fail() {
        assert_scenario(Scenario::NoCandidateMatches, None).await;
    }

    #[tokio::test]
    async fn cold_history_fifth_match_stays_outside_four_after_detail_rejections() {
        assert_scenario(Scenario::FifthStillOutsideFourAfterDetailRejections, None).await;
    }
}
