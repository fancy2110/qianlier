//! HAR 1.2. Only retained bytes are serialized. Private fields distinguish
//! omitted bodies from empty bodies and a retained prefix from a complete one.
use crate::record::{
    BodyContent, BodyRecord, MetadataRecord, RequestRecord, ResponseRecord, TimingRecord,
    TrafficRecord, TrafficSource,
};
use anyhow::{Context, Result, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize, de};
use std::{
    collections::HashMap,
    io::{self, Write},
};
use time::{
    OffsetDateTime, Timestamp, format_description::well_known::Rfc3339, macros::format_description,
};

pub const MAX_HAR_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_HAR_ENTRIES: usize = 5000;
const MAX_FIELDS: usize = 1024;
const MAX_FIELD_BYTES: usize = 64 * 1024;
const MAX_BODY: usize = crate::MAX_BUFFERED_BODY_BYTES;
const MAX_TIME: u64 = 253_402_300_799_999; // End of year 9999 in milliseconds.
type Headers = HashMap<String, Vec<String>>;

#[derive(Deserialize)]
struct HarFile {
    log: HarLog,
}

#[derive(Deserialize)]
struct HarLog {
    version: String,
    #[serde(deserialize_with = "bounded::<_, _, MAX_HAR_ENTRIES>")]
    entries: Vec<HarEntry>,
}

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
#[serde(rename_all = "camelCase")]
struct HarEntry {
    #[serde(alias = "started_date_time", deserialize_with = "start_string")]
    started_date_time: String,
    time: f64,
    request: HarRequest,
    response: HarResponse,
    #[serde(skip_deserializing)]
    cache: serde_json::Map<String, serde_json::Value>,
    timings: HarTimings,
}

fn start_string<'de, D: de::Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    struct Start;
    impl de::Visitor<'_> for Start {
        type Value = String;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("RFC 3339 or epoch milliseconds")
        }
        fn visit_str<E: de::Error>(self, s: &str) -> Result<String, E> {
            if s.len() > 64 {
                return Err(E::custom("Invalid HAR start time"));
            }
            Ok(s.into())
        }
        fn visit_u64<E: de::Error>(self, n: u64) -> Result<String, E> {
            Ok(n.to_string())
        }
    }
    d.deserialize_any(Start)
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HarRequest {
    method: String,
    url: String,
    #[serde(alias = "http_version")]
    http_version: String,
    #[serde(deserialize_with = "bounded::<_, _, MAX_FIELDS>")]
    headers: Vec<Pair>,
    #[serde(
        alias = "query_string",
        default,
        deserialize_with = "bounded::<_, _, MAX_FIELDS>"
    )]
    query_string: Vec<Pair>,
    #[serde(skip_deserializing)]
    cookies: Vec<()>,
    #[serde(alias = "headers_size", default)]
    headers_size: i64,
    #[serde(alias = "body_size", default = "unknown_size")]
    body_size: i64,
    #[serde(alias = "post_data", skip_serializing_if = "Option::is_none")]
    post_data: Option<HarBody>,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct HarResponse {
    status: u16,
    #[serde(alias = "status_text", default)]
    status_text: String,
    #[serde(alias = "http_version")]
    http_version: String,
    #[serde(deserialize_with = "bounded::<_, _, MAX_FIELDS>")]
    headers: Vec<Pair>,
    #[serde(skip_deserializing)]
    cookies: Vec<()>,
    content: HarBody,
    #[serde(
        rename = "redirectURL",
        alias = "redirect_url",
        alias = "redirectUrl",
        default
    )]
    redirect_url: String,
    #[serde(alias = "headers_size", default)]
    headers_size: i64,
    #[serde(alias = "body_size", default = "unknown_size")]
    body_size: i64,
}

fn unknown_size() -> i64 {
    -1
}

#[derive(Serialize, Deserialize, Default)]
struct HarBody {
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<i64>,
    #[serde(rename = "mimeType", alias = "mime_type", default)]
    mime_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    encoding: Option<String>,
    // HAR defines encoding for content only. postData uses a private extension.
    #[serde(rename = "_encoding", skip_serializing_if = "Option::is_none")]
    request_encoding: Option<String>,
    #[serde(
        rename = "_truncated",
        default,
        skip_serializing_if = "std::ops::Not::not"
    )]
    truncated: bool,
    #[serde(
        rename = "_omitted",
        default,
        skip_serializing_if = "std::ops::Not::not"
    )]
    omitted: bool,
}

#[derive(Serialize, Deserialize)]
struct Pair {
    name: String,
    value: String,
}

