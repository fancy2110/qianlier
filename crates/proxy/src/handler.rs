use crate::ProxyPolicyConfig;
use crate::body::{RequestBody, ResponseBody};
use crate::breakpoint::{
    BreakpointCoordinator, BreakpointDecision, BreakpointEngine, BreakpointHit, BreakpointMessage,
    BreakpointPhase,
};
use crate::ca::CertCache;
use crate::config::ProxyConfig;
use crate::constants::RESPONSE_HEADER_SERVER;
use crate::dns_spoof::DnsSpoofEngine;
use crate::error::{ProxyError, ProxyResult};
use crate::forwarder::{ForwardRequest, HttpsForwarder};
use crate::map::MapEngine;
use crate::no_cache::apply_no_caching;
use crate::record::{
    BodyRecord, RequestRecord, ResponseRecord, TrafficRecord, current_timestamp_millis,
};
use crate::rewrite::RewriteEngine;
use crate::source_app::SourceApp;
use crate::throttle::ThrottleEngine;
use bytes::Bytes;
use http::{Request, Response, StatusCode, Uri};
use http_body_util::BodyExt;
use hyper::body::{Body as _, Incoming};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::mpsc;
use tracing::{debug, error, info, warn};

use crate::tunnel;

enum ForwardBody {
    Buffered(Vec<u8>),
    Streaming(crate::body::BoxBody),
}

pub struct HttpMessageHandler {
    config: Arc<ProxyConfig>,
    forwarder: Arc<HttpsForwarder>,
    traffic_sender: mpsc::UnboundedSender<TrafficRecord>,
    notice_sender: Option<mpsc::UnboundedSender<crate::notice::ProxyNotice>>,
    cert_cache: Option<Arc<CertCache>>,
    mitm_policy: crate::mitm_policy::SharedMitmPolicy,
    breakpoint_engine: Arc<std::sync::Mutex<BreakpointEngine>>,
    breakpoint_coordinator: Arc<BreakpointCoordinator>,
    rewrite_engine: Arc<std::sync::Mutex<RewriteEngine>>,
    throttle_engine: Arc<std::sync::Mutex<ThrottleEngine>>,
    dns_engine: Arc<std::sync::Mutex<DnsSpoofEngine>>,
    map_engine: Arc<std::sync::Mutex<MapEngine>>,
    no_cache_enabled: bool,
}

impl HttpMessageHandler {
    pub fn new(
        config: Arc<ProxyConfig>,
        forwarder: Arc<HttpsForwarder>,
        traffic_sender: mpsc::UnboundedSender<TrafficRecord>,
    ) -> Self {
        Self {
            config,
            forwarder,
            traffic_sender,
            notice_sender: None,
            cert_cache: None,
            mitm_policy: crate::mitm_policy::SharedMitmPolicy::new(false, Vec::new()),
            breakpoint_engine: Arc::new(std::sync::Mutex::new(BreakpointEngine::new())),
            breakpoint_coordinator: Arc::new(BreakpointCoordinator::new(
                std::time::Duration::from_secs(60),
            )),
            rewrite_engine: Arc::new(std::sync::Mutex::new(RewriteEngine::new())),
            throttle_engine: Arc::new(std::sync::Mutex::new(ThrottleEngine::new())),
            dns_engine: Arc::new(std::sync::Mutex::new(DnsSpoofEngine::load())),
            map_engine: Arc::new(std::sync::Mutex::new(MapEngine::new())),
            no_cache_enabled: false,
        }
    }

    pub fn with_cert_cache(mut self, cert_cache: Arc<CertCache>) -> Self {
        self.cert_cache = Some(cert_cache);
        self
    }

    pub fn with_mitm_policy(mut self, policy: crate::mitm_policy::SharedMitmPolicy) -> Self {
        self.mitm_policy = policy;
        self
    }

    /// Emit an out-of-band operational notice (e.g. MITM trust guidance) to the
    /// host. Silently drops when no notice channel was configured.
    pub fn notify(&self, notice: crate::notice::ProxyNotice) {
        if let Some(sender) = &self.notice_sender {
            if sender.send(notice).is_err() {
                debug!("Proxy notice channel closed; dropping notice");
            }
        }
    }

    pub fn configure_throttle(&self, enabled: bool, profile_name: &str) {
        let mut engine = self.throttle_engine.lock().unwrap();
        engine.set_enabled(enabled);
        if let Some(preset) = crate::throttle::PRESET_PROFILES
            .iter()
            .find(|p| p.name == profile_name)
        {
            engine.set_preset(preset);
        }
    }

    pub fn set_no_cache(&mut self, enabled: bool) {
        self.no_cache_enabled = enabled;
    }

    /// Inject a shared breakpoint respond channel (called from ProxyServer::start).
    pub fn set_breakpoint_coordinator(&mut self, coordinator: Arc<BreakpointCoordinator>) {
        self.breakpoint_coordinator = coordinator;
    }

    pub async fn handle_request(
        &self,
        req: Request<Incoming>,
        client_addr: SocketAddr,
        server_addr: SocketAddr,
        tls_enabled: bool,
        source_app: Option<SourceApp>,
    ) -> ProxyResult<Response<ResponseBody>> {
        debug!(
            target: "qianlier_proxy",
            method = %req.method(),
            uri = %req.uri(),
            client = %client_addr,
            server = %server_addr,
            tls_enabled = tls_enabled,
            "proxy.request.received"
        );
        if req.method() == http::Method::CONNECT {
            return self
                .handle_connect(req, client_addr, server_addr, source_app)
                .await;
        }
        self.handle_http_request(req, client_addr, server_addr, tls_enabled, source_app)
            .await
    }

    pub(crate) async fn handle_decrypted_request(
        &self,
        req: Request<Incoming>,
        client_addr: SocketAddr,
        server_addr: SocketAddr,
        source_app: Option<SourceApp>,
    ) -> ProxyResult<Response<ResponseBody>> {
        self.handle_http_request(req, client_addr, server_addr, true, source_app)
            .await
    }

