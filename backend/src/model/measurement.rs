//! Fixed-size native projection. No headers, IP lists, payloads or per-frame reads.
use proxy::timing::{NetworkTiming, Span};

#[derive(Clone, Copy, Debug, Default)]
pub struct Measurement {
    pub phases: [Option<u64>; 11],
    pub upload: Option<u64>,
    pub download: Option<u64>,
    pub failure: bool,
    pub revalidated: bool,
    pub encoded: bool,
    pub compressible: bool,
    pub legacy: bool,
    pub truncated: bool,
    pub missing: bool,
    pub pending: bool,
}
impl Measurement {
    pub fn from_record(record: &proxy::TrafficRecord) -> Self {
        let n = record.timing.network.as_deref();
        let mut sample = Self {
            legacy: n.is_none(),
            ..Default::default()
        };
        let response = record.response.as_ref();
        sample.truncated = response
            .and_then(|r| r.body.as_ref())
            .is_some_and(|b| b.truncated);
        sample.missing = response.is_none_or(|r| {
            r.transferred_body_size(&record.request.method) != Some(0)
                && (r.body_omitted || r.body.is_none())
        });
        if let Some(n) = n {
            sample.apply(n);
        } else {
            sample.phases[0] = record
                .timing
                .total_duration_ms
                .and_then(|v| v.checked_mul(1000));
        }
        sample
    }
    fn apply(&mut self, n: &NetworkTiming) {
        self.pending = n.streaming;
        self.failure = n.failure.is_some();
        self.upload = n.upload_bytes;
        self.download = n.download_bytes;
        self.revalidated = n.revalidated;
        self.encoded = n.encoded;
        self.compressible = n.compressible;
        let mut pauses = [
            n.request_pause,
            n.response_pause,
            n.upload_delay,
            n.download_delay,
        ]
        .into_iter()
        .flatten()
        .peekable();
        let pause = pauses
            .peek()
            .is_some()
            .then(|| pauses.try_fold(0u64, |acc, span| acc.checked_add(span.duration()?)))
            .flatten();
        self.phases = [
            (!n.streaming).then_some(n.total),
            pause,
            n.dns.and_then(Span::duration),
            n.tcp.and_then(Span::duration),
            n.tls.and_then(Span::duration),
            n.send.and_then(Span::duration),
            n.wait.and_then(Span::duration),
            n.headers.and_then(Span::duration),
            n.download.and_then(Span::duration),
            n.client_tls.and_then(Span::duration),
            n.dial.and_then(Span::duration),
        ];
    }
}

/// Size of the selected, retained representation only. Never feeds wire totals.
/// Decode off the UI thread and stream into a sink, bounding input and output.
pub fn decoded_size(record: &proxy::TrafficRecord) -> Option<u64> {
    use base64::Engine;
    use proxy::BodyContent::*;
    use std::io::Read;
    const INPUT: usize = 2 * 1024 * 1024;
    const OUTPUT: u64 = 8 * 1024 * 1024;
    let res = record.response.as_ref()?;
    let body = res.body.as_ref()?;
    if res.body_omitted
        || body.truncated
        || record.request.method == "HEAD"
        || matches!(res.status_code, 100..=199 | 204 | 205 | 304)
    {
        return None;
    }
    let mut encodings = res
        .headers
        .iter()
        .filter(|(k, _)| k.eq_ignore_ascii_case("content-encoding"))
        .flat_map(|(_, v)| v);
    let encoding = encodings.next().map_or("identity", |s| s.trim());
    if encodings.next().is_some() {
        return None;
    }
    if encoding.eq_ignore_ascii_case("identity") {
        let size = match &body.content {
            Text(s) => s.len(),
            Binary(b) => b.len(),
            Empty => 0,
            Base64(s) if s.len() <= 2 * INPUT => base64::engine::general_purpose::STANDARD
                .decode(s)
                .ok()?
                .len(),
            _ => return None,
        };
        return (size == body.size).then_some(size as u64);
    }
    if !encoding.eq_ignore_ascii_case("gzip") || body.size > INPUT {
        return None;
    }
    let decoded;
    let data = match &body.content {
        Binary(b) => b.as_slice(),
        Base64(s) if s.len() <= 2 * INPUT => {
            decoded = base64::engine::general_purpose::STANDARD.decode(s).ok()?;
            &decoded
        }
        _ => return None,
    };
    if data.len() != body.size {
        return None;
    }
    let mut stream = flate2::read::MultiGzDecoder::new(data).take(OUTPUT + 1);
    let len = std::io::copy(&mut stream, &mut std::io::sink()).ok()?;
    (len <= OUTPUT).then_some(len)
}
