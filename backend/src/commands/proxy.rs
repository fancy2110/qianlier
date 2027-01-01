use tracing::{debug, info, warn};

use crate::state::AppState;
use base64::Engine;

#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct ReplayRequestInput {
    pub source_id: String,
    pub method: Option<String>,
    pub url: Option<String>,
    /// Header overrides. The dialog form sends single string values
    /// (`{name: value}`); callers and tests may send arrays.
    pub headers: Option<std::collections::HashMap<String, ReplayHeaderValue>>,
    pub body: Option<ReplayBodyInput>,
    #[serde(default)]
    pub include_sensitive_headers: bool,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(untagged)]
pub enum ReplayHeaderValue {
    Single(String),
    Multi(Vec<String>),
}

impl ReplayHeaderValue {
    fn into_values(self) -> Vec<String> {
        match self {
            ReplayHeaderValue::Single(value) => vec![value],
            ReplayHeaderValue::Multi(values) => values,
        }
    }
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(tag = "encoding", rename_all = "snake_case")]
pub enum ReplayBodyInput {
    Text { data: String },
    Base64 { data: String },
}

struct PreparedReplay {
    source_id: String,
    method: reqwest::Method,
    url: reqwest::Url,
    headers: reqwest::header::HeaderMap,
    body: Vec<u8>,
    request: proxy::RequestRecord,
}

/// Keep origin-form targets (including their query) intact in the editor.
pub fn replay_url(source: &proxy::TrafficRecord) -> String {
    let r = &source.request;
    if !r.uri.starts_with('/') {
        if r.method.eq_ignore_ascii_case("WS") {
            if let Some(rest) = r.uri.strip_prefix("ws://") {
                return format!("http://{rest}");
            }
            if let Some(rest) = r.uri.strip_prefix("wss://") {
                return format!("https://{rest}");
            }
        }
        return r.uri.clone();
    }
    let scheme = r
        .scheme
        .as_deref()
        .unwrap_or(if source.metadata.tls_enabled {
            "https"
        } else {
            "http"
        });
    let host = r.host.as_deref().unwrap_or_default();
    let mut url = format!("{scheme}://{host}{}", r.uri);
    if !r.uri.contains('?')
        && let Some(query) = &r.query
    {
        url.push('?');
        url.push_str(query);
    }
    url
}

fn credential(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().replace('_', "-").as_str(),
        "authorization"
            | "proxy-authorization"
            | "cookie"
            | "set-cookie"
            | "api-key"
            | "apikey"
            | "x-api-key"
            | "x-auth-token"
            | "x-access-token"
            | "x-csrf-token"
            | "x-xsrf-token"
            | "token"
            | "access-token"
            | "refresh-token"
            | "id-token"
            | "password"
            | "client-secret"
            | "signature"
            | "x-amz-signature"
            | "x-amz-security-token"
    )
}

/// Derive a value-free identity from a prepared or recorded HTTP request.
/// Resolve implicit ports and retain brackets on IPv6 literals.
pub fn replay_identity(request: &proxy::RequestRecord) -> Option<(String, bool)> {
    let url = target(&request.uri, true).ok()?;
    let address = format!(
        "{}://{}:{}",
        url.scheme(),
        url.host_str()?,
        url.port_or_known_default()?
    );
    let sensitive = request.headers.keys().any(|k| credential(k))
        || url.query_pairs().any(|(key, _)| credential(&key));
    Some((address, sensitive))
}

fn target(raw: &str, sensitive: bool) -> anyhow::Result<reqwest::Url> {
    let Some((scheme, rest)) = raw.split_once("://") else {
        anyhow::bail!("Expected an absolute URL");
    };
    if rest.starts_with(['/', '?', '#'])
        || rest
            .split(['/', '?', '#'])
            .next()
            .is_some_and(|host| host.contains('@'))
        || raw.contains(['\\', '#'])
        || raw.chars().any(|c| c.is_control() || c.is_whitespace())
    {
        anyhow::bail!("Invalid replay URL");
    }
    let mut url = reqwest::Url::parse(raw)?;
    if !matches!(scheme.to_ascii_lowercase().as_str(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port() == Some(0)
    {
        anyhow::bail!("Expected HTTP(S) URL without user information");
    }
    if !sensitive && url.query_pairs().any(|(key, _)| credential(&key)) {
        // Identify encoded names using the URL parser, retain the original
        // encoding and order of unrelated query pairs.
        let mut decoded = url.query_pairs();
        let retained = url
            .query()
            .unwrap_or_default()
            .split('&')
            .filter(|part| {
                part.is_empty() || decoded.next().is_some_and(|(key, _)| !credential(&key))
            })
            .collect::<Vec<_>>();
        url.set_query(
            (!retained.is_empty())
                .then(|| retained.join("&"))
                .as_deref(),
        );
    }
    Ok(url)
}

/// Field checks used to focus the failing control before a full replay preview.
pub fn valid_replay_method(method: &str) -> bool {
    method.parse::<reqwest::Method>().is_ok()
}

pub fn valid_replay_url(url: &str) -> bool {
    target(url, true).is_ok()
}

pub fn valid_replay_header(key: &str, value: &str) -> bool {
    reqwest::header::HeaderName::from_bytes(key.as_bytes()).is_ok()
        && reqwest::header::HeaderValue::from_str(value).is_ok()
}

/// Validate a replay without opening a socket. The cURL action uses this
/// projection too, so it cannot silently drift from the default exclusions.
pub fn replay_preview(
    source: &proxy::TrafficRecord,
    input: ReplayRequestInput,
    max_body_size: usize,
) -> Result<proxy::RequestRecord, &'static str> {
    prepare_replay(source, input, max_body_size)
        .map(|prepared| prepared.request)
        .map_err(|_| "Invalid replay request")
}

/// Check the captured request, never the edited transport headers. Legacy
/// sessions can only tell us that a complete body cannot be established.
pub fn replay_body_incomplete(request: &proxy::RequestRecord) -> bool {
    request.body_omitted() || request.body.as_ref().is_some_and(|body| body.truncated)
}

fn recorded_bytes(request: &proxy::RequestRecord) -> anyhow::Result<std::borrow::Cow<'_, [u8]>> {
    use std::borrow::Cow;
    Ok(match request.body.as_ref().map(|body| &body.content) {
        Some(proxy::BodyContent::Text(text)) => Cow::Borrowed(text.as_bytes()),
        Some(proxy::BodyContent::Binary(bytes)) => Cow::Borrowed(bytes),
        Some(proxy::BodyContent::Base64(data)) => {
            Cow::Owned(base64::engine::general_purpose::STANDARD.decode(data)?)
        }
        Some(proxy::BodyContent::Empty) | None => Cow::Borrowed(&[]),
    })
}