    async fn handle_http_request(
        &self,
        req: Request<Incoming>,
        client_addr: SocketAddr,
        server_addr: SocketAddr,
        tls_enabled: bool,
        source_app: Option<SourceApp>,
    ) -> ProxyResult<Response<ResponseBody>> {
        // Requests addressed to the listener itself (a device browsing the
        // Mac's proxy port during manual setup) must never be forwarded back
        // into the proxy. Serve the local landing page / root-CA download
        // instead, and keep them out of the captured session list.
        if let Some(response) = self.local_listener_response(&req, server_addr, tls_enabled) {
            return Ok(response);
        }

        let mut request_record = RequestRecord::from_request(&req);
        // Include short-circuited and uninspected streams. A completed capture
        // below replaces this provisional marker, including an empty upload.
        if !req.body().is_end_stream() {
            request_record.omit_body();
        }
        let mut traffic_record = TrafficRecord::new(request_record, client_addr, server_addr);
        if let Some(app) = source_app {
            traffic_record.set_source_app(app);
        }
        let started_at = std::time::Instant::now();
        traffic_record.set_tls_info(tls_enabled, None);
        traffic_record.set_http_version(&req.version());

        let result = self
            .handle_request_inner(req, &mut traffic_record, tls_enabled)
            .await;

        match &result {
            Ok(response) => {
                let cl = response
                    .headers()
                    .get(http::header::CONTENT_LENGTH)
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.parse::<u64>().ok())
                    .unwrap_or(0);
                if traffic_record.response.is_none() {
                    let response_record = ResponseRecord::from_response(response);
                    traffic_record.set_response(response_record);
                }

                let upload = traffic_record.request.content_length.unwrap_or(0);
                crate::metrics::add_upload(upload);
                crate::metrics::add_download(cl);

                info!(
                    target: "qianlier_proxy",
                    record_id = %traffic_record.id,
                    method = %traffic_record.request.method,
                    uri = %traffic_record.request.uri,
                    status = traffic_record.response.as_ref().map(|r| r.status_code).unwrap_or(0),
                    tls_enabled = tls_enabled,
                    elapsed_ms = started_at.elapsed().as_millis(),
                    "proxy.request.complete"
                );
            }
            Err(e) => {
                error!(
                    target: "qianlier_proxy",
                    record_id = %traffic_record.id,
                    method = %traffic_record.request.method,
                    uri = %traffic_record.request.uri,
                    error = %e,
                    elapsed_ms = started_at.elapsed().as_millis(),
                    "proxy.request.failed"
                );
                traffic_record.add_tag("error".to_string());
            }
        }

        self.record_traffic(traffic_record);

