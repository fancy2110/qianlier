use crate::websocket::WsFrame;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc;

#[derive(Debug, Clone)]
pub struct StampedTrafficRecord {
    pub record: TrafficRecord,
    pub dataset_generation: u64,
}

#[derive(Clone)]
pub struct TrafficRecordSender {
    sender: TrafficSenderKind,
    dataset_epoch: Arc<AtomicU64>,
    fixed_generation: Option<u64>,
}

#[derive(Clone)]
enum TrafficSenderKind {
    Stamped(mpsc::UnboundedSender<StampedTrafficRecord>),
    Legacy(mpsc::UnboundedSender<TrafficRecord>),
}

#[derive(Debug, Clone, Copy)]
pub struct TrafficRecordSendError;

impl std::fmt::Display for TrafficRecordSendError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("traffic record receiver closed")
    }
}

impl TrafficRecordSender {
    pub fn new(
        sender: mpsc::UnboundedSender<StampedTrafficRecord>,
        dataset_epoch: Arc<AtomicU64>,
    ) -> Self {
        Self {
            sender: TrafficSenderKind::Stamped(sender),
            dataset_epoch,
            fixed_generation: None,
        }
    }

    pub fn legacy(sender: mpsc::UnboundedSender<TrafficRecord>) -> Self {
        Self {
            sender: TrafficSenderKind::Legacy(sender),
            dataset_epoch: Arc::new(AtomicU64::new(0)),
            fixed_generation: None,
        }
    }

    pub fn capture(&self) -> Self {
        Self {
            sender: self.sender.clone(),
            dataset_epoch: self.dataset_epoch.clone(),
            fixed_generation: Some(self.dataset_epoch.load(Ordering::Acquire)),
        }
    }

    pub fn send(&self, record: TrafficRecord) -> Result<(), TrafficRecordSendError> {
        let dataset_generation = self
            .fixed_generation
            .unwrap_or_else(|| self.dataset_epoch.load(Ordering::Acquire));
        match &self.sender {
            TrafficSenderKind::Stamped(sender) => sender
                .send(StampedTrafficRecord {
                    record,
                    dataset_generation,
                })
                .map_err(|_| TrafficRecordSendError),
            TrafficSenderKind::Legacy(sender) => {
                sender.send(record).map_err(|_| TrafficRecordSendError)
            }
        }
    }
}

impl From<mpsc::UnboundedSender<TrafficRecord>> for TrafficRecordSender {
    fn from(sender: mpsc::UnboundedSender<TrafficRecord>) -> Self {
        Self::legacy(sender)
    }
}

#[cfg(test)]
mod publication_epoch_tests {
    use super::*;

    fn record(path: &str) -> TrafficRecord {
        let request = RequestRecord {
            method: "GET".into(),
            uri: format!("https://epoch.test{path}"),
            scheme: Some("https".into()),
            host: Some("epoch.test".into()),
            path: path.into(),
            query: None,
            headers: HashMap::new(),
            body: None,
            content_type: None,
            content_length: None,
        };
        TrafficRecord::new(
            request,
            "127.0.0.1:10000".parse().expect("client address"),
            "127.0.0.1:443".parse().expect("server address"),
        )
    }

    #[test]
    fn record_sender_keeps_flow_epoch_through_terminal_and_new_b() {
        let dataset_epoch = Arc::new(AtomicU64::new(41));
        let (tx, mut rx) = mpsc::unbounded_channel();
        let sender = TrafficRecordSender::new(tx, dataset_epoch.clone());
        let flow_sender = sender.capture();
        flow_sender.send(record("/A-initial")).expect("queue A");

        dataset_epoch.store(42, Ordering::Release);
        flow_sender
            .send(record("/A-terminal"))
            .expect("queue A terminal");
        let old_a = rx.try_recv().expect("release A after clear");
        let old_a_terminal = rx.try_recv().expect("release terminal A after clear");
        assert_eq!(old_a.dataset_generation, 41);
        assert_eq!(old_a_terminal.dataset_generation, 41);

        sender.capture().send(record("/B")).expect("queue B");
        let new_b = rx.try_recv().expect("receive B");
        assert_eq!(new_b.dataset_generation, 42);
        assert_eq!(new_b.record.request.path, "/B");
    }
}