fn replay_body(
    request: &proxy::RequestRecord,
    replacement: Option<ReplayBodyInput>,
) -> anyhow::Result<Vec<u8>> {
    let incomplete = replay_body_incomplete(request);
    let bytes = match replacement {
        Some(ReplayBodyInput::Text { data }) => data.into_bytes(),
        Some(ReplayBodyInput::Base64 { data }) => {
            base64::engine::general_purpose::STANDARD.decode(data)?
        }
        None if incomplete => anyhow::bail!("Incomplete captured request body"),
        None => return Ok(recorded_bytes(request)?.into_owned()),
    };
    // An editor can submit an untouched empty field or re-encode a captured
    // prefix. Neither is a replacement, even if the method or headers changed.
    if incomplete && (bytes.is_empty() || bytes.as_slice() == recorded_bytes(request)?.as_ref()) {
        anyhow::bail!("Replace the incomplete request body");
    }
    Ok(bytes)
}

fn prepare_replay(
    source: &proxy::TrafficRecord,
    input: ReplayRequestInput,
    max_body_size: usize,
) -> anyhow::Result<PreparedReplay> {
    let original = &source.request;
    let url = target(
        &input.url.unwrap_or_else(|| replay_url(source)),
        input.include_sensitive_headers,
    )?;
    let raw_method = input.method.as_deref().unwrap_or(&original.method);
    // A captured WebSocket upgrade uses the pseudo-method "WS"; replay it as
    // GET (the dialog defaults to GET) since HTTP replay cannot open a socket.
    let method = if raw_method.eq_ignore_ascii_case("WS") {
        reqwest::Method::GET
    } else {
        raw_method.parse::<reqwest::Method>()?
    };
    let source_headers = match input.headers {
        Some(overrides) => overrides
            .into_iter()
            .map(|(k, v)| (k, v.into_values()))
            .collect(),
        None => original.headers.clone(),
    };
    // Connection can nominate additional hop-by-hop fields.
    let connection_fields: std::collections::HashSet<_> = source_headers
        .iter()
        .filter(|(key, _)| key.eq_ignore_ascii_case("connection"))
        .flat_map(|(_, values)| values)
        .flat_map(|value| value.split(','))
        .map(|key| key.trim().to_ascii_lowercase())
        .collect();
    let mut headers = reqwest::header::HeaderMap::new();
    for (name, values) in source_headers {
        let name = reqwest::header::HeaderName::from_bytes(name.as_bytes())?;
        let skip = matches!(
            name.as_str(),
            "content-length"
                | "transfer-encoding"
                | "host"
                | "connection"
                | "proxy-connection"
                | "keep-alive"
                | "upgrade"
                | "te"
                | "trailer"
                | "sec-websocket-key"
                | "sec-websocket-version"
                | "sec-websocket-extensions"
                | "sec-websocket-protocol"
        ) || connection_fields.contains(name.as_str())
            || (!input.include_sensitive_headers && credential(name.as_str()));
        for value in values {
            let value = reqwest::header::HeaderValue::from_str(&value)?;
            if !skip {
                headers.try_append(name.clone(), value)?;
            }
        }
    }
    let body = replay_body(original, input.body)?;
    if body.len() > max_body_size {
        anyhow::bail!(
            "Replay body exceeds the configured {} byte limit",
            max_body_size
        );
    }
    let header_values = headers.iter().fold(
        std::collections::HashMap::<String, Vec<String>>::new(),
        |mut values, (name, value)| {
            if let Ok(value) = std::str::from_utf8(value.as_bytes()) {
                values
                    .entry(name.as_str().to_string())
                    .or_default()
                    .push(value.to_string());
            }
            values
        },
    );
    let content_type = headers
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let request = proxy::RequestRecord {
        method: method.to_string(),
        uri: url.to_string(),
        scheme: Some(url.scheme().to_string()),
        host: url.host_str().map(str::to_string),
        path: url.path().to_string(),
        query: url.query().map(str::to_string),
        headers: header_values,
        body: (!body.is_empty())
            .then(|| proxy::BodyRecord::from_bytes(&body, max_body_size, content_type.as_deref())),
        content_type,
        content_length: (!body.is_empty()).then_some(body.len() as u64),
    };
    Ok(PreparedReplay {
        source_id: input.source_id,
        method,
        url,
        headers,
        body,
        request,
    })
}