        match result {
            Ok(response) => Ok(response),
            Err(e) => {
                let status = StatusCode::from(e);
                Ok(self.synthetic_error_response(status))
            }
        }
    }

    async fn handle_connect(
        &self,
        req: Request<Incoming>,
        client_addr: SocketAddr,
        server_addr: SocketAddr,
        source_app: Option<SourceApp>,
    ) -> ProxyResult<Response<ResponseBody>> {
        let authority = req
            .uri()
            .authority()
            .map(|authority| authority.to_string())
            .unwrap_or_default();

        // Decide per-host at runtime. MITM requires both a policy that selects
        // this host and an available cert cache; otherwise passthrough. A host
        // explicitly enabled from the UI must work even with the global switch
        // off, so the service always provisions a CA whenever the allow-list
        // is non-empty.
        let decrypt = self
            .cert_cache
            .as_ref()
            .map(|_| self.mitm_policy.should_decrypt(&authority))
            .unwrap_or(false);

        // A host selected for interception whose certificate we cannot sign
        // (e.g. an unusual name) must not break the request: pre-sign now so
        // a failure falls back to passthrough before the CONNECT is consumed.
        let cert_cache = if decrypt {
            let cache = self.cert_cache.clone();
            match cache {
                Some(cache) => {
                    let host = authority
                        .rfind(':')
                        .map(|index| &authority[..index])
                        .filter(|_| authority.matches(':').count() == 1)
                        .unwrap_or(&authority);
                    match cache.get_or_sign(host) {
                        Ok(_) => Some(cache),
                        Err(error) => {
                            warn!(
                                target: "qianlier_proxy",
                                authority = %authority,
                                error = %error,
                                "proxy.connect.cert_sign_failed_passthrough"
                            );
                            None
                        }
                    }
                }
                None => None,
            }
        } else {
            None
        };

        if let Some(cert_cache) = cert_cache {
            info!(
                target: "qianlier_proxy",
                authority = %authority,
                client = %client_addr,
                "proxy.connect.mitm.start"
            );
            match tunnel::handle_connect_tunnel(
                req,
                client_addr,
                server_addr,
                cert_cache,
                self.traffic_sender.clone(),
                Arc::new(self.clone_handler()),
                source_app,
            )
            .await
            {
                Ok(response) => {
                    debug!(
                        target: "qianlier_proxy",
                        authority = %authority,
                        status = %response.status(),
                        "proxy.connect.mitm.accepted"
                    );
                    let (parts, body) = response.into_parts();
                    let bytes = body
                        .collect()
                        .await
                        .map(|b| b.to_bytes())
                        .unwrap_or_default();
                    Ok(Response::from_parts(parts, ResponseBody::from_bytes(bytes)))
                }
                Err(e) => {
                    error!(
                        target: "qianlier_proxy",
                        authority = %authority,
                        error = %e,
                        "proxy.connect.mitm.failed"
                    );
                    Err(ProxyError::FailedToTlsHandshake(format!(
                        "CONNECT tunnel error: {}",
                        e
                    )))
                }
            }
        } else {
            self.run_passthrough(req, client_addr, server_addr, source_app)
                .await
        }
    }

    async fn run_passthrough(
        &self,
        req: Request<Incoming>,
        client_addr: SocketAddr,
        server_addr: SocketAddr,
        source_app: Option<SourceApp>,
    ) -> ProxyResult<Response<ResponseBody>> {
        let authority = req
            .uri()
            .authority()
            .map(|authority| authority.to_string())
            .unwrap_or_default();
        info!(
            target: "qianlier_proxy",
            authority = %authority,
            client = %client_addr,
            "proxy.connect.passthrough.start"
        );
        match tunnel::handle_connect_passthrough(
            req,
            client_addr,
            server_addr,
            self.traffic_sender.clone(),
            source_app,
        )
        .await
        {
            Ok(response) => {
                debug!(
                    target: "qianlier_proxy",
                    authority = %authority,
                    status = %response.status(),
                    "proxy.connect.passthrough.accepted"
                );
                let (parts, body) = response.into_parts();
                let bytes = body
                    .collect()
                    .await
                    .map(|b| b.to_bytes())
                    .unwrap_or_default();
                Ok(Response::from_parts(parts, ResponseBody::from_bytes(bytes)))
            }
            Err(e) => {
                error!(
                    target: "qianlier_proxy",
                    authority = %authority,
                    error = %e,
                    "proxy.connect.passthrough.failed"
                );
                Err(ProxyError::FailedToUpgrade(format!(
                    "CONNECT passthrough error: {}",
                    e
                )))
            }
        }
    }

    fn clone_handler(&self) -> Self {
        Self {
            config: self.config.clone(),
            forwarder: self.forwarder.clone(),
            traffic_sender: self.traffic_sender.clone(),
            notice_sender: self.notice_sender.clone(),
            cert_cache: self.cert_cache.clone(),
            mitm_policy: self.mitm_policy.clone(),
            breakpoint_engine: self.breakpoint_engine.clone(),
            breakpoint_coordinator: self.breakpoint_coordinator.clone(),
            rewrite_engine: self.rewrite_engine.clone(),
            throttle_engine: self.throttle_engine.clone(),
            dns_engine: self.dns_engine.clone(),
            map_engine: self.map_engine.clone(),
            no_cache_enabled: self.no_cache_enabled,
        }
    }

    async fn handle_request_inner(
        &self,
        req: Request<Incoming>,
        traffic_record: &mut TrafficRecord,
        tls_enabled: bool,
    ) -> ProxyResult<Response<ResponseBody>> {
        let mut method = req.method().clone();
        let mut uri = req.uri().clone();
        let mut method_str = method.to_string();
        let mut uri_str = uri.to_string();
        let version = req.version();
        let mut headers = req.headers().clone();
        let mut breakpoint_body = None;

        // === BREAKPOINT REQUEST ===
        {
            let rule_id = {
                let engine = self.breakpoint_engine.lock().unwrap();
                engine
                    .should_break(&method_str, &uri_str, BreakpointPhase::Request)
                    .map(|rule| rule.id.clone())
            };
            if let Some(rule_id) = rule_id {
                traffic_record.add_tag("breakpoint-request".to_string());
                info!(
                    target: "qianlier_proxy",
                    rule_id = %rule_id,
                    method = %method_str,
                    uri = %uri_str,
                    "proxy.breakpoint.request_hit"
                );
                let decision = self
                    .breakpoint_coordinator
                    .pause(BreakpointHit {
                        id: String::new(),
                        rule_id,
                        phase: BreakpointPhase::Request,
                        message: BreakpointMessage {
                            method: method_str.clone(),
                            url: uri_str.clone(),
                            status: None,
                            headers: header_map_to_values(&headers),
                            body: None,
                        },
                    })
                    .await;
                match decision {
                    BreakpointDecision::Forward => {}
                    BreakpointDecision::ReplaceAndForward { message } => {
                        method = message.method.parse().map_err(|error| {
                            ProxyError::FailedToGenerateUpstreamRequest(format!(
                                "Invalid breakpoint method: {error}"
                            ))
                        })?;
                        uri = message.url.parse().map_err(|error| {
                            ProxyError::FailedToGenerateUpstreamRequest(format!(
                                "Invalid breakpoint URL: {error}"
                            ))
                        })?;
                        headers = values_to_header_map(&message.headers);
                        breakpoint_body = message.body.map(String::into_bytes);
                        method_str = method.to_string();
                        uri_str = uri.to_string();
                    }
                    BreakpointDecision::Abort => {
                        return Response::builder()
                            .status(StatusCode::FORBIDDEN)
                            .body(ResponseBody::from_string(
                                "Request aborted by breakpoint".to_string(),
                            ))
                            .map_err(|error| {
                                ProxyError::FailedToGenerateUpstreamRequest(error.to_string())
                            });
                    }
                }
            }
        }

        // === MAP REMOTE ===
        let host_hdr = headers
            .get(http::header::HOST)
            .and_then(|v| v.to_str().ok());
        let mut target_uri = {
            let map_engine = self.map_engine.lock().unwrap();
            if let Some(remote_rule) = map_engine.find_remote(&uri_str) {
                traffic_record.add_tag(format!("map-remote:{}", remote_rule.name));
                info!(
                    target: "qianlier_proxy",
                    rule_id = %remote_rule.id,
                    rule_name = %remote_rule.name,
                    from = %uri_str,
                    to = %remote_rule.target_url,
                    "proxy.map_remote.applied"
                );
                remote_rule.target_url.parse::<Uri>().unwrap_or_else(|_| {
                    self.build_target_uri(&uri, tls_enabled, host_hdr)
                        .unwrap_or(uri.clone())
                })
            } else {
                self.build_target_uri(&uri, tls_enabled, host_hdr)?
            }
        };

        // === MAP LOCAL ===
        {
            let target_uri_str = target_uri.to_string();
            let map_engine = self.map_engine.lock().unwrap();
            if let Some(local_rule) = map_engine.find_local(&target_uri_str) {
                traffic_record.add_tag(format!("map-local:{}", local_rule.name));
                info!(
                    target: "qianlier_proxy",
                    rule_id = %local_rule.id,
                    rule_name = %local_rule.name,
                    uri = %target_uri_str,
                    local_path = %local_rule.local_path,
                    "proxy.map_local.applied"
                );
                match std::fs::read_to_string(&local_rule.local_path) {
                    Ok(content) => {
                        let content_type = guess_content_type(&local_rule.local_path);
                        let resp = Response::builder()
                            .status(StatusCode::OK)
                            .header(http::header::CONTENT_TYPE, content_type)
                            .header(http::header::SERVER, RESPONSE_HEADER_SERVER)
                            .body(ResponseBody::from_string(content))
                            .map_err(|e| {
                                ProxyError::FailedToGenerateUpstreamRequest(e.to_string())
                            })?;
                        return Ok(resp);
                    }
                    Err(e) => {
                        warn!(
                            target: "qianlier_proxy",
                            rule_id = %local_rule.id,
                            local_path = %local_rule.local_path,
                            error = %e,
                            "proxy.map_local.read_failed"
                        );
                        let resp = Response::builder()
                            .status(StatusCode::NOT_FOUND)
                            .header(http::header::SERVER, RESPONSE_HEADER_SERVER)
                            .body(ResponseBody::from_string(format!(
                                "Map Local file not found: {}",
                                e
                            )))
                            .map_err(|e| {
                                ProxyError::FailedToGenerateUpstreamRequest(e.to_string())
                            })?;
                        return Ok(resp);
                    }
                }
            }
        }

        // === DNS SPOOF ===
        {
            let host = target_uri.host().unwrap_or("");
            let engine = self.dns_engine.lock().unwrap();
            if let Some(spoofed_ip) = engine.resolve(host) {
                let scheme = target_uri.scheme_str().unwrap_or("http");
                let port = target_uri.port_u16();
                let path = target_uri
                    .path_and_query()
                    .map(|pq| pq.as_str())
                    .unwrap_or("/");
                let new_uri_str = if let Some(p) = port {
                    format!("{}://{}:{}{}", scheme, spoofed_ip, p, path)
                } else {
                    format!("{}://{}{}", scheme, spoofed_ip, path)
                };
                traffic_record.add_tag(format!("dns-spoofed:{}", spoofed_ip));
                info!(
                    target: "qianlier_proxy",
                    host = %host,
                    spoofed_ip = %spoofed_ip,
                    "proxy.dns_spoof.applied"
                );
                target_uri = new_uri_str.parse().unwrap_or(target_uri);
            }
        }

        // Self-addressed requests are handled before the request pipeline runs
        // (see `local_listener_response`), so forwarding never targets the
        // listener itself.

        debug!(
            target: "qianlier_proxy",
            method = %method,
            uri = %uri,
            target_uri = %target_uri,
            "proxy.forward.start"
        );

        let mut empty_stream = None;
        let (mut body_data, request_body) = if self.config.capture_body {
            match Self::buffer_incoming(req.into_body()).await? {
                ForwardBody::Buffered(data) => (Some(data), RequestBody::Empty),
                ForwardBody::Streaming(stream) => {
                    warn!(target: "qianlier_proxy", max = crate::constants::MAX_BUFFERED_BODY_BYTES, "proxy.request.body.too_large.streaming_unbuffered");
                    (None, RequestBody::boxed(stream))
                }
            }
        } else if req.body().size_hint().exact().is_none() {
            // Observe EOF during forwarding, without retaining any payload or
            // reading ahead. An early upstream reply remains unconfirmed.
            use std::sync::atomic::{AtomicBool, Ordering};
            let empty = Arc::new(AtomicBool::new(false));
            empty_stream = Some(empty.clone());
            let mut incoming = req.into_body();
            let mut seen = false;
            let frames = futures::stream::poll_fn(move |cx| {
                let frame = std::pin::Pin::new(&mut incoming).poll_frame(cx);
                match &frame {
                    std::task::Poll::Ready(Some(Ok(f))) => {
                        seen |= f.data_ref().is_some_and(|b| !b.is_empty())
                    }
                    std::task::Poll::Ready(None) if !seen => empty.store(true, Ordering::Release),
                    _ => {}
                }
                frame
            });
            (
                None,
                RequestBody::boxed(http_body_util::StreamBody::new(frames).boxed()),
            )
        } else {
            (None, RequestBody::incoming(req.into_body()))
        };
        if breakpoint_body.is_some() {
            body_data = breakpoint_body;
        }

        if let Some(ref body_data) = body_data {
            let content_type = traffic_record.request.content_type.as_deref();
            let body_record =
                BodyRecord::from_bytes(body_data, self.config.max_body_capture_size, content_type);
            traffic_record.request.set_body(body_record);
        }

        // === REWRITE REQUEST ===
        {
            let engine = self.rewrite_engine.lock().unwrap();
            let matched = engine.find_matching(&method_str, &uri_str);
            if !matched.is_empty() {
                traffic_record.add_tag("rewritten".to_string());
                info!(
                    target: "qianlier_proxy",
                    method = %method_str,
                    uri = %uri_str,
                    rules = matched.len(),
                    "proxy.rewrite.request_applied"
                );
            }
            engine.apply_request(
                &method_str,
                &uri_str,
                &mut headers,
                &mut target_uri,
                &mut body_data,
            );
        }

        let request_body = if let Some(modified_body) = body_data {
            RequestBody::from(modified_body)
        } else {
            request_body
        };

        let mut forward_req = Request::builder()
            .method(&method)
            .uri(&target_uri)
            .version(version);

        if self.no_cache_enabled {
            apply_no_caching(&method_str, &mut headers);
        }

        if self.config.capture_body {
            headers.insert(
                http::header::ACCEPT_ENCODING,
                http::HeaderValue::from_static("identity"),
            );
        }

        for (name, value) in headers.iter() {
            if !is_hop_by_hop_header(name.as_str()) {
                forward_req = forward_req.header(name, value);
            }
        }

        let forward_req = forward_req
            .body(request_body)
            .map_err(|e| ProxyError::FailedToGenerateUpstreamRequest(e.to_string()))?;

        let upload_delay = {
            let content_length = traffic_record.request.content_length.unwrap_or(0);
            let mut engine = self.throttle_engine.lock().unwrap();
            engine.delay_for_upload(content_length)
        };
        if upload_delay > std::time::Duration::ZERO {
            debug!(
                target: "qianlier_proxy",
                delay_ms = upload_delay.as_millis(),
                "proxy.throttle.upload_delay"
            );
            tokio::time::sleep(upload_delay).await;
        }

        traffic_record.set_request_time(current_timestamp_millis());

        let response = self
            .forwarder
            .request(forward_req)
            .await
            .map_err(|e| ProxyError::FailedToGetResponseFromBackend(e.to_string()))?;

        if empty_stream.is_some_and(|empty| empty.load(std::sync::atomic::Ordering::Acquire)) {
            traffic_record.request.set_body(BodyRecord::empty());
        }
        traffic_record.set_ttfb(current_timestamp_millis());

        let download_delay = {
            let mut engine = self.throttle_engine.lock().unwrap();
            let resp_size = response
                .headers()
                .get(http::header::CONTENT_LENGTH)
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.parse::<u64>().ok())
                .unwrap_or(0);
            engine.delay_for_download(resp_size)
        };
        if download_delay > std::time::Duration::ZERO {
            debug!(
                target: "qianlier_proxy",
                delay_ms = download_delay.as_millis(),
                "proxy.throttle.download_delay"
            );
            tokio::time::sleep(download_delay).await;
        }

        let mut response = response;

        // === REWRITE RESPONSE ===
        {
            let has_rewrite = {
                let engine = self.rewrite_engine.lock().unwrap();
                !engine.find_matching(&method_str, &uri_str).is_empty()
            };
            if has_rewrite {
                info!(
                    target: "qianlier_proxy",
                    method = %method_str,
                    uri = %uri_str,
                    "proxy.rewrite.response_applied"
                );
                let (parts, body) = response.into_parts();
                let mut resp_status = parts.status;
                let mut resp_headers = parts.headers;

                let mut body_bytes = Self::collect_response_body(body).await?;

                {
                    let engine = self.rewrite_engine.lock().unwrap();
                    engine.apply_response(
                        &method_str,
                        &uri_str,
                        &mut resp_status,
                        &mut resp_headers,
                        &mut body_bytes,
                    );
                }

                let mut resp_builder = Response::builder().status(resp_status);
                for (name, value) in resp_headers.iter() {
                    resp_builder = resp_builder.header(name, value);
                }
                response = resp_builder
                    .body(ResponseBody::from_bytes(Bytes::from(body_bytes)))
                    .map_err(|e| ProxyError::FailedToGenerateUpstreamRequest(e.to_string()))?;
            }
        }

        // === BREAKPOINT RESPONSE ===
        let rule_id = {
            let engine = self.breakpoint_engine.lock().unwrap();
            engine
                .should_break(&method_str, &uri_str, BreakpointPhase::Response)
                .map(|rule| rule.id.clone())
        };
        if let Some(rule_id) = rule_id {
            traffic_record.add_tag("breakpoint-response".to_string());
            info!(
                target: "qianlier_proxy",
                rule_id = %rule_id,
                method = %method_str,
                uri = %uri_str,
                "proxy.breakpoint.response_hit"
            );
            let (parts, body) = response.into_parts();
            let body = Self::collect_response_body(body).await?;
            let original = BreakpointMessage {
                method: method_str.clone(),
                url: uri_str.clone(),
                status: Some(parts.status.as_u16()),
                headers: header_map_to_values(&parts.headers),
                body: Some(String::from_utf8_lossy(&body).into_owned()),
            };
            let decision = self
                .breakpoint_coordinator
                .pause(BreakpointHit {
                    id: String::new(),
                    rule_id,
                    phase: BreakpointPhase::Response,
                    message: original,
                })
                .await;
            response = match decision {
                BreakpointDecision::Forward => {
                    Response::from_parts(parts, ResponseBody::from_bytes(Bytes::from(body)))
                }
                BreakpointDecision::ReplaceAndForward { message } => {
                    let status =
                        StatusCode::from_u16(message.status.unwrap_or(StatusCode::OK.as_u16()))
                            .map_err(|error| {
                                ProxyError::FailedToGenerateUpstreamRequest(error.to_string())
                            })?;
                    let mut edited =
                        Response::new(ResponseBody::from_string(message.body.unwrap_or_default()));
                    *edited.status_mut() = status;
                    *edited.headers_mut() = values_to_header_map(&message.headers);
                    edited
                }
                BreakpointDecision::Abort => {
                    let mut aborted =
                        Response::new(ResponseBody::from_static("Response aborted by breakpoint"));
                    *aborted.status_mut() = StatusCode::BAD_GATEWAY;
                    aborted
                }
            };
        }

        // Capture after rewrite and breakpoint edits so the inspector matches the client response.
        let mut response = self.process_response(response, traffic_record).await?;

        response.headers_mut().insert(
            http::header::SERVER,
            http::HeaderValue::from_static(RESPONSE_HEADER_SERVER),
        );

        Ok(response)
    }

    async fn collect_response_body(body: ResponseBody) -> ProxyResult<Vec<u8>> {
        match body {
            ResponseBody::Incoming(incoming) => {
                let collected = incoming
                    .collect()
                    .await
                    .map_err(|e| ProxyError::HyperBodyManipulationError(e.to_string()))?;
                Ok(collected.to_bytes().to_vec())
            }
            ResponseBody::Boxed(boxed) => {
                let collected = boxed
                    .collect()
                    .await
                    .map_err(|e| ProxyError::HyperBodyManipulationError(e.to_string()))?;
                Ok(collected.to_bytes().to_vec())
            }
            ResponseBody::Streamed(_) | ResponseBody::Empty => Ok(Vec::new()),
        }
    }

    fn build_target_uri(
        &self,
        original_uri: &Uri,
        tls_enabled: bool,
        host_header: Option<&str>,
    ) -> ProxyResult<Uri> {
        resolve_target_uri(original_uri, tls_enabled, host_header)
    }

    /// Response for a request addressed to this listener.
    ///
    /// Returns `None` for ordinary proxied traffic. A device that configured
    /// a manual proxy points its browser at `http://<mac-lan-ip>:<port>/…`;
    /// those requests must be answered locally (root-CA install page, landing
    /// page) instead of being forwarded back into the proxy.
    fn local_listener_response(
        &self,
        req: &Request<Incoming>,
        server_addr: SocketAddr,
        tls_enabled: bool,
    ) -> Option<Response<ResponseBody>> {
        let host_header = req
            .headers()
            .get(http::header::HOST)
            .and_then(|value| value.to_str().ok());
        let target = self
            .build_target_uri(req.uri(), tls_enabled, host_header)
            .ok()?;
        let host = target.host()?;
        let default_port = if tls_enabled { 443 } else { 80 };
        let port = target.port_u16().unwrap_or(default_port);
        if port != server_addr.port() || !listener_host_matches(host, server_addr) {
            return None;
        }

        Some(match target.path() {
            "/cert" => {
                let mut response = match &self.config.local_cert_page {
                    Some(page) => cert_download_response(page),
                    None => missing_cert_response(),
                };
                response.headers_mut().insert(
                    http::header::CACHE_CONTROL,
                    http::HeaderValue::from_static("no-store"),
                );
                response
            }
            _ => html_response(
                "Qianlier Proxy",
                "Qianlier's local proxy is running. To install the root CA on this device, open /cert.",
            ),
        })
    }

    /// Buffer only up to the forwarding limit. If an unknown-length body crosses
    /// it, replay the buffered bytes and resume the stream without draining it.
    async fn buffer_incoming(mut body: Incoming) -> ProxyResult<ForwardBody> {
        use futures::StreamExt;
        use http_body_util::{BodyStream, StreamBody};
        use hyper::body::Frame;

        const LIMIT: usize = crate::constants::MAX_BUFFERED_BODY_BYTES;
        let advertised = body.size_hint().exact();
        if advertised.is_some_and(|size| size > LIMIT as u64) {
            return Ok(ForwardBody::Streaming(BodyExt::boxed(body)));
        }
        let mut data = Vec::new();
        while let Some(frame) = body.frame().await {
            let frame = frame.map_err(ProxyError::HyperBodyError)?;
            let Ok(chunk) = frame.into_data() else {
                continue;
            };
            if chunk.len() > LIMIT - data.len() {
                let prefix = futures::stream::iter([
                    Ok(Frame::data(Bytes::from(data))),
                    Ok(Frame::data(chunk)),
                ]);
                return Ok(ForwardBody::Streaming(BodyExt::boxed(StreamBody::new(
                    prefix.chain(BodyStream::new(body)),
                ))));
            }
            // Keep geometric growth within the cap even for irregular chunks.
            if data.len() + chunk.len() > data.capacity() {
                let capacity = (2 * data.capacity())
                    .max(data.len() + chunk.len())
                    .min(LIMIT);
                data.reserve_exact(capacity - data.len());
            }
            data.extend_from_slice(&chunk);
        }
        Ok(ForwardBody::Buffered(data))
    }

    async fn process_response(
        &self,
        response: Response<ResponseBody>,
        traffic_record: &mut TrafficRecord,
    ) -> ProxyResult<Response<ResponseBody>> {
        let (parts, body) = response.into_parts();
        let mut response_record = ResponseRecord::from_parts(parts.status, &parts.headers);

        if !self.config.capture_body {
            traffic_record.set_response(response_record);
            return Ok(Response::from_parts(parts, body));
        }

        let body_bytes = match body {
            ResponseBody::Incoming(incoming) => match Self::buffer_incoming(incoming).await? {
                ForwardBody::Buffered(data) => data,
                ForwardBody::Streaming(stream) => {
                    warn!(target: "qianlier_proxy", max = crate::constants::MAX_BUFFERED_BODY_BYTES, "proxy.response.body.too_large.streaming_unbuffered");
                    response_record.body_omitted = true;
                    traffic_record.set_response(response_record);
                    return Ok(Response::from_parts(parts, ResponseBody::Boxed(stream)));
                }
            },
            ResponseBody::Boxed(boxed) => {
                let collected = boxed
                    .collect()
                    .await
                    .map_err(|e| ProxyError::HyperBodyManipulationError(e.to_string()))?;
                collected.to_bytes().to_vec()
            }
            ResponseBody::Streamed(streamed) => {
                traffic_record.set_response(response_record);
                return Ok(Response::from_parts(
                    parts,
                    ResponseBody::Streamed(streamed),
                ));
            }
            ResponseBody::Empty => Vec::new(),
        };

        let body_record = BodyRecord::from_bytes(
            &body_bytes,
            self.config.max_body_capture_size,
            response_record.content_type.as_deref(),
        );
        if response_record.content_length.is_none() {
            response_record.content_length = Some(body_bytes.len() as u64);
        }
        response_record.set_body(body_record);
        traffic_record.set_response(response_record);

        let new_body = ResponseBody::from_bytes(Bytes::from(body_bytes));
        Ok(Response::from_parts(parts, new_body))
    }

    fn record_traffic(&self, record: TrafficRecord) {
        debug!(
            target: "qianlier_proxy",
            record_id = %record.id,
            method = %record.request.method,
            host = ?record.request.host,
            status = ?record.response.as_ref().map(|response| response.status_code),
            tags = ?record.metadata.tags,
            "proxy.record.send"
        );
        if let Err(e) = self.traffic_sender.send(record) {
            warn!(
                target: "qianlier_proxy",
                error = %e,
                "proxy.record.send_failed"
            );
        }
    }

    fn synthetic_error_response(&self, status: StatusCode) -> Response<ResponseBody> {
        let body = format!(
            r#"{{"error": "{}", "status": {}}}"#,
            status.canonical_reason().unwrap_or("Unknown Error"),
            status.as_u16()
        );

        Response::builder()
            .status(status)
            .header(http::header::CONTENT_TYPE, "application/json")
            .header(http::header::SERVER, RESPONSE_HEADER_SERVER)
            .body(ResponseBody::from_string(body))
            .unwrap_or_else(|_| {
                Response::builder()
                    .status(StatusCode::INTERNAL_SERVER_ERROR)
                    .body(ResponseBody::Empty)
                    .expect("building error response should not fail")
            })
    }
}

