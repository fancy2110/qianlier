use crate::record::{
    MetadataRecord, RequestRecord, ResponseRecord, TimingRecord, TrafficRecord, TrafficSource,
};
use serde::{Deserialize, Serialize, de};

pub const MAX_HAR_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_HAR_ENTRIES: usize = 5000;
const MAX_FIELDS: usize = 1024;

// Enforce array limits while decoding, including arrays of tiny objects.
// Cookies, cache contents and unrecognized extensions are skipped by serde.
fn bounded<'de, D: de::Deserializer<'de>, T: Deserialize<'de>, const N: usize>(
    d: D,
) -> Result<Vec<T>, D::Error> {
    struct Items<T, const N: usize>(std::marker::PhantomData<T>);
    impl<'de, T: Deserialize<'de>, const N: usize> de::Visitor<'de> for Items<T, N> {
        type Value = Vec<T>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            write!(f, "at most {N} HAR items")
        }
        fn visit_seq<A: de::SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
            let mut rows = Vec::new();
            while rows.len() < N {
                let Some(row) = seq.next_element()? else {
                    return Ok(rows);
                };
                rows.push(row);
            }
            if seq.next_element::<de::IgnoredAny>()?.is_some() {
                return Err(de::Error::custom(format!("HAR array exceeds {N} items")));
            }
            Ok(rows)
        }
    }
    d.deserialize_seq(Items::<T, N>(std::marker::PhantomData))
}

#[derive(Serialize, Deserialize)]
struct HarFile {
    log: HarLog,
}

#[derive(Serialize, Deserialize)]
struct HarLog {
    version: String,
    creator: HarCreator,
    #[serde(deserialize_with = "bounded::<_, _, MAX_HAR_ENTRIES>")]
    entries: Vec<HarEntry>,
}

#[derive(Serialize, Deserialize)]
struct HarCreator {
    name: String,
    version: String,
}

#[derive(Serialize, Deserialize)]
struct HarEntry {
    started_date_time: String,
    time: u64,
    request: HarRequest,
    response: HarResponse,
    #[serde(skip_deserializing)]
    cache: serde_json::Value,
    timings: HarTimings,
}

#[derive(Serialize, Deserialize)]
struct HarRequest {
    method: String,
    url: String,
    http_version: String,
    #[serde(deserialize_with = "bounded::<_, _, MAX_FIELDS>")]
    headers: Vec<HarHeader>,
    #[serde(deserialize_with = "bounded::<_, _, MAX_FIELDS>")]
    query_string: Vec<HarQuery>,
    #[serde(skip_deserializing)]
    cookies: Vec<serde_json::Value>,
    headers_size: i64,
    body_size: i64,
}

#[derive(Serialize, Deserialize)]
struct HarResponse {
    status: u16,
    status_text: String,
    http_version: String,
    #[serde(deserialize_with = "bounded::<_, _, MAX_FIELDS>")]
    headers: Vec<HarHeader>,
    #[serde(skip_deserializing)]
    cookies: Vec<serde_json::Value>,
    content: HarContent,
    redirect_url: String,
    headers_size: i64,
    body_size: i64,
}