#[derive(Serialize, Deserialize)]
struct HarTimings {
    send: f64,
    wait: f64,
    receive: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    dns: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    connect: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ssl: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    blocked: Option<f64>,
}

fn field(s: &str) -> Result<()> {
    ensure!(s.len() <= MAX_FIELD_BYTES, "HAR field exceeds 64 KiB");
    Ok(())
}

fn headers(source: &Headers) -> Result<Vec<Pair>> {
    let mut fields = Vec::new();
    for (name, values) in source {
        field(name)?;
        // Ask the shared policy using an empty value so the redactor never
        // slices a UTF-8 secret or copies a short credential in full.
        let sensitive = !util::redact::redact_header(name, "").is_empty();
        for value in values {
            field(value)?;
            ensure!(fields.len() < MAX_FIELDS, "Too many HAR headers");
            let value = if sensitive {
                "[redacted]".to_string()
            } else {
                value.clone()
            };
            fields.push(Pair {
                name: name.clone(),
                value,
            });
        }
    }
    Ok(fields)
}

fn read_headers(fields: Vec<Pair>) -> Result<Headers> {
    let mut headers = Headers::new();
    for Pair { name, value } in fields {
        field(&name)?;
        field(&value)?;
        headers.entry(name).or_default().push(value);
    }
    Ok(headers)
}

fn mime_type(body: &HarBody, headers: &Headers) -> Option<String> {
    if !body.mime_type.is_empty() {
        return Some(body.mime_type.clone());
    }
    headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
        .and_then(|(_, v)| v.first().cloned())
}

fn size(n: Option<u64>) -> Result<i64> {
    n.map(i64::try_from)
        .transpose()
        .context("HAR size too large")
        .map(|n| n.unwrap_or(-1))
}

fn known(n: i64) -> Result<Option<u64>> {
    ensure!(n >= -1, "Invalid HAR body size");
    Ok(u64::try_from(n).ok())
}

// Earlier records can store only the prefix length in BodyRecord::size.
// A zero-length omitted stream without a declared length is still unknown.
fn original_size(body: Option<&BodyRecord>, declared: Option<u64>) -> Option<u64> {
    match body {
        Some(body) if !body.truncated => Some(body.size as u64),
        Some(body) if body.size > 0 => Some((body.size as u64).max(declared.unwrap_or(0))),
        _ => declared,
    }
}

impl HarBody {
    fn retained(
        body: Option<&BodyRecord>,
        mime: Option<&str>,
        length: Option<u64>,
        omitted: bool,
        request: bool,
    ) -> Result<Self> {
        let mime = mime.unwrap_or_default();
        field(mime)?;
        let mut data = Self {
            mime_type: mime.to_string(),
            omitted,
            ..Default::default()
        };
        if !request {
            data.size = Some(size(original_size(body, length))?);
        }
        let Some(body) = body.filter(|_| !omitted) else {
            return Ok(data);
        };
        data.truncated = body.truncated;
        let (text, binary) = match &body.content {
            BodyContent::Empty => (String::new(), false),
            BodyContent::Text(s) => {
                ensure!(s.len() <= MAX_BODY, "HAR body too large");
                (s.clone(), false)
            }
            BodyContent::Binary(bytes) => {
                ensure!(bytes.len() <= MAX_BODY, "HAR body too large");
                (STANDARD.encode(bytes), true)
            }
            BodyContent::Base64(s) => {
                decode(s)?;
                (s.clone(), true)
            }
        };
        data.text = Some(text);
        if binary {
            if request {
                data.request_encoding = Some("base64".into());
            } else {
                data.encoding = Some("base64".into());
            }
        }
        Ok(data)
    }

    fn into_body(self, original: Option<u64>, limit: usize) -> Result<Option<BodyRecord>> {
        field(&self.mime_type)?;
        let Some(text) = self.text.filter(|_| !self.omitted) else {
            return Ok(None);
        };
        ensure!(
            self.encoding.is_none() || self.request_encoding.is_none(),
            "Ambiguous HAR encoding"
        );
        let mut body = match self.encoding.or(self.request_encoding).as_deref() {
            None | Some("") | Some("utf-8") => {
                ensure!(text.len() <= MAX_BODY, "HAR body too large");
                if text.is_empty() {
                    BodyRecord::empty()
                } else if text.len() > limit {
                    BodyRecord::from_bytes(text.as_bytes(), limit, Some("text/plain"))
                } else {
                    BodyRecord::new_text(text, false)
                }
            }
            Some("base64") => {
                let bytes = decode(&text)?;
                BodyRecord::from_bytes(&bytes, limit, None)
            }
            _ => anyhow::bail!("Unsupported HAR body encoding"),
        };
        if let Some(n) = original {
            let n = usize::try_from(n)?;
            body.truncated |= n > body.size;
            body.size = body.size.max(n);
        }
        body.truncated |= self.truncated;
        if limit == 0 && body.size > 0 {
            return Ok(None);
        }
        Ok(Some(body))
    }
}