fn resolve_target_uri(
    original_uri: &Uri,
    tls_enabled: bool,
    host_header: Option<&str>,
) -> ProxyResult<Uri> {
    let uri_str = original_uri.to_string();

    if uri_str.starts_with("http://") || uri_str.starts_with("https://") {
        return Ok(original_uri.clone());
    }

    let authority = original_uri
        .authority()
        .map(|value| value.as_str())
        .or(host_header)
        .ok_or_else(|| ProxyError::InvalidUri("Missing host in URI".to_string()))?;
    let scheme = original_uri
        .scheme_str()
        .unwrap_or(if tls_enabled { "https" } else { "http" });
    let path_and_query = original_uri
        .path_and_query()
        .map(|pq| pq.as_str())
        .unwrap_or("/");

    format!("{}://{}{}", scheme, authority, path_and_query)
        .parse::<Uri>()
        .map_err(|e| ProxyError::InvalidUri(e.to_string()))
}

fn is_hop_by_hop_header(name: &str) -> bool {
    matches!(
        name.to_lowercase().as_str(),
        "connection"
            | "keep-alive"
            | "proxy-authenticate"
            | "proxy-authorization"
            | "te"
            | "trailer"
            | "transfer-encoding"
            | "upgrade"
    )
}

fn header_map_to_values(headers: &http::HeaderMap) -> HashMap<String, Vec<String>> {
    let mut values: HashMap<String, Vec<String>> = HashMap::new();
    for (name, value) in headers {
        if let Ok(value) = value.to_str() {
            values
                .entry(name.as_str().to_string())
                .or_default()
                .push(value.to_string());
        }
    }
    values
}

