//! HTTP/1.1 upgrade only. Opaque CONNECT streams never enter this module.
use crate::{TrafficRecord, websocket::WsFrame};
use base64::{Engine, engine::general_purpose::STANDARD};
use http::{HeaderMap, Method, Version, header};
use hyper::upgrade::OnUpgrade;
use hyper_util::rt::TokioIo;
use std::sync::Mutex;
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    sync::mpsc::UnboundedSender,
};

fn single(headers: &HeaderMap, name: header::HeaderName) -> Option<&str> {
    let mut values = headers.get_all(name).iter();
    let first = values.next()?.to_str().ok()?;
    values.next().is_none().then_some(first.trim())
}

fn upgrade(headers: &HeaderMap) -> bool {
    single(headers, header::UPGRADE).is_some_and(|v| v.eq_ignore_ascii_case("websocket"))
        && headers
            .get_all(header::CONNECTION)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|v| v.split(','))
            .any(|v| v.trim().eq_ignore_ascii_case("upgrade"))
}

pub(crate) fn offer(method: &Method, version: Version, headers: &HeaderMap) -> Option<String> {
    if method != Method::GET
        || version != Version::HTTP_11
        || !upgrade(headers)
        || single(headers, header::SEC_WEBSOCKET_VERSION) != Some("13")
    {
        return None;
    }
    let key = single(headers, header::SEC_WEBSOCKET_KEY)?;
    if key.len() != 24 || STANDARD.decode(key).ok()?.len() != 16 {
        return None;
    }
    Some(key.to_owned())
}

pub(crate) fn protocols(headers: &HeaderMap) -> Vec<String> {
    headers
        .get_all(header::SEC_WEBSOCKET_PROTOCOL)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(','))
        .map(|v| v.trim().to_owned())
        .collect()
}

pub(crate) fn protocol_agreed(headers: &HeaderMap, offered: &[String]) -> bool {
    !headers.contains_key(header::SEC_WEBSOCKET_PROTOCOL)
        || single(headers, header::SEC_WEBSOCKET_PROTOCOL)
            .is_some_and(|v| !v.is_empty() && offered.iter().any(|p| p == v))
}

pub(crate) fn accepted(headers: &HeaderMap, key: &str) -> bool {
    upgrade(headers)
        && single(headers, header::SEC_WEBSOCKET_ACCEPT)
            .is_some_and(|value| value == accept_value(key))
}