fn decode(text: &str) -> Result<Vec<u8>> {
    ensure!(
        text.len() <= MAX_BODY.div_ceil(3) * 4,
        "HAR Base64 body too large"
    );
    let bytes = STANDARD
        .decode(text)
        .map_err(|_| anyhow::anyhow!("Invalid HAR Base64 body"))?;
    ensure!(bytes.len() <= MAX_BODY, "HAR body too large");
    Ok(bytes)
}
fn duration(ms: f64) -> Result<u64> {
    ensure!(
        ms.is_finite() && (0.0..=MAX_TIME as f64).contains(&ms),
        "Invalid HAR duration"
    );
    Ok(ms.round() as u64)
}

fn end(start: u64, ms: u64) -> Result<u64> {
    start
        .checked_add(ms)
        .filter(|v| *v <= MAX_TIME)
        .context("HAR timestamp out of range")
}

fn phase(ms: Option<f64>) -> Result<Option<u64>> {
    ms.filter(|v| *v != -1.0).map(duration).transpose()
}

impl HarEntry {
    fn timing(&self) -> Result<TimingRecord> {
        let legacy = self.started_date_time.parse::<u64>().ok();
        let start = match legacy {
            Some(ms) => ms,
            None => u64::try_from(
                OffsetDateTime::parse(&self.started_date_time, &Rfc3339)
                    .context("Invalid HAR startedDateTime")?
                    .unix_timestamp_nanos()
                    .div_euclid(1_000_000),
            )?,
        };
        let total = duration(self.time)?;
        let end_time = end(start, total)?;
        let t = &self.timings;
        let blocked = end(start, phase(t.blocked)?.unwrap_or_default())?;
        let dns_end = phase(t.dns)?.map(|n| end(blocked, n)).transpose()?;
        let base = dns_end.unwrap_or(blocked);
        let connect = phase(t.connect)?;
        let ssl = phase(t.ssl)?;
        // HAR connect includes SSL. Old Qianlier files used separate phases
        // and measured send from the original start time.
        let tcp = connect.map(|n| {
            if legacy.is_some() {
                n
            } else {
                n.saturating_sub(ssl.unwrap_or(0))
            }
        });
        let connect_end = tcp.map(|n| end(base, n)).transpose()?;
        let tls_end = ssl
            .map(|n| end(connect_end.unwrap_or(base), n))
            .transpose()?;
        let sent_from = if legacy.is_some() {
            start
        } else {
            tls_end.or(connect_end).unwrap_or(base)
        };
        let send = phase(Some(t.send))?;
        let wait = phase(Some(t.wait))?;
        let receive = phase(Some(t.receive))?;
        let request_time = end(sent_from, send.unwrap_or_default())?;
        let ttfb = end(request_time, wait.unwrap_or_default())?;
        let received = end(ttfb, receive.unwrap_or_default())?;
        Ok(TimingRecord {
            network: None,
            start_time: start,
            dns_end,
            connect_end,
            tls_end,
            request_time: send.map(|_| request_time),
            ttfb: wait.map(|_| ttfb),
            response_time: Some(if legacy.is_some() { end_time } else { received }),
            end_time: Some(end_time),
            total_duration_ms: Some(total),
        })
    }

