use crate::record::TrafficRecord;
use serde::Serialize;

#[derive(Serialize)]
struct HarFile {
    log: HarLog,
}

#[derive(Serialize)]
struct HarLog {
    version: String,
    creator: HarCreator,
    entries: Vec<HarEntry>,
}

#[derive(Serialize)]
struct HarCreator {
    name: String,
    version: String,
}

#[derive(Serialize)]
struct HarEntry {
    started_date_time: String,
    time: u64,
    request: HarRequest,
    response: HarResponse,
    cache: serde_json::Value,
    timings: HarTimings,
}

#[derive(Serialize)]
struct HarRequest {
    method: String,
    url: String,
    http_version: String,
    headers: Vec<HarHeader>,
    query_string: Vec<HarQuery>,
    cookies: Vec<serde_json::Value>,
    headers_size: i64,
    body_size: i64,
}

#[derive(Serialize)]
struct HarResponse {
    status: u16,
    status_text: String,
    http_version: String,
    headers: Vec<HarHeader>,
    cookies: Vec<serde_json::Value>,
    content: HarContent,
    redirect_url: String,
    headers_size: i64,
    body_size: i64,
}

#[derive(Serialize)]
struct HarContent {
    size: u64,
    mime_type: String,
    text: Option<String>,
}

#[derive(Serialize)]
struct HarHeader {
    name: String,
    value: String,
}

#[derive(Serialize)]
struct HarQuery {
    name: String,
    value: String,
}

#[derive(Serialize)]
struct HarTimings {
    send: f64,
    wait: f64,
    receive: f64,
    dns: Option<f64>,
    connect: Option<f64>,
    ssl: Option<f64>,
    blocked: Option<f64>,
}

pub fn export_har(entries: &[&TrafficRecord]) -> Result<String, anyhow::Error> {
    let har_entries: Vec<HarEntry> = entries.iter().map(|rec| {
        let timing = &rec.timing;

        let req_headers: Vec<HarHeader> = rec.request.headers.iter().flat_map(|(k, vs)| vs.iter().map(move |v| HarHeader {
            name: k.clone(), value: v.clone(),
        })).collect();

        let resp_headers: Vec<HarHeader> = rec.response.as_ref().map(|resp| {
            resp.headers.iter().flat_map(|(k, vs)| vs.iter().map(move |v| HarHeader {
                name: k.clone(), value: v.clone(),
            })).collect()
        }).unwrap_or_default();

        let query: Vec<HarQuery> = rec.request.query.as_ref().map(|q| {
            q.split('&').filter_map(|p| {
                let mut kv = p.splitn(2, '=');
                Some(HarQuery {
                    name: kv.next().unwrap_or("").to_string(),
                    value: kv.next().unwrap_or("").to_string(),
                })
            }).collect()
        }).unwrap_or_default();

        let start_time = timing.start_time;
        let total_ms = timing.total_duration_ms.unwrap_or(0);
        let wait_ms = timing.ttfb.unwrap_or(0)
            .saturating_sub(timing.request_time.unwrap_or(0));
        let receive_ms = total_ms.saturating_sub(wait_ms);

        HarEntry {
            started_date_time: format!("{}", start_time),
            time: total_ms as u64,
            request: HarRequest {
                method: rec.request.method.clone(),
                url: rec.request.uri.clone(),
                http_version: "HTTP/1.1".into(),
                headers: req_headers,
                query_string: query,
                cookies: vec![],
                headers_size: -1,
                body_size: rec.request.content_length.unwrap_or(0) as i64,
            },
            response: HarResponse {
                status: rec.response.as_ref().map(|resp| resp.status_code).unwrap_or(0),
                status_text: String::new(),
                http_version: "HTTP/1.1".into(),
                headers: resp_headers,
                cookies: vec![],
                content: HarContent {
                    size: rec.response.as_ref().and_then(|resp| resp.content_length).unwrap_or(0),
                    mime_type: rec.response.as_ref().and_then(|resp| resp.content_type.clone()).unwrap_or_default(),
                    text: None,
                },
                redirect_url: String::new(),
                headers_size: -1,
                body_size: rec.response.as_ref().and_then(|resp| resp.content_length).unwrap_or(0) as i64,
            },
            cache: serde_json::Value::Object(Default::default()),
            timings: HarTimings {
                send: timing.request_time.map(|rt| (rt.saturating_sub(start_time)) as f64).unwrap_or(0.0),
                wait: wait_ms as f64,
                receive: receive_ms as f64,
                dns: timing.dns_end.map(|d| d.saturating_sub(start_time) as f64),
                connect: timing.connect_end.map(|c| c.saturating_sub(timing.dns_end.unwrap_or(start_time)) as f64),
                ssl: timing.tls_end.map(|tsl| tsl.saturating_sub(timing.connect_end.unwrap_or(start_time)) as f64),
                blocked: Some(0.0),
            },
        }
    }).collect();

    let har = HarFile {
        log: HarLog {
            version: "1.2".into(),
            creator: HarCreator {
                name: "Qianlier".into(),
                version: env!("CARGO_PKG_VERSION").into(),
            },
            entries: har_entries,
        },
    };

    serde_json::to_string_pretty(&har).map_err(Into::into)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_har_export_empty() {
        let result = export_har(&[]).unwrap();
        assert!(result.contains(r#""version": "1.2""#));
        assert!(result.contains(r#""name": "Qianlier""#));
    }
}