fn values_to_header_map(values: &HashMap<String, Vec<String>>) -> http::HeaderMap {
    let mut headers = http::HeaderMap::new();
    for (name, entries) in values {
        let Ok(name) = name.parse::<http::header::HeaderName>() else {
            continue;
        };
        for entry in entries {
            if let Ok(value) = http::HeaderValue::from_str(entry) {
                headers.append(name.clone(), value);
            }
        }
    }
    headers
}

pub struct HttpMessageHandlerBuilder {
    config: Option<Arc<ProxyConfig>>,
    forwarder: Option<Arc<HttpsForwarder>>,
    traffic_sender: Option<mpsc::UnboundedSender<TrafficRecord>>,
    notice_sender: Option<mpsc::UnboundedSender<crate::notice::ProxyNotice>>,
    cert_cache: Option<Arc<CertCache>>,
    mitm_policy: Option<crate::mitm_policy::SharedMitmPolicy>,
    throttle_engine: Option<Arc<std::sync::Mutex<ThrottleEngine>>>,
    policy: ProxyPolicyConfig,
}

struct PolicyRuntime {
    breakpoint: BreakpointEngine,
    rewrite: RewriteEngine,
    map: MapEngine,
    dns: DnsSpoofEngine,
    throttle: ThrottleEngine,
    no_cache: bool,
}