#[derive(Debug)]
pub struct ProxyStartError {
    pub message: String,
    pub listener: Option<ListenerFailure>,
}

#[derive(Debug)]
pub struct ListenerFailure {
    pub address: std::net::SocketAddr,
    pub kind: std::io::ErrorKind,
    pub reason: String,
}

pub async fn start_proxy(state: &AppState) -> Result<(), ProxyStartError> {
    info!(target: "qianlier_ipc", command = "start_proxy", "ipc.command.start");
    // The system-proxy switch is an independent, explicit control: starting
    // the proxy never rewrites macOS network settings. Users opt in through
    // `enable_system_proxy`, which validates that this listener is reachable.
    // The HTTP proxy and packet Capture are mutually exclusive agents. Bind
    // this command to Proxy regardless of any stale persisted mode so starting
    // the proxy never accidentally launches the Capture agent.
    let mut service = state.service.lock().await;
    let settings =
        super::settings::bind_mode(state, &mut service, crate::settings::NetworkMode::Proxy)
            .await
            .map_err(|message| ProxyStartError {
                message,
                listener: None,
            })?;
    service.connect(&settings).await.map_err(|e| {
        warn!(
            target: "qianlier_ipc",
            command = "start_proxy",
            error = %e,
            "ipc.command.failed"
        );
        let listener = match e.downcast_ref::<::proxy::ProxyError>() {
            Some(::proxy::ProxyError::Listen { addr, source }) => Some(ListenerFailure {
                address: *addr,
                kind: source.kind(),
                reason: source.to_string(),
            }),
            _ => None,
        };
        ProxyStartError {
            message: e.to_string(),
            listener,
        }
    })
}

pub async fn stop_proxy(state: &AppState) -> Result<(), String> {
    info!(target: "qianlier_ipc", command = "stop_proxy", "ipc.command.start");
    // Serialize with enable and shutdown. Keep the listener alive if we cannot
    // safely detach the OS from it. Capture shares this stop command.
    let mut service = state.service.lock().await;
    if service.mode() == crate::settings::NetworkMode::Proxy {
        super::system_proxy::disable_system_proxy(state).await?;
    }
    service.disconnect().await;
    Ok(())
}

pub async fn get_proxy_status(state: &AppState) -> Result<String, String> {
    debug!(target: "qianlier_ipc", command = "get_proxy_status", "ipc.command.start");
    let service = state.service.lock().await;
    Ok(format!("{:?}", service.status()))
}

pub async fn breakpoint_respond(
    state: &AppState,
    id: String,
    decision: ::proxy::breakpoint::BreakpointDecision,
) -> Result<(), String> {
    info!(
        target: "qianlier_ipc",
        command = "breakpoint_respond",
        hit_id = %id,
        "ipc.command.start"
    );
    if let ::proxy::breakpoint::BreakpointDecision::Script { script } = &decision
        && !state.settings.lock().await.request_scripts.contains(script)
    {
        return Err("Script changed. Select the saved version again.".into());
    }
    let service = state.service.lock().await;
    service.respond_breakpoint(&id, decision).map_err(|error| {
        warn!(
            target: "qianlier_ipc",
            command = "breakpoint_respond",
            hit_id = %id,
            %error,
            "ipc.command.failed"
        );
        error.to_string()
    })
}

pub async fn copy_cert_to_downloads(_state: &AppState) -> Result<String, String> {
    info!(target: "qianlier_ipc", command = "copy_cert_to_downloads", "ipc.command.start");
    // Generate on first use so the export never fails with a raw missing-file
    // error; path resolution stays in `proxy::ca` (the single source).
    let ca =
        proxy::ca::RootCa::load_or_create(proxy::ca::CaAlgorithm::EcdsaP256).map_err(|error| {
            warn!(
                target: "qianlier_ipc",
                command = "copy_cert_to_downloads",
                error = %error,
                "ipc.command.failed"
            );
            format!("Failed to generate root CA: {error}")
        })?;
    let cert_path = ca.cert_path();
    let downloads = dirs::home_dir()
        .unwrap_or_else(|| std::path::PathBuf::from("."))
        .join("Downloads")
        .join("qianlier-ca.pem");
    match std::fs::copy(&cert_path, &downloads) {
        Ok(_) => Ok(format!("CA certificate copied to {}", downloads.display())),
        Err(e) => {
            warn!(
                target: "qianlier_ipc",
                command = "copy_cert_to_downloads",
                source = %cert_path.display(),
                destination = %downloads.display(),
                error = %e,
                "ipc.command.failed"
            );
            Err(format!(
                "Failed to copy cert: {}. Source: {}",
                e,
                cert_path.display()
            ))
        }
    }
}