    fn from_record(rec: &TrafficRecord) -> Result<Self> {
        let t = &rec.timing;
        let start = t.start_time;
        let total = t
            .total_duration_ms
            .or_else(|| t.end_time.map(|n| n.saturating_sub(start)))
            .unwrap_or_default();
        let finish = end(start, total)?;
        let mut cursor = start;
        let mut elapsed = |instant: Option<u64>| {
            instant.map(|n| {
                let next = n.clamp(cursor, finish);
                let diff = next - cursor;
                cursor = next;
                diff as f64
            })
        };
        let dns = elapsed(t.dns_end);
        let tcp = elapsed(t.connect_end);
        let ssl = elapsed(t.tls_end);
        let connect = tcp
            .or(ssl)
            .map(|_| tcp.unwrap_or_default() + ssl.unwrap_or_default());
        let send = elapsed(t.request_time).unwrap_or_default();
        let wait = elapsed(t.ttfb).unwrap_or_default();
        let receive = (finish - cursor) as f64;
        // HAR connect includes TLS. Never convert gaps, overlap or an
        // unobserved stream into send/receive time. -1 is unavailable.
        let timings = if let Some(n) = &t.network {
            let ms = |span: Option<crate::timing::Span>| {
                span.and_then(|s| s.duration()).map(|us| us as f64 / 1000.)
            };
            let ssl = ms(n.tls);
            HarTimings {
                dns: ms(n.dns),
                connect: ms(n.tcp).map(|tcp| tcp + ssl.unwrap_or_default()),
                ssl,
                send: ms(n.send).unwrap_or(-1.),
                wait: ms(n.wait).unwrap_or(-1.),
                receive: ms(n.download).unwrap_or(-1.),
                blocked: None,
            }
        } else {
            HarTimings {
                send,
                wait,
                receive,
                dns,
                connect,
                ssl,
                blocked: None,
            }
        };
        let req = &rec.request;
        let resp = rec.response.as_ref();
        field(&req.uri)?;
        field(&req.method)?;
        field(&rec.metadata.http_version)?;
        if let Some(response) = resp {
            field(&response.status_text)?;
        }
        let mut query_string = Vec::new();
        if let Some(query) = &req.query {
            field(query)?;
            for pair in query.split('&') {
                ensure!(query_string.len() < MAX_FIELDS, "Too many HAR query fields");
                let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
                query_string.push(Pair {
                    name: name.into(),
                    value: value.into(),
                });
            }
        }
        let request_size = original_size(req.body.as_ref(), req.content_length);
        let post_data = if req.body.is_some() || req.body_omitted() {
            Some(HarBody::retained(
                req.body.as_ref(),
                req.content_type.as_deref(),
                request_size,
                req.body_omitted(),
                true,
            )?)
        } else {
            None
        };
        let body = resp.and_then(|r| r.body.as_ref());
        let length = resp.and_then(|r| r.content_length);
        let omitted = resp.is_some_and(|r| r.body_omitted)
            || (body.is_none() && length.is_some_and(|n| n > 0));
        let content = HarBody::retained(
            body,
            resp.and_then(|r| r.content_type.as_deref()),
            length,
            omitted,
            false,
        )?;
        Ok(Self {
            started_date_time: Timestamp::from_milliseconds(i64::try_from(start)?)
                .context("Invalid HAR start time")?
                .to_utc()
                .format(format_description!(
                    "[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:3]Z"
                ))?,
            time: t
                .network
                .as_ref()
                .filter(|n| !n.streaming)
                .map_or(total as f64, |n| n.total as f64 / 1000.),
            request: HarRequest {
                method: req.method.clone(),
                url: req.uri.clone(),
                http_version: rec.metadata.http_version.clone(),
                headers: headers(&req.headers)?,
                query_string,
                cookies: vec![],
                headers_size: -1,
                body_size: size(request_size)?,
                post_data,
            },
            response: HarResponse {
                status: resp.map_or(0, |r| r.status_code),
                status_text: resp.map(|r| r.status_text.clone()).unwrap_or_default(),
                http_version: rec.metadata.http_version.clone(),
                headers: resp
                    .map(|r| headers(&r.headers))
                    .transpose()?
                    .unwrap_or_default(),
                cookies: vec![],
                content,
                redirect_url: String::new(),
                headers_size: -1,
                body_size: size(length.or_else(|| body.map(|b| b.size as u64)))?,
            },
            cache: Default::default(),
            timings,
        })
    }