/// How a TrafficRecord was sourced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrafficSource {
    /// Regular explicit HTTP proxy or CONNECT.
    Proxy,
    /// Raw packet capture.
    #[serde(alias = "pcap")]
    Capture,
    /// Tunneled from a mobile device.
    Tunnel,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrafficRecord {
    pub id: String,
    pub request: RequestRecord,
    pub response: Option<ResponseRecord>,
    pub timing: TimingRecord,
    pub metadata: MetadataRecord,
    pub ws_frame: Option<WsFrame>,
    /// Connection-level ordered frame stream (present for an aggregated
    /// WebSocket session). `ws_frame` mirrors the first/representative frame
    /// for list views that only understand single frames.
    #[serde(default)]
    pub ws_frames: Vec<WsFrame>,
}

impl TrafficRecord {
    pub fn new(request: RequestRecord, client_addr: SocketAddr, server_addr: SocketAddr) -> Self {
        let id = generate_record_id();
        let start_time = current_timestamp_millis();

        Self {
            id,
            request,
            response: None,
            timing: TimingRecord {
                network: None,
                start_time,
                dns_end: None,
                connect_end: None,
                tls_end: None,
                request_time: None,
                ttfb: None,
                response_time: None,
                end_time: None,
                total_duration_ms: None,
            },
            metadata: MetadataRecord {
                source: TrafficSource::Proxy,
                client_addr: client_addr.to_string(),
                server_addr: server_addr.to_string(),
                tls_enabled: false,
                tls_version: None,
                cipher_suite: None,
                http_version: "HTTP/1.1".to_string(),
                tags: Vec::new(),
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
    }

    /// Attach the local application that owns the connection. Called once
    /// when a client connection is accepted and inherited by every record
    /// produced over that connection (HTTP, CONNECT-MITM, WebSocket frames).
    pub fn set_source_app(&mut self, app: crate::source_app::SourceApp) {
        self.metadata.source_app = Some(app);
    }

    pub fn new_tunneled(
        device_id: String,
        connection_id: String,
        target_host: String,
        target_port: u16,
        tunnel_type: crate::record::TunnelType,
    ) -> Self {
        use std::net::{IpAddr, Ipv4Addr};
        let id = generate_record_id();
        let start_time = current_timestamp_millis();
        let dummy_addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(127, 0, 0, 1)), 0);

        let request = RequestRecord {
            method: "TUNNEL".to_string(),
            uri: format!("{}:{}", target_host, target_port),
            scheme: Some("tunnel".to_string()),
            host: Some(target_host),
            path: "/".to_string(),
            query: None,
            headers: HashMap::new(),
            body: None,
            content_type: None,
            content_length: None,
        };

        Self {
            id,
            request,
            response: None,
            timing: TimingRecord {
                network: None,
                start_time,
                dns_end: None,
                connect_end: None,
                tls_end: None,
                request_time: None,
                ttfb: None,
                response_time: None,
                end_time: None,
                total_duration_ms: None,
            },
            metadata: MetadataRecord {
                source: TrafficSource::Tunnel,
                client_addr: device_id.clone(),
                server_addr: dummy_addr.to_string(),
                tls_enabled: false,
                tls_version: None,
                cipher_suite: None,
                http_version: "TUNNEL".to_string(),
                tags: Vec::new(),
                notes: None,
                device_id: Some(device_id),
                device_name: None,
                connection_id: Some(connection_id),
                tunnel_type: Some(tunnel_type),
                inspection_mode: None,
                replay_of: None,
                source_app: None,
            },
            ws_frame: None,
            ws_frames: Vec::new(),
        }
    }

    pub fn set_response(&mut self, response: ResponseRecord) {
        let end_time = current_timestamp_millis();
        if self.timing.response_time.is_none() {
            self.timing.response_time = Some(end_time);
        }
        self.response = Some(response);
        self.timing.end_time = Some(end_time);
        self.timing.total_duration_ms = Some(end_time.saturating_sub(self.timing.start_time));
    }

    pub fn set_tls_info(&mut self, enabled: bool, version: Option<String>) {
        self.metadata.tls_enabled = enabled;
        self.metadata.tls_version = version;
    }

    pub fn set_tls_cipher(&mut self, cipher_suite: String) {
        self.metadata.cipher_suite = Some(cipher_suite);
    }