impl From<ProxyPolicyConfig> for PolicyRuntime {
    fn from(policy: ProxyPolicyConfig) -> Self {
        let mut breakpoint = BreakpointEngine::new();
        breakpoint.set_rules(policy.breakpoint_rules);
        let mut rewrite = RewriteEngine::new();
        rewrite.set_rules(policy.rewrite_rules);
        let map = MapEngine {
            local_rules: policy.map_local_rules,
            remote_rules: policy.map_remote_rules,
        };
        let dns = DnsSpoofEngine {
            rules: policy.dns_spoof_rules,
        };
        let mut throttle = ThrottleEngine::new();
        throttle.set_enabled(policy.throttle_enabled);
        if let Some(profile) = crate::throttle::PRESET_PROFILES
            .iter()
            .find(|profile| profile.name == policy.throttle_profile)
        {
            throttle.set_preset(profile);
        }
        Self {
            breakpoint,
            rewrite,
            map,
            dns,
            throttle,
            no_cache: policy.no_cache_enabled,
        }
    }
}

impl Default for HttpMessageHandlerBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl HttpMessageHandlerBuilder {
    pub fn new() -> Self {
        Self {
            config: None,
            forwarder: None,
            traffic_sender: None,
            notice_sender: None,
            cert_cache: None,
            mitm_policy: None,
            throttle_engine: None,
            policy: ProxyPolicyConfig::default(),
        }
    }