    fn into_record(self, limit: usize) -> Result<TrafficRecord> {
        let timing = self.timing()?;
        let req = self.request;
        let resp = self.response;
        for s in [
            &req.method,
            &req.url,
            &req.http_version,
            &resp.http_version,
            &resp.status_text,
            &resp.redirect_url,
        ] {
            field(s)?;
        }
        let headers = read_headers(req.headers)?;
        let length = known(req.body_size)?;
        let uri = req.url.parse::<http::Uri>().ok();
        let scheme = uri.as_ref().and_then(|v| v.scheme_str()).map(String::from);
        let tls_enabled =
            matches!(scheme.as_deref(), Some("https" | "wss")) || timing.tls_end.is_some();
        let host = uri
            .as_ref()
            .and_then(|v| v.host())
            .map(String::from)
            .or_else(|| {
                headers
                    .iter()
                    .find(|(k, _)| k.eq_ignore_ascii_case("host"))
                    .and_then(|(_, v)| v.first().cloned())
            });
        let path = uri
            .as_ref()
            .map(|v| v.path().to_owned())
            .unwrap_or_default();
        for item in &req.query_string {
            field(&item.name)?;
            field(&item.value)?;
        }
        let mut query = uri.as_ref().and_then(|v| v.query()).map(String::from);
        if query.is_none() && !req.query_string.is_empty() {
            let mut q = String::new();
            for item in req.query_string {
                ensure!(
                    q.len() + item.name.len() + item.value.len() + 2 <= MAX_FIELD_BYTES,
                    "HAR query too long"
                );
                if !q.is_empty() {
                    q.push('&');
                }
                q.push_str(&item.name);
                q.push('=');
                q.push_str(&item.value);
            }
            query = Some(q);
        }
        let has_post = req.post_data.is_some();
        let post = req.post_data.unwrap_or_default();
        let content_type = mime_type(&post, &headers);
        let body = post.into_body(length, limit)?;
        let mut request = RequestRecord {
            method: req.method,
            uri: req.url,
            scheme,
            host,
            path,
            query,
            headers,
            body,
            content_type,
            content_length: length,
        };
        if has_post && request.body.is_none() {
            request.omit_body();
        }
        let headers = read_headers(resp.headers)?;
        let content_type = mime_type(&resp.content, &headers);
        let wire_size = known(resp.body_size)?;
        let original = known(resp.content.size.unwrap_or(-1))?;
        let omitted = resp.content.omitted;
        let body = resp.content.into_body(original, limit)?;
        let body_omitted = omitted
            || (body.is_none()
                && (original.unwrap_or_default() > 0 || wire_size.unwrap_or_default() > 0));
        let response = ResponseRecord {
            status_code: resp.status,
            status_text: resp.status_text,
            headers,
            body,
            content_type,
            content_length: wire_size.or(original),
            body_omitted,
        };
        Ok(TrafficRecord {
            id: uuid::Uuid::new_v4().to_string(),
            request,
            response: Some(response),
            timing,
            metadata: MetadataRecord {
                source: TrafficSource::Proxy,
                client_addr: String::new(),
                server_addr: String::new(),
                tls_enabled,
                tls_version: None,
                cipher_suite: None,
                http_version: req.http_version,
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
        })
    }
}

// Page cold records one at a time. Limit serialized bytes, including JSON
// escaping and Base64 expansion, before growing the output buffer.
pub struct HarWriter {
    bytes: Vec<u8>,
    entries: usize,
}

impl Write for HarWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if buf.len() > MAX_HAR_BYTES - self.bytes.len() {
            return Err(io::Error::other("HAR exceeds 64 MiB"));
        }
        self.bytes.extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl HarWriter {
    pub fn new() -> Result<Self> {
        let mut writer = Self {
            bytes: Vec::new(),
            entries: 0,
        };
        write!(
            writer,
            r#"{{"log": {{"version": "1.2", "creator": {{"name": "Qianlier", "version": "{}"}}, "entries": ["#,
            env!("CARGO_PKG_VERSION")
        )?;
        Ok(writer)
    }
    pub fn push(&mut self, record: &TrafficRecord) -> Result<()> {
        if record.metadata.source != TrafficSource::Proxy {
            return Ok(());
        }
        ensure!(self.entries < MAX_HAR_ENTRIES, "HAR exceeds 5000 entries");
        let entry = HarEntry::from_record(record)?;
        if self.entries > 0 {
            self.write_all(b",\n")?;
        }
        serde_json::to_writer_pretty(&mut *self, &entry)?;
        self.entries += 1;
        Ok(())
    }
    pub fn finish(mut self) -> Result<String> {
        self.write_all(b"]}}")?;
        Ok(String::from_utf8(self.bytes)?)
    }
}

pub fn export_har(entries: &[&TrafficRecord]) -> Result<String> {
    let mut writer = HarWriter::new()?;
    for record in entries {
        writer.push(record)?;
    }
    writer.finish()
}

pub fn import_har(json: &str) -> Result<Vec<TrafficRecord>> {
    import_har_with_body_limit(json, crate::MAX_BODY_CAPTURE_SIZE)
}

pub fn import_har_with_body_limit(json: &str, limit: usize) -> Result<Vec<TrafficRecord>> {
    ensure!(json.len() <= MAX_HAR_BYTES, "HAR exceeds 64 MiB");
    let har: HarFile = serde_json::from_str(json)
        .map_err(|e| anyhow::anyhow!("Invalid HAR at line {}, column {}", e.line(), e.column()))?;
    ensure!(har.log.version == "1.2", "Unsupported HAR version");
    har.log
        .entries
        .into_iter()
        .map(|entry| entry.into_record(limit.min(MAX_BODY)))
        .collect()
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
