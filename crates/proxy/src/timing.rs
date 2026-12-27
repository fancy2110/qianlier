//! All offsets are monotonic microseconds relative to handler entry.
//! Connection setup belongs only to the request that dialled and used the socket.
use serde::{Deserialize, Serialize};
use std::{net::IpAddr, time::Instant};

pub(crate) mod connector;
mod transfer;
pub(crate) use transfer::Exchange;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Span {
    pub start: u64,
    pub end: u64,
}
impl Span {
    pub fn duration(self) -> Option<u64> {
        self.end.checked_sub(self.start)
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Failure {
    Proxy,
    Dns,
    Tcp,
    Tls,
    Upstream,
    Download,
    ClientTls,
    Dial,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkTiming {
    pub total: u64,
    pub request_pause: Option<Span>,
    pub response_pause: Option<Span>,
    pub upload_delay: Option<Span>,
    pub download_delay: Option<Span>,
    pub dns: Option<Span>,
    pub tcp: Option<Span>,
    pub tls: Option<Span>,
    pub send: Option<Span>,
    pub wait: Option<Span>,
    /// Dispatch to parsed response headers. Includes any setup and writes.
    pub headers: Option<Span>,
    pub download: Option<Span>,
    pub client_tls: Option<Span>,
    pub dial: Option<Span>,
    pub host: Option<String>,
    pub addresses: Vec<IpAddr>,
    pub addresses_truncated: bool,
    pub peer: Option<IpAddr>,
    pub reused: Option<bool>,
    pub error: Option<String>,
    pub failure: Option<Failure>,
    pub upstream: Option<String>,
    pub https: bool,
    pub upload_bytes: Option<u64>,
    pub download_bytes: Option<u64>,
    pub encoded: bool,
    pub compressible: bool,
    pub conditional: bool,
    pub revalidated: bool,
    pub server: Vec<(String, f64)>,
    pub streaming: bool,
    pub finished_stream: bool,
}

impl NetworkTiming {
    pub(crate) fn retained_bytes(&self) -> usize {
        std::mem::size_of::<Self>()
            + self.addresses.capacity() * std::mem::size_of::<IpAddr>()
            + [&self.host, &self.error, &self.upstream]
                .into_iter()
                .flatten()
                .map(String::len)
                .sum::<usize>()
            + self.server.iter().map(|(k, _)| k.len() + 32).sum::<usize>()
    }
    pub(crate) fn install(self, timing: &mut crate::TimingRecord) {
        let epoch = timing.start_time;
        let stamp = |us: u64| epoch.saturating_add(us / 1000);
        timing.total_duration_ms = Some(self.total / 1000);
        timing.end_time = Some(stamp(self.total));
        timing.request_time = self.wait.map(|s| stamp(s.start));
        timing.ttfb = self.wait.map(|s| stamp(s.end));
        timing.response_time = self.headers.map(|s| stamp(s.end));
        timing.network = Some(Box::new(self));
    }
}

pub(crate) fn micros(start: Instant) -> u64 {
    start.elapsed().as_micros() as u64
}

// Split only outside quoted descriptions. Never retain descriptions, which can
// contain arbitrary application data. Missing or malformed dur is not zero.
fn fields(value: &str, separator: char) -> impl Iterator<Item = &str> {
    let mut quoted = false;
    let mut escaped = false;
    value.split(move |c| {
        if escaped {
            escaped = false;
            return false;
        }
        if quoted && c == '\\' {
            escaped = true;
        }
        if c == '"' {
            quoted = !quoted;
        }
        !quoted && c == separator
    })
}
pub fn server_metrics(headers: &http::HeaderMap) -> Vec<(String, f64)> {
    headers
        .get_all("server-timing")
        .iter()
        .filter_map(|h| h.to_str().ok())
        .flat_map(|s| fields(s, ','))
        .filter_map(|entry| {
            let mut parts = fields(entry, ';');
            let name = parts.next()?.trim();
            if name.is_empty()
                || name.len() > 64
                || !name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
            {
                return None;
            }
            let raw = parts
                .filter_map(|v| v.split_once('='))
                .find(|(k, _)| k.trim().eq_ignore_ascii_case("dur"))?
                .1
                .trim();
            let value = raw
                .strip_prefix('"')
                .and_then(|v| v.strip_suffix('"'))
                .unwrap_or(raw)
                .parse::<f64>()
                .ok()?;
            (value.is_finite() && value >= 0.).then(|| (name.to_owned(), value))
        })
        .take(16)
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn server_timing_preserves_only_reported_durations() {
        let mut h = http::HeaderMap::new();
        h.append(
            "server-timing",
            r#"edge;desc="a,db;dur=9";dur=3.5, no, bad;dur=NaN"#
                .parse()
                .unwrap(),
        );
        h.append(
            "server-timing",
            "cache;dur=0, invalid;dur=-1".parse().unwrap(),
        );
        assert_eq!(
            super::server_metrics(&h),
            vec![("edge".into(), 3.5), ("cache".into(), 0.)]
        );
    }
}