    pub fn set_dns_end(&mut self, timestamp_ms: u64) {
        self.timing.dns_end = Some(timestamp_ms);
    }
    pub fn set_connect_end(&mut self, timestamp_ms: u64) {
        self.timing.connect_end = Some(timestamp_ms);
    }
    pub fn set_tls_end(&mut self, timestamp_ms: u64) {
        self.timing.tls_end = Some(timestamp_ms);
    }
    pub fn set_request_time(&mut self, timestamp_ms: u64) {
        self.timing.request_time = Some(timestamp_ms);
    }
    pub fn set_ttfb(&mut self, timestamp_ms: u64) {
        self.timing.ttfb = Some(timestamp_ms);
    }
    pub fn set_response_time(&mut self, timestamp_ms: u64) {
        self.timing.response_time = Some(timestamp_ms);
    }

    pub fn set_http_version(&mut self, version: &http::Version) {
        self.metadata.http_version = format!("{:?}", version);
    }

    pub fn set_ws_frame(&mut self, frame: WsFrame) {
        self.ws_frame = Some(frame);
    }

    /// Append a frame to this record's connection-level frame stream and keep
    /// `ws_frame` pointing at the latest frame for single-frame list views.
    pub fn push_ws_frame(&mut self, frame: WsFrame) {
        self.ws_frame = Some(frame.clone());
        self.ws_frames.push(frame);
    }

    /// Build an aggregated WebSocket session record carrying every frame
    /// observed on one connection, ordered by sequence number.
    pub fn from_ws_frames(
        mut frames: Vec<WsFrame>,
        client_addr: SocketAddr,
        server_addr: SocketAddr,
        host: &str,
    ) -> Self {
        frames.sort_by_key(|frame| frame.sequence);
        let from_client = frames
            .first()
            .map(|frame| frame.from_client)
            .unwrap_or(true);
        let first = frames.first().cloned();
        let mut record = Self::from_ws_frame(
            first.unwrap_or_else(|| WsFrame::empty(from_client)),
            client_addr,
            server_addr,
            host,
        );
        record.ws_frames = frames.clone();
        if let Some(latest) = frames.last() {
            record.ws_frame = Some(latest.clone());
        }
        record
    }

    pub fn from_ws_frame(
        frame: WsFrame,
        client_addr: SocketAddr,
        server_addr: SocketAddr,
        host: &str,
    ) -> Self {
        use crate::record::RequestRecord;
        let direction = if frame.from_client {
            "sent"
        } else {
            "received"
        };
        let uri = format!("ws://{}/", host);
        let request_record = RequestRecord {
            method: "WS-FRAME".to_string(),
            uri,
            scheme: Some("ws".to_string()),
            host: Some(host.to_string()),
            path: "/".to_string(),
            query: None,
            headers: HashMap::new(),
            body: None,
            content_length: Some(frame.payload_len),
            content_type: None,
        };
        let mut record = Self::new(request_record, client_addr, server_addr);
        record.set_ws_frame(frame);
        record.metadata.http_version = "WebSocket".to_string();
        record.add_tag(direction.to_string());
        record
    }

    pub fn add_tag(&mut self, tag: String) {
        if !self.metadata.tags.contains(&tag) {
            self.metadata.tags.push(tag);
        }
    }

    /// Record an error that prevented upstream connection.
    pub fn set_error(&mut self, message: String) {
        self.add_tag(format!("error:{}", &message[..message.len().min(64)]));
    }

    /// Set the response status code (for optimistic or synthetic responses).
    pub fn set_response_status(&mut self, status: u16) {
        if self.response.is_none() {
            self.response = Some(ResponseRecord {
                status_code: status,
                status_text: String::new(),
                headers: HashMap::new(),
                body: None,
                content_type: None,
                content_length: None,
                body_omitted: false,
            });
        }
    }

    /// Mark the request as completed now.
    /// Approximate retained heap cost of the whole record, including request
    /// and response bodies, headers, WS frame payloads and owned strings. This
    /// drives the TrafficStore byte budget; it intentionally avoids
    /// serialization and counts the dominant byte containers plus a per-record
    /// constant for fixed/string overhead.
    pub fn retained_memory_bytes(&self) -> usize {
        const PER_RECORD_OVERHEAD: usize = 2048;
        let mut total = PER_RECORD_OVERHEAD;

        if let Some(network) = &self.timing.network {
            total += network.retained_bytes();
        }
        total += self.id.len();
        total += header_bytes(&self.request.headers);
        total += self.request.method.len()
            + self.request.uri.len()
            + self.request.path.len()
            + self.request.host.as_deref().map(str::len).unwrap_or(0);
        if let Some(body) = self.request.body.as_ref() {
            total += body.retained_bytes();
        }

        if let Some(response) = self.response.as_ref() {
            total += response.status_text.len();
            total += header_bytes(&response.headers);
            if let Some(body) = response.body.as_ref() {
                total += body.retained_bytes();
            }
        }

        for frame in &self.ws_frames {
            total +=
                frame.payload_bytes.len() + frame.payload_preview.len() + frame.opcode_label.len();
        }
        if let Some(frame) = self.ws_frame.as_ref() {
            total += frame.payload_bytes.len() + frame.payload_preview.len();
        }

        total
    }