/// Safe to present without retaining the underlying URL, headers or transport error.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReplayFailure {
    SourceUnavailable,
    InvalidRequest,
    ClientSetup,
    Connection,
    NoResponse,
    IncompleteResponse,
    SourceChanged,
    Interrupted,
}

impl ReplayFailure {
    pub fn message(self) -> &'static str {
        match self {
            Self::SourceUnavailable => "The original session is unavailable. No request was sent.",
            Self::InvalidRequest => {
                "Request not sent. Check the method, URL, headers and body size."
            }
            Self::ClientSetup => "Request not sent. The replay client could not be initialized.",
            Self::Connection => {
                "Could not connect to the server. Check the address and connection."
            }
            Self::NoResponse => {
                "No response received. The server may have processed the request. Check the outcome before retrying."
            }
            Self::IncompleteResponse => {
                "The response was incomplete. Check the outcome before retrying."
            }
            Self::SourceChanged => {
                "A response arrived after the original session expired. Check the outcome before retrying."
            }
            Self::Interrupted => {
                "Replay interrupted. The outcome is unknown. Check before retrying."
            }
        }
    }
}

pub async fn replay_request(
    state: &AppState,
    input: ReplayRequestInput,
) -> Result<crate::model::traffic::TrafficRecord, String> {
    let generation = state.traffic_store.lock().await.generation();
    replay_in_generation(state, input, generation)
        .await
        .map_err(|failure| failure.message().to_owned())
}