#[derive(Serialize, Deserialize)]
struct HarContent {
    size: u64,
    mime_type: String,
    text: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct HarHeader {
    name: String,
    value: String,
}

#[derive(Serialize, Deserialize)]
struct HarQuery {
    name: String,
    value: String,
}

#[derive(Serialize, Deserialize)]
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
    let har_entries: Vec<HarEntry> = entries
        .iter()
        .map(|rec| {
            let timing = &rec.timing;

            let req_headers: Vec<HarHeader> = rec
                .request
                .headers
                .iter()
                .flat_map(|(k, vs)| {
                    vs.iter().map(move |v| HarHeader {
                        name: k.clone(),
                        value: util::redact::redact_header(k, v),
                    })
                })
                .collect();

            let resp_headers: Vec<HarHeader> = rec
                .response
                .as_ref()
                .map(|resp| {
                    resp.headers
                        .iter()
                        .flat_map(|(k, vs)| {
                            vs.iter().map(move |v| HarHeader {
                                name: k.clone(),
                                value: util::redact::redact_header(k, v),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();

            let query: Vec<HarQuery> = rec
                .request
                .query
                .as_ref()
                .map(|q| {
                    q.split('&')
                        .filter_map(|p| {
                            let mut kv = p.splitn(2, '=');
                            Some(HarQuery {
                                name: kv.next().unwrap_or("").to_string(),
                                value: kv.next().unwrap_or("").to_string(),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();

            let start_time = timing.start_time;
            let total_ms = timing.total_duration_ms.unwrap_or(0);
            let wait_ms = timing
                .ttfb
                .unwrap_or(0)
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
                    status: rec
                        .response
                        .as_ref()
                        .map(|resp| resp.status_code)
                        .unwrap_or(0),
                    status_text: String::new(),
                    http_version: "HTTP/1.1".into(),
                    headers: resp_headers,
                    cookies: vec![],
                    content: HarContent {
                        size: rec
                            .response
                            .as_ref()
                            .and_then(|resp| resp.content_length)
                            .unwrap_or(0),
                        mime_type: rec
                            .response
                            .as_ref()
                            .and_then(|resp| resp.content_type.clone())
                            .unwrap_or_default(),
                        text: None,
                    },
                    redirect_url: String::new(),
                    headers_size: -1,
                    body_size: rec
                        .response
                        .as_ref()
                        .and_then(|resp| resp.content_length)
                        .unwrap_or(0) as i64,
                },
                cache: serde_json::Value::Object(Default::default()),
                timings: HarTimings {
                    send: timing
                        .request_time
                        .map(|rt| (rt.saturating_sub(start_time)) as f64)
                        .unwrap_or(0.0),
                    wait: wait_ms as f64,
                    receive: receive_ms as f64,
                    dns: timing.dns_end.map(|d| d.saturating_sub(start_time) as f64),
                    connect: timing
                        .connect_end
                        .map(|c| c.saturating_sub(timing.dns_end.unwrap_or(start_time)) as f64),
                    ssl: timing.tls_end.map(|tsl| {
                        tsl.saturating_sub(timing.connect_end.unwrap_or(start_time)) as f64
                    }),
                    blocked: Some(0.0),
                },
            }
        })
        .collect();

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

pub fn import_har(json: &str) -> Result<Vec<TrafficRecord>, anyhow::Error> {
    anyhow::ensure!(json.len() <= MAX_HAR_BYTES, "HAR exceeds 64 MiB");
    let har: HarFile = serde_json::from_str(json)
        .map_err(|e| anyhow::anyhow!("Invalid HAR at line {}, column {}", e.line(), e.column()))?;

    let entries: Vec<TrafficRecord> = har
        .log
        .entries
        .iter()
        .map(|entry| {
            let req_headers: std::collections::HashMap<String, Vec<String>> = entry
                .request
                .headers
                .iter()
                .fold(std::collections::HashMap::new(), |mut m, h| {
                    m.entry(h.name.clone()).or_default().push(h.value.clone());
                    m
                });

            let resp_headers: std::collections::HashMap<String, Vec<String>> = entry
                .response
                .headers
                .iter()
                .fold(std::collections::HashMap::new(), |mut m, h| {
                    m.entry(h.name.clone()).or_default().push(h.value.clone());
                    m
                });

            let query: Option<String> = if entry.request.query_string.is_empty() {
                None
            } else {
                Some(
                    entry
                        .request
                        .query_string
                        .iter()
                        .map(|q| format!("{}={}", q.name, q.value))
                        .collect::<Vec<_>>()
                        .join("&"),
                )
            };

            let timing = TimingRecord {
                start_time: entry.started_date_time.parse().unwrap_or(0),
                dns_end: entry.timings.dns.map(|d| {
                    entry
                        .started_date_time
                        .parse::<u64>()
                        .unwrap_or(0)
                        .saturating_add(d as u64)
                }),
                connect_end: entry.timings.connect.map(|c| {
                    entry
                        .started_date_time
                        .parse::<u64>()
                        .unwrap_or(0)
                        .saturating_add(c as u64 + entry.timings.dns.unwrap_or(0.0) as u64)
                }),
                tls_end: entry.timings.ssl.map(|s| {
                    entry
                        .started_date_time
                        .parse::<u64>()
                        .unwrap_or(0)
                        .saturating_add(
                            s as u64
                                + entry.timings.connect.unwrap_or(0.0) as u64
                                + entry.timings.dns.unwrap_or(0.0) as u64,
                        )
                }),
                request_time: Some(
                    entry
                        .started_date_time
                        .parse::<u64>()
                        .unwrap_or(0)
                        .saturating_add(entry.timings.send as u64),
                ),
                ttfb: Some(
                    entry
                        .started_date_time
                        .parse::<u64>()
                        .unwrap_or(0)
                        .saturating_add(entry.timings.send as u64 + entry.timings.wait as u64),
                ),
                response_time: Some(
                    entry
                        .started_date_time
                        .parse::<u64>()
                        .unwrap_or(0)
                        .saturating_add(
                            entry.timings.send as u64
                                + entry.timings.wait as u64
                                + entry.timings.receive as u64,
                        ),
                ),
                end_time: Some(
                    entry
                        .started_date_time
                        .parse::<u64>()
                        .unwrap_or(0)
                        .saturating_add(entry.time),
                ),
                total_duration_ms: Some(entry.time),
            };

            let request = RequestRecord {
                method: entry.request.method.clone(),
                uri: entry.request.url.clone(),
                scheme: None,
                host: None,
                path: String::new(),
                query,
                headers: req_headers,
                body: None,
                content_type: None,
                content_length: if entry.request.body_size >= 0 {
                    Some(entry.request.body_size as u64)
                } else {
                    None
                },
            };

            let response = ResponseRecord {
                status_code: entry.response.status,
                status_text: entry.response.status_text.clone(),
                headers: resp_headers,
                body: None,
                content_type: if entry.response.content.mime_type.is_empty() {
                    None
                } else {
                    Some(entry.response.content.mime_type.clone())
                },
                content_length: if entry.response.content.size > 0 {
                    Some(entry.response.content.size)
                } else {
                    None
                },
                body_omitted: false,
            };

            TrafficRecord {
                id: uuid::Uuid::new_v4().to_string(),
                request,
                response: Some(response),
                timing,
                metadata: MetadataRecord {
                    source: TrafficSource::Proxy,
                    client_addr: String::new(),
                    server_addr: String::new(),
                    tls_enabled: false,
                    tls_version: None,
                    cipher_suite: None,
                    http_version: entry.request.http_version.clone(),
                    tags: vec!["har-import".to_string()],
                    notes: None,
                    device_id: None,
                    device_name: None,
                    connection_id: None,
                    tunnel_type: None,
                    inspection_mode: None,
                    replay_of: None,
                    source_app: None,
                },
                ws_frame: None,
                ws_frames: Vec::new(),
            }
        })
        .collect();

    Ok(entries)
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

    #[test]
    fn test_har_import_roundtrip() {
        let entries: [&TrafficRecord; 0] = [];
        let exported = export_har(&entries).unwrap();
        let imported = import_har(&exported).unwrap();
        assert!(imported.is_empty());

        assert!(exported.contains(r#""version": "1.2""#));
    }
}