    pub fn set_end_now(&mut self) {
        let now = current_timestamp_millis();
        self.timing.end_time = Some(now);
        self.timing.total_duration_ms = Some(now.saturating_sub(self.timing.start_time));
    }

    pub fn to_json(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string(self)
    }

    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }

    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RequestRecord {
    pub method: String,
    pub uri: String,
    pub scheme: Option<String>,
    pub host: Option<String>,
    pub path: String,
    pub query: Option<String>,
    pub headers: HashMap<String, Vec<String>>,
    pub body: Option<BodyRecord>,
    pub content_type: Option<String>,
    pub content_length: Option<u64>,
}

impl RequestRecord {
    pub fn from_request<T>(req: &http::Request<T>) -> Self {
        let headers = extract_headers(req.headers());
        let content_type = req
            .headers()
            .get(http::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(String::from);
        let content_length = req
            .headers()
            .get(http::header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse().ok());

        let host = req
            .headers()
            .get(http::header::HOST)
            .and_then(|v| v.to_str().ok())
            .map(String::from)
            .or_else(|| req.uri().host().map(String::from));

        Self {
            method: req.method().to_string(),
            uri: req.uri().to_string(),
            scheme: req.uri().scheme_str().map(String::from),
            host,
            path: req.uri().path().to_string(),
            query: req.uri().query().map(String::from),
            headers,
            body: None,
            content_type,
            content_length,
        }
    }

    /// A missing payload is unsafe to replay when the sender declared bytes
    /// or the stream was not retained. A captured prefix is handled separately.
    pub fn body_omitted(&self) -> bool {
        match &self.body {
            Some(body) => body.truncated && matches!(body.content, BodyContent::Empty),
            None => {
                self.content_length.is_some_and(|n| n > 0)
                    || self.headers.iter().any(|(name, values)| {
                        (name.eq_ignore_ascii_case("content-length")
                            && values
                                .iter()
                                .any(|v| v.trim().parse::<u64>().is_ok_and(|n| n > 0)))
                            || (name.eq_ignore_ascii_case("transfer-encoding")
                                && values.iter().any(|v| !v.trim().is_empty()))
                    })
            }
        }
    }

    /// Empty + truncated distinguishes a skipped stream from a complete empty
    /// body in both legacy JSON and SQLite. Zero size here means unknown.
    pub(crate) fn omit_body(&mut self) {
        self.body = Some(BodyRecord {
            size: self
                .content_length
                .and_then(|n| n.try_into().ok())
                .unwrap_or_default(),
            truncated: true,
            ..BodyRecord::empty()
        });
    }

    pub fn set_body(&mut self, body: BodyRecord) {
        self.body = Some(body);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResponseRecord {
    pub status_code: u16,
    pub status_text: String,
    pub headers: HashMap<String, Vec<String>>,
    pub body: Option<BodyRecord>,
    pub content_type: Option<String>,
    pub content_length: Option<u64>,
    /// True when the body exceeded the in-memory buffering cap and was
    /// forwarded streaming without being captured. Lets the UI explain why a
    /// large response has no inspectable body.
    #[serde(default)]
    pub body_omitted: bool,
}

impl ResponseRecord {
    /// HEAD and 304 can advertise the size of a representation that was
    /// never sent. Preserve its headers but exclude it from transfer totals.
    pub fn transferred_body_size(&self, method: &str) -> Option<u64> {
        if method == "HEAD" || matches!(self.status_code, 100..=199 | 204 | 205 | 304) {
            Some(0)
        } else {
            self.content_length
                .or_else(|| self.body.as_ref().map(|b| b.size as u64))
        }
    }

    pub fn from_response<T>(res: &http::Response<T>) -> Self {
        Self::from_parts(res.status(), res.headers())
    }

    pub fn from_parts(status: http::StatusCode, header_map: &http::HeaderMap) -> Self {
        let headers = extract_headers(header_map);
        let content_type = header_map
            .get(http::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(String::from);
        let content_length = header_map
            .get(http::header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse().ok());

        Self {
            status_code: status.as_u16(),
            status_text: status.canonical_reason().unwrap_or("Unknown").to_string(),
            headers,
            body: None,
            content_type,
            content_length,
            body_omitted: false,
        }
    }

    pub fn set_body(&mut self, body: BodyRecord) {
        self.body = Some(body);
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BodyRecord {
    pub size: usize,
    pub content: BodyContent,
    pub truncated: bool,
    pub encoding: Option<String>,
}

impl BodyRecord {
    pub fn new_text(text: String, truncated: bool) -> Self {
        let size = text.len();
        Self {
            size,
            content: BodyContent::Text(text),
            truncated,
            encoding: Some("utf-8".to_string()),
        }
    }

    pub fn new_binary(data: Vec<u8>, truncated: bool) -> Self {
        let size = data.len();
        Self {
            size,
            content: BodyContent::Binary(data),
            truncated,
            encoding: None,
        }
    }

    pub fn new_base64(data: &[u8], truncated: bool) -> Self {
        use base64::Engine;
        let size = data.len();
        let encoded = base64::engine::general_purpose::STANDARD.encode(data);
        Self {
            size,
            content: BodyContent::Base64(encoded),
            truncated,
            encoding: Some("base64".to_string()),
        }
    }

    pub fn empty() -> Self {
        Self {
            size: 0,
            content: BodyContent::Empty,
            truncated: false,
            encoding: None,
        }
    }

    /// Approximate retained heap cost of this body in bytes. Uses the actual
    /// original `size` for non-truncated bodies and the stored payload length
    /// (plus base64 overhead) for truncated/encoded variants. This is a
    /// retention-budget estimate, not an exact allocator measurement.
    pub fn retained_bytes(&self) -> usize {
        let payload = match &self.content {
            BodyContent::Text(text) => text.len(),
            BodyContent::Binary(data) => data.len(),
            // Base64 stores ~4/3 of the original bytes.
            BodyContent::Base64(encoded) => encoded.len() * 3 / 4,
            BodyContent::Empty => 0,
        };
        // When truncated we only kept a prefix; `size` would overstate memory.
        if self.truncated {
            payload
        } else {
            self.size.max(payload)
        }
    }

    pub fn from_bytes(data: &[u8], max_size: usize, content_type: Option<&str>) -> Self {
        if data.is_empty() {
            return Self::empty();
        }

        let truncated = data.len() > max_size;
        let data_to_use = if truncated { &data[..max_size] } else { data };

        let is_text = content_type
            .map(|ct| is_text_content_type(ct))
            .unwrap_or(false);

        let mut record = if is_text {
            match std::str::from_utf8(data_to_use) {
                Ok(text) => Self::new_text(text.to_string(), truncated),
                Err(_) => Self::new_base64(data_to_use, truncated),
            }
        } else {
            Self::new_base64(data_to_use, truncated)
        };
        record.size = data.len();
        record
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", content = "data")]
pub enum BodyContent {
    Text(String),
    Binary(Vec<u8>),
    Base64(String),
    Empty,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimingRecord {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub network: Option<Box<crate::timing::NetworkTiming>>,
    pub start_time: u64,
    pub dns_end: Option<u64>,
    pub connect_end: Option<u64>,
    pub tls_end: Option<u64>,
    pub request_time: Option<u64>,
    pub ttfb: Option<u64>,
    pub response_time: Option<u64>,
    pub end_time: Option<u64>,
    pub total_duration_ms: Option<u64>,
}

impl TimingRecord {
    pub fn dns_duration_ms(&self) -> Option<u64> {
        if let Some(n) = &self.network {
            return n.dns?.duration().map(|us| us / 1000);
        }
        self.dns_end.map(|e| e.saturating_sub(self.start_time))
    }
    pub fn connect_duration_ms(&self) -> Option<u64> {
        if let Some(n) = &self.network {
            return n.tcp?.duration().map(|us| us / 1000);
        }
        self.connect_end
            .map(|e| e.saturating_sub(self.dns_end.unwrap_or(self.start_time)))
    }
    pub fn tls_duration_ms(&self) -> Option<u64> {
        if let Some(n) = &self.network {
            return n.tls?.duration().map(|us| us / 1000);
        }
        self.tls_end.map(|e| {
            e.saturating_sub(
                self.connect_end
                    .unwrap_or(self.dns_end.unwrap_or(self.start_time)),
            )
        })
    }
    pub fn ttfb_ms(&self) -> Option<u64> {
        if let Some(n) = &self.network {
            return n.wait?.duration().map(|us| us / 1000);
        }
        match (self.ttfb, self.request_time) {
            (Some(t), Some(r)) => Some(t.saturating_sub(r)),
            _ => None,
        }
    }
    pub fn transfer_ms(&self) -> Option<u64> {
        if let Some(n) = &self.network {
            return n.download?.duration().map(|us| us / 1000);
        }
        match (self.end_time, self.ttfb) {
            (Some(e), Some(t)) => Some(e.saturating_sub(t)),
            _ => None,
        }
    }
}

// Before tunnel support, only proxy records were persisted.
fn legacy_traffic_source() -> TrafficSource {
    TrafficSource::Proxy
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetadataRecord {
    #[serde(default = "legacy_traffic_source")]
    pub source: TrafficSource,
    pub client_addr: String,
    pub server_addr: String,
    pub tls_enabled: bool,
    pub tls_version: Option<String>,
    pub cipher_suite: Option<String>,
    pub http_version: String,
    pub tags: Vec<String>,
    pub notes: Option<String>,
    /// Mobile device that originated this traffic.
    pub device_id: Option<String>,
    /// Human-readable device label.
    pub device_name: Option<String>,
    /// Accepted HTTP connection, parent CONNECT, or tunnel session ID.
    pub connection_id: Option<String>,
    /// How the tunnel reached the desktop.
    pub tunnel_type: Option<TunnelType>,
    /// How the traffic was inspected (Phase 3).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inspection_mode: Option<InspectionMode>,
    /// Origin record id when this record was produced by a replay. Lets the
    /// UI aggregate replay children into a thread; records restored from the
    /// spill DB recover the same link via the `replay-source:<id>` tag.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub replay_of: Option<String>,
    /// Local application that opened the proxied connection, when the host
    /// resolver could attribute it (macOS `libproc` scan).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_app: Option<crate::source_app::SourceApp>,
}

/// How a tunnel connection reached the desktop gateway.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TunnelType {
    LanDirect,
    ExistingVpn,
    ReverseTunnel,
    UsbBridge,
}

/// How tunnel traffic was inspected by the proxy engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InspectionMode {
    /// Plain HTTP — full request/response recorded.
    Http,
    /// HTTPS with MITM — decrypted and recorded.
    HttpsMitm,
    /// TLS traffic passed through without decryption.
    TlsPassthrough,
    /// Raw TCP relay (no protocol detection).
    #[default]
    RawTcp,
    /// UDP/QUIC — unsupported, diagnostic only.
    UdpUnsupported,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrafficSummary {
    pub id: String,
    pub method: String,
    pub host: Option<String>,
    pub path: String,
    pub status_code: Option<u16>,
    pub content_type: Option<String>,
    pub request_size: Option<u64>,
    pub response_size: Option<u64>,
    pub duration_ms: Option<u64>,
    pub start_time: u64,
    pub tls_enabled: bool,
    pub tags: Vec<String>,
}

impl From<&TrafficRecord> for TrafficSummary {
    fn from(record: &TrafficRecord) -> Self {
        Self {
            id: record.id.clone(),
            method: record.request.method.clone(),
            host: record.request.host.clone(),
            path: record.request.path.clone(),
            status_code: record.response.as_ref().map(|r| r.status_code),
            content_type: record
                .response
                .as_ref()
                .and_then(|r| r.content_type.clone()),
            request_size: record.request.content_length,
            response_size: record.response.as_ref().and_then(|r| r.content_length),
            duration_ms: record.timing.total_duration_ms,
            start_time: record.timing.start_time,
            tls_enabled: record.metadata.tls_enabled,
            tags: record.metadata.tags.clone(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrafficQuery {
    pub start_time: Option<u64>,
    pub end_time: Option<u64>,
    pub method: Option<String>,
    pub host: Option<String>,
    pub path_pattern: Option<String>,
    pub status_code: Option<u16>,
    pub status_code_range: Option<(u16, u16)>,
    pub content_type: Option<String>,
    pub tags: Option<Vec<String>>,
    pub limit: Option<usize>,
    pub offset: Option<usize>,
    pub order_by: Option<QueryOrderBy>,
}

impl Default for TrafficQuery {
    fn default() -> Self {
        Self {
            start_time: None,
            end_time: None,
            method: None,
            host: None,
            path_pattern: None,
            status_code: None,
            status_code_range: None,
            content_type: None,
            tags: None,
            limit: Some(100),
            offset: Some(0),
            order_by: Some(QueryOrderBy::StartTimeDesc),
        }
    }
}

impl TrafficQuery {
    pub fn builder() -> TrafficQueryBuilder {
        TrafficQueryBuilder::default()
    }

    pub fn last_n_minutes(minutes: u64) -> Self {
        let now = current_timestamp_millis();
        let start = now.saturating_sub(minutes * 60 * 1000);
        Self {
            start_time: Some(start),
            end_time: Some(now),
            ..Default::default()
        }
    }

    pub fn last_n_hours(hours: u64) -> Self {
        Self::last_n_minutes(hours * 60)
    }

    pub fn today() -> Self {
        Self::last_n_hours(24)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum QueryOrderBy {
    StartTimeAsc,
    StartTimeDesc,
    DurationAsc,
    DurationDesc,
}

#[derive(Debug, Clone, Default)]
pub struct TrafficQueryBuilder {
    query: TrafficQuery,
}

impl TrafficQueryBuilder {
    pub fn start_time(mut self, time: u64) -> Self {
        self.query.start_time = Some(time);
        self
    }

    pub fn end_time(mut self, time: u64) -> Self {
        self.query.end_time = Some(time);
        self
    }

    pub fn time_range(mut self, start: u64, end: u64) -> Self {
        self.query.start_time = Some(start);
        self.query.end_time = Some(end);
        self
    }

    pub fn method(mut self, method: impl Into<String>) -> Self {
        self.query.method = Some(method.into());
        self
    }

    pub fn host(mut self, host: impl Into<String>) -> Self {
        self.query.host = Some(host.into());
        self
    }

    pub fn path_pattern(mut self, pattern: impl Into<String>) -> Self {
        self.query.path_pattern = Some(pattern.into());
        self
    }

    pub fn status_code(mut self, code: u16) -> Self {
        self.query.status_code = Some(code);
        self
    }

    pub fn status_code_range(mut self, min: u16, max: u16) -> Self {
        self.query.status_code_range = Some((min, max));
        self
    }

    pub fn content_type(mut self, content_type: impl Into<String>) -> Self {
        self.query.content_type = Some(content_type.into());
        self
    }

    pub fn tags(mut self, tags: Vec<String>) -> Self {
        self.query.tags = Some(tags);
        self
    }

    pub fn limit(mut self, limit: usize) -> Self {
        self.query.limit = Some(limit);
        self
    }

    pub fn offset(mut self, offset: usize) -> Self {
        self.query.offset = Some(offset);
        self
    }

    pub fn order_by(mut self, order: QueryOrderBy) -> Self {
        self.query.order_by = Some(order);
        self
    }

    pub fn build(self) -> TrafficQuery {
        self.query
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QueryResult {
    pub records: Vec<TrafficSummary>,
    pub total_count: usize,
    pub query: TrafficQuery,
}

fn generate_record_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

pub(crate) fn current_timestamp_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn extract_headers(headers: &http::HeaderMap) -> HashMap<String, Vec<String>> {
    let mut result: HashMap<String, Vec<String>> = HashMap::new();
    for (name, value) in headers.iter() {
        let name_str = name.as_str().to_string();
        let value_str = value.to_str().unwrap_or("<binary>").to_string();
        result.entry(name_str).or_default().push(value_str);
    }
    result
}

fn header_bytes(headers: &std::collections::HashMap<String, Vec<String>>) -> usize {
    headers
        .iter()
        .map(|(name, values)| name.len() + values.iter().map(String::len).sum::<usize>())
        .sum()
}

pub(crate) fn is_text_content_type(content_type: &str) -> bool {
    let ct = content_type.to_lowercase();
    ct.starts_with("text/")
        || ct.contains("json")
        || ct.contains("xml")
        || ct.contains("javascript")
        || ct.contains("html")
        || ct.contains("css")
        || ct.contains("urlencoded")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_traffic_record_serialization() {
        let request = RequestRecord {
            method: "GET".to_string(),
            uri: "https://example.com/api/test".to_string(),
            scheme: Some("https".to_string()),
            host: Some("example.com".to_string()),
            path: "/api/test".to_string(),
            query: None,
            headers: HashMap::new(),
            body: None,
            content_type: None,
            content_length: None,
        };

        let record = TrafficRecord::new(
            request,
            "127.0.0.1:12345".parse().expect("valid addr"),
            "0.0.0.0:8080".parse().expect("valid addr"),
        );

        let json = record.to_json().expect("serialization should succeed");
        let parsed = TrafficRecord::from_json(&json).expect("deserialization should succeed");

        assert_eq!(record.id, parsed.id);
        assert_eq!(record.request.method, parsed.request.method);
    }

    #[test]
    fn test_body_record_text() {
        let body = BodyRecord::new_text("Hello, World!".to_string(), false);
        assert_eq!(body.size, 13);
        assert!(!body.truncated);
        match body.content {
            BodyContent::Text(text) => assert_eq!(text, "Hello, World!"),
            _ => panic!("Expected Text content"),
        }
    }

    #[test]
    fn omitted_stream_survives_legacy_request_json() {
        let legacy = r#"{"method":"POST","uri":"/","path":"/","headers":{},"body":null}"#;
        let mut request: RequestRecord = serde_json::from_str(legacy).unwrap();
        assert!(!request.body_omitted());
        request.content_length = Some(1);
        assert!(request.body_omitted());
        request.content_length = None;
        request
            .headers
            .insert("Transfer-Encoding".into(), vec!["chunked".into()]);
        assert!(request.body_omitted()); // legacy absence leaves completeness unconfirmed
        request.set_body(BodyRecord::empty());
        assert!(!request.body_omitted());
        request.set_body(BodyRecord::from_bytes(b"abc", 2, Some("text/plain")));
        assert!(!request.body_omitted());
        request.headers.clear();
        request.omit_body();
        let json = serde_json::to_vec(&request).unwrap();
        let restored: RequestRecord = serde_json::from_slice(&json).unwrap();
        assert!(restored.body_omitted());
        assert_eq!(restored.body.unwrap().size, 0);
    }

    #[test]
    fn capped_binary_reports_original_size() {
        let data = vec![0xff; 2 * 1024 * 1024 + 1];
        let body = BodyRecord::from_bytes(&data, 2 * 1024 * 1024, Some("text/plain"));
        assert!(body.truncated);
        assert_eq!(body.size, data.len());
        assert!(matches!(body.content, BodyContent::Base64(_)));
    }

    #[test]
    fn test_body_record_from_bytes() {
        let data = b"Hello, World!";
        let body = BodyRecord::from_bytes(data, 1024, Some("text/plain"));
        assert_eq!(body.size, 13);
        assert!(!body.truncated);
    }

    #[test]
    fn test_traffic_query_builder() {
        let query = TrafficQuery::builder()
            .method("GET")
            .host("example.com")
            .limit(50)
            .build();

        assert_eq!(query.method, Some("GET".to_string()));
        assert_eq!(query.host, Some("example.com".to_string()));
        assert_eq!(query.limit, Some(50));
    }

    #[test]
    fn test_is_text_content_type() {
        assert!(is_text_content_type("text/plain"));
        assert!(is_text_content_type("text/html"));
        assert!(is_text_content_type("application/json"));
        assert!(is_text_content_type("application/xml"));
        assert!(is_text_content_type("application/javascript"));
        assert!(!is_text_content_type("image/png"));
        assert!(!is_text_content_type("application/octet-stream"));
    }

    #[test]
    fn metadata_inspection_mode_default() {
        let md = MetadataRecord {
            source: TrafficSource::Tunnel,
            client_addr: "127.0.0.1:0".into(),
            server_addr: "127.0.0.1:0".into(),
            tls_enabled: false,
            tls_version: None,
            cipher_suite: None,
            http_version: "1.1".into(),
            tags: vec![],
            notes: None,
            device_id: None,
            device_name: None,
            connection_id: None,
            tunnel_type: None,
            inspection_mode: None,
            replay_of: None,
            source_app: None,
        };
        let json = serde_json::to_string(&md).unwrap();
        assert!(!json.contains("inspection_mode"));
        let md2 = serde_json::from_str::<MetadataRecord>(&json).unwrap();
        assert!(md2.inspection_mode.is_none());
    }

    #[test]
    fn legacy_pcap_traffic_source_still_deserializes() {
        let source: TrafficSource =
            serde_json::from_str("\"pcap\"").expect("legacy source reads back");
        assert_eq!(source, TrafficSource::Capture);
        assert_eq!(
            serde_json::to_string(&TrafficSource::Capture).unwrap(),
            "\"capture\""
        );
    }
}