/// The native editor freezes the dataset identity before credential confirmation.
pub async fn replay_in_generation(
    state: &AppState,
    input: ReplayRequestInput,
    generation: u64,
) -> Result<crate::model::traffic::TrafficRecord, ReplayFailure> {
    info!(
        target: "qianlier_ipc",
        command = "replay_request",
        has_method_override = input.method.is_some(),
        has_url_override = input.url.is_some(),
        has_body_override = input.body.is_some(),
        include_sensitive_headers = input.include_sensitive_headers,
        "ipc.command.start"
    );
    let source = input.source_id.clone();
    let record = {
        let store = state.traffic_store.lock().await;
        if store.generation() != generation {
            return Err(ReplayFailure::SourceUnavailable);
        }
        store.get_by_id(&source)
    }
    .ok_or_else(|| {
        warn!(
            target: "qianlier_ipc",
            command = "replay_request",
            "ipc.replay.record_not_found"
        );
        ReplayFailure::SourceUnavailable
    })?;
    let proxy_record = record.as_proxy().ok_or_else(|| {
        warn!(
            target: "qianlier_ipc",
            command = "replay_request",
            "ipc.replay.not_a_proxy_record"
        );
        ReplayFailure::SourceUnavailable
    })?;
    // Replaying a replay child always re-anchors the new child to the root
    // request (mirrors the prototype's replayBase() normalization).
    let input = match proxy_record.metadata.replay_of.as_ref() {
        Some(root_id) if root_id != &input.source_id => ReplayRequestInput {
            source_id: root_id.clone(),
            ..input
        },
        _ => input,
    };
    let max_body_size = state.settings.lock().await.max_body_capture_size;
    let prepared = prepare_replay(proxy_record, input, max_body_size).map_err(|_| {
        warn!(
            target: "qianlier_ipc",
            command = "replay_request",
            "ipc.replay.prepare_failed"
        );
        ReplayFailure::InvalidRequest
    })?;

    drop(record);

    // Keep replay diagnostics independent of request data. Even a transport
    // error can include the full URL, and imported record IDs are untrusted.
    // Do not forward custom credentials or request bodies to a redirect target.
    let builder = reqwest::Client::builder().redirect_policy(reqwest::redirect::Policy::none());
    #[cfg(any(test, feature = "test-support"))]
    let builder = builder.no_proxy();
    let client = builder.build().map_err(|_| ReplayFailure::ClientSetup)?;
    let conditional = prepared.headers.contains_key("if-none-match")
        || prepared.headers.contains_key("if-modified-since");
    let request_builder = client
        .request(prepared.method, prepared.url.clone())
        .headers(prepared.headers)
        .body(prepared.body);

    let start_time = time::Timestamp::now().as_milliseconds() as u64;
    let start = std::time::Instant::now();
    let mut response = request_builder.send().await.map_err(|error| {
        warn!(
            target: "qianlier_ipc",
            command = "replay_request",
            "ipc.replay.upstream_failed"
        );
        // send() also waits for response headers. A disconnect or timeout
        // here does not tell us whether the server processed the request.
        if error.is_builder() {
            ReplayFailure::InvalidRequest
        } else if error.is_connect() {
            ReplayFailure::Connection
        } else {
            ReplayFailure::NoResponse
        }
    })?;

    let header_us = start.elapsed().as_micros() as u64;
    let mut network = proxy::timing::NetworkTiming::default();
    network.conditional = conditional;
    network.revalidated = conditional && response.status() == 304;
    network.headers = Some(proxy::timing::Span {
        start: 0,
        end: header_us,
    });
    network.host = prepared
        .url
        .host_str()
        .map(|h| h.trim_matches(['[', ']']).to_owned());
    network.https = prepared.url.scheme() == "https";
    network.peer = response.remote_addr().map(|a| a.ip());
    network.server = proxy::timing::server_metrics(response.headers());
    let mut captured = proxy::ResponseRecord::from_parts(response.status(), response.headers());
    let status = captured.status_code;
    let http_version = format!("{:?}", response.version());
    // Keep draining to EOF for timing and byte counts, even after the prefix is full.
    let mut prefix = Vec::new();
    let mut size = 0usize;
    while let Some(chunk) = response.chunk().await.map_err(|_| {
        warn!(
            target: "qianlier_ipc",
            command = "replay_request",
            "ipc.replay.read_body_failed"
        );
        ReplayFailure::IncompleteResponse
    })? {
        size = size
            .checked_add(chunk.len())
            .ok_or(ReplayFailure::IncompleteResponse)?;
        let keep = chunk.len().min(max_body_size - prefix.len());
        prefix.extend_from_slice(&chunk[..keep]);
    }
    network.total = start.elapsed().as_micros() as u64;
    network.upstream = Some(http_version.clone());
    // The replay client can decode content. Its byte count describes the
    // delivered body only and does not enter proxy wire-volume aggregates.
    if size > 0 {
        network.download = Some(proxy::timing::Span {
            start: header_us,
            end: network.total,
        });
    }
    let duration_ms = network.total / 1000;
    let mut body =
        proxy::BodyRecord::from_bytes(&prefix, max_body_size, captured.content_type.as_deref());
    body.size = size;
    body.truncated = size > prefix.len();
    drop(prefix);
    captured.set_body(body);
    captured.content_length = Some(size as u64);

    let new_record = proxy::TrafficRecord {
        id: uuid::Uuid::new_v4().to_string(),
        request: prepared.request,
        response: Some(captured),
        timing: proxy::TimingRecord {
            network: Some(Box::new(network)),
            start_time,
            dns_end: None,
            connect_end: None,
            tls_end: None,
            request_time: None,
            ttfb: None,
            response_time: Some(start_time.saturating_add(header_us / 1000)),
            end_time: Some(start_time.saturating_add(duration_ms)),
            total_duration_ms: Some(duration_ms),
        },
        metadata: proxy::MetadataRecord {
            source: proxy::TrafficSource::Proxy,
            client_addr: "replay".to_string(),
            server_addr: prepared.url.host_str().unwrap_or_default().to_string(),
            tls_enabled: prepared.url.scheme() == "https",
            tls_version: None,
            cipher_suite: None,
            http_version,
            tags: vec![
                "replay".to_string(),
                format!("replay-source:{}", prepared.source_id),
            ],
            notes: Some(format!("Replayed from record {}", prepared.source_id)),
            device_id: None,
            device_name: None,
            connection_id: None,
            tunnel_type: None,
            inspection_mode: None,
            replay_of: Some(prepared.source_id.clone()),
            source_app: None,
        },
        ws_frame: None,
        ws_frames: Vec::new(),
    };

    let traffic_record = crate::model::traffic::TrafficRecord::Proxy(Box::new(new_record));

    // Publish only to the originating dataset. The desktop signals a revision.
    {
        let mut store = state.traffic_store.lock().await;
        if generation != store.generation() || !store.contains_proxy(&source) {
            return Err(ReplayFailure::SourceChanged);
        }
        store.add_traffic_record(traffic_record.clone());
    }

    info!(
        target: "qianlier_ipc",
        command = "replay_request",
        status = status,
        response_bytes = size,
        duration_ms = duration_ms,
        "ipc.replay.complete"
    );

    Ok(traffic_record)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replay_identity_shows_effective_port_without_request_values() {
        let mut r = source_record().request;
        r.uri = "https://[::1]/private?signature=private".into();
        r.headers.clear();
        assert_eq!(
            replay_identity(&r),
            Some(("https://[::1]:443".into(), true))
        );
        r.uri = "http://localhost:8123/private?lang=zh".into();
        assert_eq!(
            replay_identity(&r),
            Some(("http://localhost:8123".into(), false))
        );
        r.headers
            .insert("Authorization".into(), vec!["private".into()]);
        assert_eq!(
            replay_identity(&r),
            Some(("http://localhost:8123".into(), true))
        );
        r.uri = "https://user:private@localhost/".into();
        assert_eq!(replay_identity(&r), None);
    }

    fn source_record() -> proxy::TrafficRecord {
        let mut record = proxy::mock::create_mock_traffic_records().remove(0);
        record.request.headers.insert(
            "authorization".to_string(),
            vec!["Bearer secret".to_string()],
        );
        record
            .request
            .headers
            .insert("content-length".to_string(), vec!["0".to_string()]);
        record
    }

    #[test]
    fn replay_preserves_raw_query_order_empty_segments_and_encoded_keys() {
        let url = target(
            "http://localhost/a?a=1&&%74oken=x&flag&a=%2f+%20&k=&",
            false,
        )
        .unwrap();
        assert_eq!(url.query(), Some("a=1&&flag&a=%2f+%20&k=&"));
        assert!(!valid_replay_url("http://@localhost/a"));
    }

    #[tokio::test]
    async fn replay_generation_blocks_old_prompt_and_late_response() {
        use crate::model::traffic::TrafficRecord;
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let b = crate::Backend::start(
            crate::settings::DaoSettings {
                body_spill_enabled: false,
                ..Default::default()
            },
            false,
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut r = source_record();
        r.request.uri = format!("http://{}/", listener.local_addr().unwrap());
        let input = ReplayRequestInput {
            source_id: r.id.clone(),
            ..Default::default()
        };
        let source = TrafficRecord::Proxy(Box::new(r));
        let store = &b.state.traffic_store;
        let old = store.lock().await.generation();
        store.lock().await.clear().expect("clear test dataset");
        store.lock().await.add_traffic_record(source.clone());
        assert_eq!(
            replay_in_generation(&b.state, input.clone(), old)
                .await
                .unwrap_err(),
            ReplayFailure::SourceUnavailable
        );
        let current = store.lock().await.generation();
        let server = async {
            let (mut socket, peer) = listener.accept().await.unwrap();
            assert!(peer.ip().is_loopback());
            let mut buf = [0; 1024];
            assert!(socket.read(&mut buf).await.unwrap() > 0);
            let mut lock = store.lock().await;
            lock.clear().expect("clear test dataset");
            lock.add_traffic_record(source);
            drop(lock);
            socket
                .write_all(b"HTTP/1.1 201 Created\r\nContent-Length: 0\r\n\r\n")
                .await
                .unwrap();
        };
        let (result, ()) = tokio::join!(replay_in_generation(&b.state, input, current), server);
        assert_eq!(result.unwrap_err(), ReplayFailure::SourceChanged);
        assert_eq!(store.lock().await.len(), 1);
    }

    #[test]
    fn replay_defaults_strip_sensitive_and_transport_owned_headers() {
        let source = source_record();
        let prepared = prepare_replay(
            &source,
            ReplayRequestInput {
                source_id: source.id.clone(),
                method: None,
                url: None,
                headers: None,
                body: None,
                include_sensitive_headers: false,
            },
            1024 * 1024,
        )
        .expect("prepare replay");

        assert!(
            !prepared
                .headers
                .contains_key(reqwest::header::AUTHORIZATION)
        );
        assert!(
            !prepared
                .headers
                .contains_key(reqwest::header::CONTENT_LENGTH)
        );
        assert_eq!(prepared.source_id, source.id);
    }

    #[test]
    fn replay_accepts_single_string_header_overrides_from_dialog() {
        // The replay dialog form posts `{name: "value"}` (string, not array).
        let source = source_record();
        let prepared = prepare_replay(
            &source,
            ReplayRequestInput {
                source_id: source.id.clone(),
                method: None,
                url: None,
                headers: Some(std::collections::HashMap::from([(
                    "x-form".to_string(),
                    ReplayHeaderValue::Single("one".to_string()),
                )])),
                body: None,
                include_sensitive_headers: false,
            },
            1024 * 1024,
        )
        .expect("prepare replay with string headers");

        assert_eq!(
            prepared
                .headers
                .get("x-form")
                .and_then(|value| value.to_str().ok()),
            Some("one")
        );
        // String overrides replace the whole original header set.
        assert!(prepared.headers.get("authorization").is_none());
    }

    #[test]
    fn replay_overrides_method_url_headers_and_body() {
        let source = source_record();
        let prepared = prepare_replay(
            &source,
            ReplayRequestInput {
                source_id: source.id.clone(),
                method: Some("PATCH".to_string()),
                url: Some("https://example.test/edited?q=1".to_string()),
                headers: Some(std::collections::HashMap::from([(
                    "x-test".to_string(),
                    ReplayHeaderValue::Single("yes".to_string()),
                )])),
                body: Some(ReplayBodyInput::Text {
                    data: "changed".to_string(),
                }),
                include_sensitive_headers: false,
            },
            1024,
        )
        .expect("prepare edited replay");

        assert_eq!(prepared.method, reqwest::Method::PATCH);
        assert_eq!(prepared.url.as_str(), "https://example.test/edited?q=1");
        assert_eq!(prepared.body, b"changed");
        assert_eq!(prepared.request.path, "/edited");
        assert_eq!(
            prepared
                .headers
                .get("x-test")
                .and_then(|value| value.to_str().ok()),
            Some("yes")
        );
    }

    #[test]
    fn replay_rejects_oversized_body() {
        let source = source_record();
        let result = prepare_replay(
            &source,
            ReplayRequestInput {
                source_id: source.id.clone(),
                method: None,
                url: None,
                headers: None,
                body: Some(ReplayBodyInput::Text {
                    data: "too large".to_string(),
                }),
                include_sensitive_headers: false,
            },
            4,
        );
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn edited_replay_reaches_the_server_with_overrides() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let address = listener.local_addr().expect("address");
        let server = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.expect("accept");
            let mut received = Vec::new();
            loop {
                let mut buffer = [0_u8; 1024];
                let count = socket.read(&mut buffer).await.expect("read");
                if count == 0 {
                    break;
                }
                received.extend_from_slice(&buffer[..count]);
                if received
                    .windows(4)
                    .position(|window| window == b"\r\n\r\n")
                    .is_some_and(|end| received.len() >= end + 4 + 7)
                {
                    break;
                }
            }
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok")
                .await
                .expect("write");
            String::from_utf8_lossy(&received).into_owned()
        });
        let source = source_record();
        let prepared = prepare_replay(
            &source,
            ReplayRequestInput {
                source_id: source.id.clone(),
                method: Some("PATCH".to_string()),
                url: Some(format!("http://{address}/edited")),
                headers: Some(std::collections::HashMap::from([(
                    "x-replay".to_string(),
                    ReplayHeaderValue::Single("yes".to_string()),
                )])),
                body: Some(ReplayBodyInput::Text {
                    data: "changed".to_string(),
                }),
                include_sensitive_headers: false,
            },
            1024,
        )
        .expect("prepare");

        let response = reqwest::Client::builder()
            .no_proxy()
            .redirect_policy(reqwest::redirect::Policy::none())
            .build()
            .unwrap()
            .request(prepared.method, prepared.url)
            .headers(prepared.headers)
            .body(prepared.body)
            .send()
            .await
            .expect("send");
        let received = server.await.expect("server");

        assert_eq!(response.status(), reqwest::StatusCode::OK);
        assert!(received.starts_with("PATCH /edited HTTP/1.1"));
        assert!(received.to_ascii_lowercase().contains("x-replay: yes"));
        assert!(received.ends_with("changed"));
    }
    #[tokio::test]
    async fn replay_failures_keep_request_data_out_of_logs_and_errors() {
        use std::sync::{Arc, Mutex};
        #[derive(Clone, Default)]
        struct Logs(Arc<Mutex<Vec<u8>>>);
        impl std::io::Write for Logs {
            fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
                self.0.lock().unwrap().write(buf)
            }
            fn flush(&mut self) -> std::io::Result<()> {
                Ok(())
            }
        }
        let logs = Logs::default();
        let writer = logs.clone();
        let subscriber = tracing_subscriber::fmt()
            .with_writer(move || writer.clone())
            .with_ansi(false)
            .with_max_level(tracing::Level::INFO)
            .finish();
        let _guard = tracing::subscriber::set_default(subscriber);
        let owner = crate::Backend::start(
            crate::settings::DaoSettings {
                body_spill_enabled: false,
                ..Default::default()
            },
            false,
        );
        assert_eq!(owner.gateway.state().as_str(), "idle");
        let mut source = source_record();
        source.id = "invalid-marker-source".into();
        owner.state.traffic_store.lock().await.add_traffic_record(
            crate::model::traffic::TrafficRecord::Proxy(Box::new(source.clone())),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let server = tokio::spawn(async move {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            for truncated in [false, true] {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut buf = [0; 4096];
                let mut read = 0;
                while !buf[..read].ends_with(b"invalid-marker-body") {
                    let n = stream.read(&mut buf[read..]).await.unwrap();
                    assert!(n > 0);
                    read += n;
                }
                if truncated {
                    stream
                        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 9\r\n\r\nx")
                        .await
                        .unwrap();
                }
            }
        });
        let mut input = ReplayRequestInput {
            source_id: source.id,
            url: Some(format!(
                "http://{address}/invalid-marker-path?token=invalid-marker-query"
            )),
            method: Some("POST".into()),
            headers: Some(std::collections::HashMap::from([(
                "Authorization".into(),
                ReplayHeaderValue::Single("Bearer invalid-marker-header".into()),
            )])),
            body: Some(ReplayBodyInput::Text {
                data: "invalid-marker-body".into(),
            }),
            include_sensitive_headers: true,
        };
        let mut errors = Vec::new();
        for _ in 0..2 {
            errors.push(
                replay_request(&owner.state, input.clone())
                    .await
                    .unwrap_err(),
            );
        }
        server.await.unwrap();
        // Reserve a loopback port without listening so no other service can receive it.
        let reserved = tokio::net::TcpSocket::new_v4().unwrap();
        reserved.bind("127.0.0.1:0".parse().unwrap()).unwrap();
        input.url = Some(format!(
            "http://{}/invalid-marker",
            reserved.local_addr().unwrap()
        ));
        errors.push(
            replay_request(&owner.state, input.clone())
                .await
                .unwrap_err(),
        );
        input.method = Some("bad method".into());
        errors.push(replay_request(&owner.state, input).await.unwrap_err());
        assert_eq!(
            errors,
            [
                ReplayFailure::NoResponse.message(),
                ReplayFailure::IncompleteResponse.message(),
                ReplayFailure::Connection.message(),
                ReplayFailure::InvalidRequest.message(),
            ]
        );
        // Drive all rejected command cases under this one tracing subscriber.
        let rejected = assert_incomplete_uploads_rejected(&owner.state).await;
        let text = String::from_utf8(logs.0.lock().unwrap().clone()).unwrap();
        assert_eq!(
            text.matches("ipc.replay.prepare_failed").count(),
            1 + rejected
        );
        for event in ["upstream_failed", "read_body_failed", "prepare_failed"] {
            assert!(text.contains(event), "missing {event}");
        }
        assert!(!text.contains("invalid-marker-query"), "query in log");
        assert!(!text.contains("invalid-marker"), "request data in log");
        assert!(
            errors.iter().all(|error| !error.contains("invalid-marker")),
            "request data in returned error"
        );
    }

    fn missing_upload(chunked: bool, marked: bool) -> proxy::TrafficRecord {
        let mut record = source_record();
        let r = &mut record.request;
        r.uri = "http://127.0.0.1/echo".into();
        r.method = "POST".into();
        r.body = marked.then(|| proxy::BodyRecord {
            truncated: true,
            ..proxy::BodyRecord::empty()
        });
        r.headers.clear();
        r.content_length = (!chunked).then_some(16 * 1024 * 1024 + 4);
        if let Some(len) = r.content_length {
            r.headers
                .insert("Content-Length".into(), vec![len.to_string()]);
        } else {
            r.headers
                .insert("Transfer-Encoding".into(), vec!["chunked".into()]);
        }
        record
    }

    async fn assert_incomplete_uploads_rejected(state: &AppState) -> usize {
        use tokio::time::{Duration, timeout};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let mut rejected = 0;
        let mut prefix = missing_upload(false, false);
        prefix.request.body = Some(proxy::BodyRecord::new_text(
            "invalid-marker-prefix".into(),
            true,
        ));
        for (case, mut record) in [
            ("legacy-length", missing_upload(false, false)),
            ("legacy-chunked", missing_upload(true, false)),
            ("marked-length", missing_upload(false, true)),
            ("marked-chunked", missing_upload(true, true)),
            ("prefix", prefix),
        ] {
            record.request.uri = format!("http://{addr}/echo?q=invalid-marker");
            state.traffic_store.lock().await.add_traffic_record(
                crate::model::traffic::TrafficRecord::Proxy(Box::new(record.clone())),
            );
            let mut overrides = vec![
                None,
                Some(ReplayBodyInput::Text {
                    data: String::new(),
                }),
            ];
            if case == "prefix" {
                overrides.push(Some(ReplayBodyInput::Text {
                    data: "invalid-marker-prefix".into(),
                }));
            }
            for body in overrides {
                let input = ReplayRequestInput {
                    source_id: record.id.clone(),
                    body,
                    ..Default::default()
                };
                assert!(replay_preview(&record, input.clone(), 2 * 1024 * 1024).is_err());
                let result = timeout(Duration::from_secs(1), replay_request(state, input))
                    .await
                    .unwrap();
                assert!(result.is_err_and(|error| !error.contains("invalid-marker")));
                rejected += 1;
            }
            eprintln!("case={case} preview=blocked command=blocked");
        }
        assert!(
            timeout(Duration::from_millis(50), listener.accept())
                .await
                .is_err()
        );
        eprintln!("rejected={rejected} upstream_connections=0");
        rejected
    }

    #[test]
    fn missing_upload_requires_new_bytes_even_with_edited_headers() {
        for mut record in [
            missing_upload(false, false),
            missing_upload(true, false),
            missing_upload(false, true),
            missing_upload(true, true),
        ] {
            let edit = |body| ReplayRequestInput {
                headers: Some(Default::default()),
                method: Some("PUT".into()),
                body: Some(body),
                ..Default::default()
            };
            for empty in [
                ReplayBodyInput::Text {
                    data: String::new(),
                },
                ReplayBodyInput::Base64 {
                    data: String::new(),
                },
            ] {
                assert!(replay_preview(&record, edit(empty), 1024).is_err());
            }
            let full = edit(ReplayBodyInput::Text {
                data: "new bytes".into(),
            });
            assert_eq!(
                prepare_replay(&record, full.clone(), 1024).unwrap().body,
                b"new bytes"
            );
            record.request.body = Some(proxy::BodyRecord::new_text("prefix".into(), true));
            let same = edit(ReplayBodyInput::Base64 {
                data: base64::engine::general_purpose::STANDARD.encode("prefix"),
            });
            assert!(replay_preview(&record, same, 1024).is_err());
            assert!(replay_preview(&record, full, 1024).is_ok());
        }
    }

    #[test]
    fn known_empty_uploads_can_replay() {
        let mut record = missing_upload(false, false);
        record.request.content_length = Some(0);
        record
            .request
            .headers
            .insert("Content-Length".into(), vec!["0".into()]);
        assert!(
            prepare_replay(&record, ReplayRequestInput::default(), 1024)
                .unwrap()
                .body
                .is_empty()
        );
        let mut record = missing_upload(true, false);
        record.request.body = Some(proxy::BodyRecord::empty());
        assert!(
            prepare_replay(&record, ReplayRequestInput::default(), 1024)
                .unwrap()
                .body
                .is_empty()
        );
    }
}