    pub fn config(mut self, config: Arc<ProxyConfig>) -> Self {
        self.config = Some(config);
        self
    }

    pub fn forwarder(mut self, forwarder: Arc<HttpsForwarder>) -> Self {
        self.forwarder = Some(forwarder);
        self
    }

    pub fn traffic_sender(mut self, sender: mpsc::UnboundedSender<TrafficRecord>) -> Self {
        self.traffic_sender = Some(sender);
        self
    }

    pub fn notice_sender(
        mut self,
        sender: mpsc::UnboundedSender<crate::notice::ProxyNotice>,
    ) -> Self {
        self.notice_sender = Some(sender);
        self
    }

    pub fn cert_cache(mut self, cert_cache: Arc<CertCache>) -> Self {
        self.cert_cache = Some(cert_cache);
        self
    }

    pub fn mitm_policy(mut self, policy: crate::mitm_policy::SharedMitmPolicy) -> Self {
        self.mitm_policy = Some(policy);
        self
    }

    pub fn throttle_engine(mut self, engine: Arc<std::sync::Mutex<ThrottleEngine>>) -> Self {
        self.throttle_engine = Some(engine);
        self
    }

    pub fn policy(mut self, policy: ProxyPolicyConfig) -> Self {
        self.policy = policy;
        self
    }

    pub fn build(self) -> ProxyResult<HttpMessageHandler> {
        let config = self
            .config
            .ok_or_else(|| ProxyError::ConfigError("config is required".to_string()))?;
        let forwarder = self
            .forwarder
            .ok_or_else(|| ProxyError::ConfigError("forwarder is required".to_string()))?;
        let traffic_sender = self
            .traffic_sender
            .ok_or_else(|| ProxyError::ConfigError("traffic_sender is required".to_string()))?;

        let PolicyRuntime {
            breakpoint,
            rewrite,
            map,
            dns,
            throttle,
            no_cache,
        } = PolicyRuntime::from(self.policy);
        let throttle_engine = self
            .throttle_engine
            .unwrap_or_else(|| Arc::new(std::sync::Mutex::new(throttle)));

        Ok(HttpMessageHandler {
            config,
            forwarder,
            traffic_sender,
            notice_sender: self.notice_sender,
            cert_cache: self.cert_cache,
            mitm_policy: self
                .mitm_policy
                .unwrap_or_else(|| crate::mitm_policy::SharedMitmPolicy::new(false, Vec::new())),
            breakpoint_engine: Arc::new(std::sync::Mutex::new(breakpoint)),
            breakpoint_coordinator: Arc::new(BreakpointCoordinator::new(
                std::time::Duration::from_secs(60),
            )),
            rewrite_engine: Arc::new(std::sync::Mutex::new(rewrite)),
            throttle_engine,
            dns_engine: Arc::new(std::sync::Mutex::new(dns)),
            map_engine: Arc::new(std::sync::Mutex::new(map)),
            no_cache_enabled: no_cache,
        })
    }
}

