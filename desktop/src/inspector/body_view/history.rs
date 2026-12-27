//! A 304 never borrows bytes. Only link to a separately inspectable capture.
use super::*;
use body::representation::{Headers, values};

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

pub(in crate::inspector) async fn previous(
    backend: &Backend,
    current: &proxy::TrafficRecord,
) -> Option<String> {
    if !eligible(current) {
        return None;
    }
    let (hot, cold) = {
        let store = backend.state.traffic_store.lock().await;
        let cold = store
            .cold_summaries()
            .iter()
            .filter(|v| {
                v.status_code == Some(200)
                    && v.method.as_deref() == Some("GET")
                    && v.url.as_ref() == Some(&current.request.uri)
                    && v.start_time < current.timing.start_time
                    && v.device_id == current.metadata.device_id
            })
            .take(4)
            .map(|v| v.id.clone())
            .collect::<Vec<_>>();
        (store.hot_records().to_vec(), cold)
    };
    for record in hot {
        if let Some(r) = record.as_proxy()
            && matches(current, r)
        {
            return Some(r.id.clone());
        }
    }
    for id in cold {
        if let Some(record) = load_record(backend, &id).await
            && record.as_proxy().is_some_and(|r| matches(current, r))
        {
            return Some(id);
        }
    }
    None
}