// RFC 6455 §4.2.2. Only the fixed 24-byte base64 nonce and 36-byte GUID
// are hashed here. This public protocol echo is not an authentication check.
fn accept_value(key: &str) -> String {
    let mut padded = [0u8; 128];
    padded[..24].copy_from_slice(key.as_bytes());
    padded[24..60].copy_from_slice(b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11");
    padded[60] = 0x80;
    padded[120..].copy_from_slice(&480u64.to_be_bytes());
    let mut state = [
        0x67452301u32,
        0xefcdab89,
        0x98badcfe,
        0x10325476,
        0xc3d2e1f0,
    ];
    for block in padded.chunks_exact(64) {
        let mut words = [0u32; 80];
        for (slot, bytes) in words.iter_mut().zip(block.chunks_exact(4)) {
            *slot = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        }
        for i in 16..80 {
            words[i] = (words[i - 3] ^ words[i - 8] ^ words[i - 14] ^ words[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = state;
        for (i, w) in words.into_iter().enumerate() {
            let (f, k) = match i {
                0..20 => ((b & c) | (!b & d), 0x5a827999),
                20..40 => (b ^ c ^ d, 0x6ed9eba1),
                40..60 => ((b & c) | (b & d) | (c & d), 0x8f1bbcdc),
                _ => (b ^ c ^ d, 0xca62c1d6),
            };
            let next = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(w);
            [a, b, c, d, e] = [next, a, b.rotate_left(30), c, d];
        }
        for (h, v) in state.iter_mut().zip([a, b, c, d, e]) {
            *h = h.wrapping_add(v);
        }
    }
    STANDARD.encode(state.map(u32::to_be_bytes).as_flattened())
}

#[derive(Default)]
struct Direction {
    pending: bytes::BytesMut,
    fragmented: bool,
    closed: bool,
}

#[derive(Default)]
pub(crate) struct Frames {
    directions: [Direction; 2],
    pub(crate) frames: Vec<WsFrame>,
    remaining: usize,
    stopped: bool,
}

impl Frames {
    pub(crate) fn new(limit: usize) -> Self {
        Self {
            remaining: limit.min(crate::MAX_BODY_CAPTURE_SIZE),
            ..Default::default()
        }
    }
    // Never scan for a new boundary inside an invalid or oversized frame.
    // Only this observer stops. Both pumps continue without backpressure
    // from the application or the traffic receiver.
    pub(crate) fn observe(&mut self, chunk: &[u8], from_client: bool) -> bool {
        if chunk.len() > 8192 {
            return chunk
                .chunks(8192)
                .any(|part| self.observe(part, from_client));
        }
        let stream = &mut self.directions[usize::from(from_client)];
        if self.stopped || stream.closed {
            return stream.closed;
        }
        stream.pending.extend_from_slice(chunk);
        while stream.pending.len() >= 2 {
            let raw = &stream.pending;
            let fin = raw[0] & 128 != 0;
            let opcode = raw[0] & 15;
            let masked = raw[1] & 128 != 0;
            let code = raw[1] & 127;
            let (header, length) = match code {
                126 if raw.len() >= 4 => (4, u16::from_be_bytes([raw[2], raw[3]]) as u64),
                127 if raw.len() >= 10 => {
                    (10, u64::from_be_bytes(std::array::from_fn(|i| raw[i + 2])))
                }
                126 | 127 => break,
                n => (2, n as u64),
            };
            if self.frames.len() >= 1024
                || length > 65536
                || length > self.remaining as u64
                || raw[0] & 0x70 != 0
                || masked != from_client
                || !matches!(opcode,0..=2|8..=10)
                || (code == 126 && length < 126)
                || (code == 127 && length < 65536)
                || (opcode >= 8 && (!fin || length > 125))
                || (opcode == 8 && length == 1)
                || (opcode < 8 && (opcode == 0) != stream.fragmented)
            {
                self.stopped = true;
                break;
            }
            let size = header + if masked { 4 } else { 0 } + length as usize;
            if raw.len() < size {
                break;
            }
            let bytes = stream.pending.split_to(size);
            let Some(frame) = WsFrame::parse(&bytes, from_client, self.frames.len() as u64) else {
                self.stopped = true;
                break;
            };
            self.remaining -= length as usize;
            self.frames.push(frame);
            if opcode < 8 {
                stream.fragmented = !fin;
            }
            if opcode == 8 {
                stream.closed = true;
                break;
            }
        }
        stream.closed
    }
}

struct Capture {
    frames: Frames,
    record: Option<TrafficRecord>,
    tx: UnboundedSender<TrafficRecord>,
}

impl Capture {
    // Publish once, even when peers keep TCP open after the close handshake.
    fn finish(&mut self) {
        let Some(mut record) = self.record.take() else {
            return;
        };
        let mut captured = std::mem::take(&mut self.frames);
        captured.stopped |= captured
            .directions
            .iter()
            .any(|d| !d.pending.is_empty() || d.fragmented);
        if captured.frames.is_empty() && !captured.stopped {
            return;
        }
        if captured.stopped {
            record.add_tag("ws-capture-incomplete".into());
        }
        record.ws_frame = captured.frames.last().cloned();
        record.ws_frames = captured.frames;
        record.set_end_now();
        if self.tx.send(record).is_err() {
            tracing::debug!("WebSocket receiver closed");
        }
    }
}

async fn pump(
    mut read: impl AsyncRead + Unpin,
    mut write: impl AsyncWrite + Unpin,
    frames: &Mutex<Capture>,
    client: bool,
) -> std::io::Result<()> {
    let mut buf = [0; 8192];
    loop {
        let n = read.read(&mut buf).await?;
        if n == 0 {
            return write.shutdown().await;
        }
        if let Ok(mut capture) = frames.lock()
            && capture.record.is_some()
        {
            capture.frames.observe(&buf[..n], client);
            if capture.frames.stopped || capture.frames.directions.iter().all(|s| s.closed) {
                capture.finish();
            }
        }
        write.write_all(&buf[..n]).await?;
        write.flush().await?;
    }
}

pub(crate) async fn relay(
    client: OnUpgrade,
    upstream: OnUpgrade,
    capture: Option<(TrafficRecord, usize, UnboundedSender<TrafficRecord>)>,
) {
    let (client, upstream) = match tokio::try_join!(client, upstream) {
        Ok(pair) => pair,
        Err(error) => {
            tracing::debug!(%error,"WebSocket upgrade closed");
            return;
        }
    };
    let mut client = TokioIo::new(client);
    let mut upstream = TokioIo::new(upstream);
    let Some((record, limit, tx)) = capture else {
        if let Err(error) = tokio::io::copy_bidirectional(&mut client, &mut upstream).await {
            tracing::debug!(%error,"WebSocket relay closed");
        }
        return;
    };
    let frames = Mutex::new(Capture {
        frames: Frames::new(limit),
        record: Some(record),
        tx,
    });
    let (cr, cw) = tokio::io::split(client);
    let (sr, sw) = tokio::io::split(upstream);
    if let Err(error) = tokio::try_join!(pump(cr, sw, &frames, true), pump(sr, cw, &frames, false))
    {
        tracing::debug!(%error,"WebSocket relay closed");
    }
    if let Ok(mut capture) = frames.into_inner() {
        capture.finish();
    }
}