fn guess_content_type(path: &str) -> &'static str {
    if path.ends_with(".json") {
        "application/json"
    } else if path.ends_with(".html") || path.ends_with(".htm") {
        "text/html; charset=utf-8"
    } else if path.ends_with(".js") {
        "application/javascript"
    } else if path.ends_with(".css") {
        "text/css"
    } else if path.ends_with(".xml") {
        "application/xml"
    } else if path.ends_with(".txt") {
        "text/plain"
    } else if path.ends_with(".png") {
        "image/png"
    } else if path.ends_with(".jpg") || path.ends_with(".jpeg") {
        "image/jpeg"
    } else if path.ends_with(".svg") {
        "image/svg+xml"
    } else if path.ends_with(".gif") {
        "image/gif"
    } else {
        "application/octet-stream"
    }
}

/// True when `host` names this listener: `localhost`, the interface IP the
/// connection arrived on, or a loopback spelling of it.
fn listener_host_matches(host: &str, server_addr: SocketAddr) -> bool {
    if host.eq_ignore_ascii_case("localhost") {
        return server_addr.ip().is_loopback();
    }
    match host.parse::<std::net::IpAddr>() {
        Ok(ip) => ip == server_addr.ip(),
        Err(_) => false,
    }
}

fn html_response(title: &str, message: &str) -> Response<ResponseBody> {
    let body = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{title}</title></head>\
         <body style=\"font-family:-apple-system,sans-serif;padding:2em;line-height:1.5\">\
         <h1>{title}</h1><p>{message}</p></body></html>"
    );
    let mut response = Response::new(ResponseBody::from_string(body));
    response.headers_mut().insert(
        http::header::CONTENT_TYPE,
        http::HeaderValue::from_static("text/html; charset=utf-8"),
    );
    response
}

fn missing_cert_response() -> Response<ResponseBody> {
    html_response(
        "Qianlier root CA",
        "The root CA has not been generated yet. Open Qianlier → Settings → HTTPS/CA and choose “Install & trust” or enable HTTPS inspection, then reload this page.",
    )
}

fn cert_download_response(page: &crate::config::LocalCertPage) -> Response<ResponseBody> {
    let pem = match crate::ca::read_public_cert(&page.ca_path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return missing_cert_response();
        }
        Err(_) => {
            let mut response = html_response(
                "Qianlier root CA",
                "The public certificate is unavailable. Check the CA in Qianlier Settings.",
            );
            *response.status_mut() = http::StatusCode::FORBIDDEN;
            return response;
        }
    };
    let mut response = Response::new(ResponseBody::from_bytes(bytes::Bytes::from(pem)));
    response.headers_mut().insert(
        http::header::CONTENT_TYPE,
        http::HeaderValue::from_static("application/x-x509-ca-cert"),
    );
    // iOS Safari and Android both offer to install this MIME type. The inline
    // disposition keeps the filename usable when the browser saves it instead.
    if let Ok(disposition) =
        http::HeaderValue::from_str(&format!("inline; filename=\"{}\"", page.file_name))
    {
        response
            .headers_mut()
            .insert(http::header::CONTENT_DISPOSITION, disposition);
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_hop_by_hop_header() {
        assert!(is_hop_by_hop_header("Connection"));
        assert!(is_hop_by_hop_header("connection"));
        assert!(is_hop_by_hop_header("Transfer-Encoding"));
        assert!(!is_hop_by_hop_header("Content-Type"));
        assert!(!is_hop_by_hop_header("Host"));
    }

    #[test]
    fn test_resolve_target_uri_uses_tls_and_preserves_port() {
        let uri: Uri = "/api/items?q=1".parse().expect("origin-form URI");

        let target =
            resolve_target_uri(&uri, true, Some("127.0.0.1:9443")).expect("resolve HTTPS target");

        assert_eq!(target, "https://127.0.0.1:9443/api/items?q=1");
    }

    #[test]
    fn policy_runtime_applies_configured_engines() {
        let policy = ProxyPolicyConfig {
            rewrite_rules: vec![crate::RewriteRule {
                id: "rewrite-1".to_string(),
                name: "header".to_string(),
                url_pattern: "/api".to_string(),
                method: Some("GET".to_string()),
                actions: vec![crate::RewriteAction::SetHeader {
                    name: "x-policy".to_string(),
                    value: "active".to_string(),
                }],
                enabled: true,
            }],
            breakpoint_rules: vec![crate::breakpoint::BreakpointRule {
                id: "breakpoint-1".to_string(),
                name: "request".to_string(),
                url_pattern: "/api".to_string(),
                method: Some("GET".to_string()),
                phase: BreakpointPhase::Request,
                enabled: true,
            }],
            map_remote_rules: vec![crate::MapRemoteRule {
                id: "map-1".to_string(),
                name: "remote".to_string(),
                url_pattern: "/api".to_string(),
                target_url: "https://example.com/mock".to_string(),
                enabled: true,
            }],
            throttle_enabled: true,
            throttle_profile: "56K Modem".to_string(),
            no_cache_enabled: true,
            ..ProxyPolicyConfig::default()
        };
        let mut runtime = PolicyRuntime::from(policy);
        let mut headers = http::HeaderMap::new();
        let mut uri: Uri = "https://service.test/api".parse().expect("valid URI");
        let mut body = None;

        runtime
            .rewrite
            .apply_request("GET", "/api", &mut headers, &mut uri, &mut body);

        assert_eq!(
            headers.get("x-policy").and_then(|v| v.to_str().ok()),
            Some("active")
        );
        assert!(
            runtime
                .breakpoint
                .should_break("GET", "/api", BreakpointPhase::Request)
                .is_some()
        );
        assert_eq!(
            runtime
                .map
                .find_remote("/api")
                .map(|rule| rule.name.as_str()),
            Some("remote")
        );
        assert!(runtime.throttle.delay_for_download(100).as_millis() >= 300);
        assert!(runtime.no_cache);
    }
}
