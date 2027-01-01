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
use crate::forwarder::HttpsForwarder;
use crate::map::MapEngine;
use crate::no_cache::apply_no_caching;
use crate::record::{BodyRecord, RequestRecord, ResponseRecord, TrafficRecord};
use crate::request_script::{Failure, Message, RequestScript};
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

use crate::{tunnel, ws_upgrade};

enum ForwardBody {
    Buffered(Vec<u8>),
    Streaming(crate::body::BoxBody),
}

pub struct HttpMessageHandler {
    config: Arc<ProxyConfig>,
    forwarder: Arc<HttpsForwarder>,
    traffic_sender: crate::record::TrafficRecordSender,
    notice_sender: Option<mpsc::UnboundedSender<crate::notice::ProxyNotice>>,
    cert_cache: Option<Arc<CertCache>>,
    mitm_policy: crate::mitm_policy::SharedMitmPolicy,
    request_scripts: Arc<[RequestScript]>,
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
        Self::new_with_sender(
            config,
            forwarder,
            crate::record::TrafficRecordSender::legacy(traffic_sender),
        )
    }

    pub fn new_with_sender(
        config: Arc<ProxyConfig>,
        forwarder: Arc<HttpsForwarder>,
        traffic_sender: crate::record::TrafficRecordSender,
    ) -> Self {
        Self {
            config,
            forwarder,
            traffic_sender,
            notice_sender: None,
            cert_cache: None,
            mitm_policy: crate::mitm_policy::SharedMitmPolicy::new(false, Vec::new()),
            request_scripts: Arc::default(),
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
        self.handle_on_connection(req, client_addr, server_addr, tls_enabled, source_app, None)
            .await
    }

    pub(crate) async fn handle_on_connection(
        &self,
        req: Request<Incoming>,
        client_addr: SocketAddr,
        server_addr: SocketAddr,
        tls_enabled: bool,
        source_app: Option<SourceApp>,
        connection_id: Option<String>,
    ) -> ProxyResult<Response<ResponseBody>> {
        debug!(
            target: "qianlier_proxy",
            method = %req.method(),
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
        self.handle_http_request(
            req,
            client_addr,
            server_addr,
            tls_enabled,
            source_app,
            connection_id,
        )
        .await
    }

    pub(crate) async fn handle_decrypted_request(
        &self,
        req: Request<Incoming>,
        client_addr: SocketAddr,
        server_addr: SocketAddr,
        tunnel_host: &str,
        connection_id: String,
        source_app: Option<SourceApp>,
    ) -> ProxyResult<Response<ResponseBody>> {
        // Reject coalesced requests before local routes, capture, policy or forwarding.
        let matches =
            |value: &str| crate::mitm_policy::normalize_host(value).as_deref() == Some(tunnel_host);
        let mut hosts = req.headers().get_all(http::header::HOST).iter();
        let host = hosts.next();
        if hosts.next().is_some()
            || host.is_some_and(|h| !h.to_str().is_ok_and(matches))
            || req.uri().authority().is_some_and(|a| !matches(a.as_str()))
            || (host.is_none() && req.uri().authority().is_none())
            || req.uri().scheme_str().is_some_and(|s| s != "https")
            || req.method() == http::Method::CONNECT
        {
            let mut response = Response::new(ResponseBody::from_bytes(Bytes::new()));
            *response.status_mut() = StatusCode::MISDIRECTED_REQUEST;
            return Ok(response);
        }
        self.handle_http_request(
            req,
            client_addr,
            server_addr,
            true,
            source_app,
            Some(connection_id),
        )
        .await
    }

    async fn handle_http_request(
        &self,
        mut req: Request<Incoming>,
        client_addr: SocketAddr,
        server_addr: SocketAddr,
        tls_enabled: bool,
        source_app: Option<SourceApp>,
        connection_id: Option<String>,
    ) -> ProxyResult<Response<ResponseBody>> {
        // Requests addressed to the listener itself (a device browsing the
        // Mac's proxy port during manual setup) must never be forwarded back
        // into the proxy. Serve the local landing page / root-CA download
        // instead, and keep them out of the captured session list.
        if let Some(response) = self.local_listener_response(&req, server_addr, tls_enabled) {
            return Ok(response);
        }

        let upgrade = ws_upgrade::offer(req.method(), req.version(), req.headers())
            .filter(|_| {
                req.body().is_end_stream()
                    && (tls_enabled || req.uri().scheme_str().is_none_or(|s| s == "http"))
            })
            .map(|key| {
                (
                    key,
                    ws_upgrade::protocols(req.headers()),
                    hyper::upgrade::on(&mut req),
                )
            });
        let mut request_record = RequestRecord::from_request(&req);
        // Include short-circuited and uninspected streams. A completed capture
        // below replaces this provisional marker, including an empty upload.
        if !req.body().is_end_stream() {
            request_record.omit_body();
        }
        let mut traffic_record = TrafficRecord::new(request_record, client_addr, server_addr);
        let mut handler = self.clone_handler();
        handler.traffic_sender = self.traffic_sender.capture();
        if let Some(app) = source_app {
            traffic_record.set_source_app(app);
        }
        let started_at = std::time::Instant::now();
        traffic_record.metadata.connection_id = connection_id;
        traffic_record.set_tls_info(tls_enabled, None);
        traffic_record.metadata.inspection_mode = Some(if tls_enabled {
            crate::InspectionMode::HttpsMitm
        } else {
            crate::InspectionMode::Http
        });
        traffic_record.set_http_version(&req.version());

        let mut timing = crate::timing::Exchange::new(started_at);
        let result = handler
            .handle_request_inner(
                req,
                &mut traffic_record,
                &mut timing,
                tls_enabled,
                upgrade
                    .as_ref()
                    .map(|(key, protocols, _)| (key.as_str(), protocols.as_slice())),
            )
            .await;

        let mut response = match result {
            Ok(response) => {
                if traffic_record.response.is_none() {
                    let response_record = ResponseRecord::from_response(&response);
                    traffic_record.set_response(response_record);
                }

                let upload = traffic_record.request.content_length.unwrap_or(0);
                crate::metrics::add_upload(upload);
                let download = traffic_record
                    .response
                    .as_ref()
                    .and_then(|r| r.transferred_body_size(&traffic_record.request.method))
                    .unwrap_or_default();
                crate::metrics::add_download(download);

                info!(
                    target: "qianlier_proxy",
                    record_id = %traffic_record.id,
                    method = %traffic_record.request.method,
                    status = traffic_record.response.as_ref().map(|r| r.status_code).unwrap_or(0),
                    tls_enabled = tls_enabled,
                    elapsed_ms = started_at.elapsed().as_millis(),
                    "proxy.request.complete"
                );
                response
            }
            Err(e) => {
                error!(
                    target: "qianlier_proxy",
                    record_id = %traffic_record.id,
                    method = %traffic_record.request.method,
                    error = %e,
                    elapsed_ms = started_at.elapsed().as_millis(),
                    "proxy.request.failed"
                );
                traffic_record.add_tag("error".to_string());
                let status = StatusCode::from(e);
                let response = self.synthetic_error_response(status);
                traffic_record.set_response(ResponseRecord::from_response(&response));
                response
            }
        };

        timing.finish(&mut traffic_record, &handler.traffic_sender);
        if let Some((key, protocols, client)) = upgrade
            && response.status() == StatusCode::SWITCHING_PROTOCOLS
            && ws_upgrade::accepted(response.headers(), &key)
        {
            let upstream = hyper::upgrade::on(&mut response);
            let inspect = self.config.capture_body
                && self.config.max_body_capture_size > 0
                && !response
                    .headers()
                    .contains_key(http::header::SEC_WEBSOCKET_EXTENSIONS)
                && ws_upgrade::protocol_agreed(response.headers(), &protocols);
            // Publish the handshake first, then replace that same ID on close.
            // Extensions may change framing, so leave those streams opaque.
            let capture = inspect.then(|| {
                (
                    traffic_record.clone(),
                    self.config.max_body_capture_size,
                    handler.traffic_sender.clone(),
                )
            });
            handler.record_traffic(traffic_record);
            tokio::spawn(ws_upgrade::relay(client, upstream, capture));
        } else {
            handler.record_traffic(traffic_record);
        }

        Ok(response)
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

        // Snapshot authorization once per CONNECT. Existing tunnels keep their decision.
        let cert_cache = self
            .cert_cache
            .clone()
            .filter(|_| self.mitm_policy.should_decrypt(&authority));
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
            request_scripts: self.request_scripts.clone(),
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
        timing: &mut crate::timing::Exchange,
        tls_enabled: bool,
        upgrade_key: Option<(&str, &[String])>,
    ) -> ProxyResult<Response<ResponseBody>> {
        let mut method = req.method().clone();
        let mut uri = req.uri().clone();
        let mut method_str = method.to_string();
        let mut uri_str = uri.to_string();
        let version = req.version();
        let mut headers = req.headers().clone();
        let mut breakpoint_body = None;
        // Leave the normal forwarding path alone when no script or pause
        // needs the original absolute target.
        let original_target = || {
            self.build_target_uri(
                req.uri(),
                tls_enabled,
                req.headers()
                    .get(http::header::HOST)
                    .and_then(|v| v.to_str().ok()),
            )
        };
        let mut selected = None;
        let mut paused = false;
        let upload_empty = req.body().is_end_stream();

        // === BREAKPOINT REQUEST ===
        {
            let rule_id = {
                let engine = self.breakpoint_engine.lock().unwrap();
                engine
                    .should_break(&method_str, &uri_str, BreakpointPhase::Request)
                    .map(|rule| rule.id.clone())
            };
            if let Some(rule_id) = rule_id {
                paused = true;
                let original = original_target()?;
                traffic_record.add_tag("breakpoint-request".to_string());
                info!(
                    target: "qianlier_proxy",
                    rule_id = %rule_id,
                    method = %method_str,
                    "proxy.breakpoint.request_hit"
                );
                let pause_at = timing.now();
                let decision = self
                    .breakpoint_coordinator
                    .pause(BreakpointHit {
                        id: String::new(),
                        rule_id,
                        phase: BreakpointPhase::Request,
                        message: BreakpointMessage {
                            method: method_str.clone(),
                            url: original.to_string(),
                            status: None,
                            headers: header_map_to_values(&headers),
                            body: None,
                        },
                    })
                    .await;
                timing.data.request_pause = Some(timing.span(pause_at));
                match decision {
                    BreakpointDecision::Forward => {}
                    BreakpointDecision::Script { script } => selected = Some((*script, original)),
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

        // A request pause owns the decision, including explicit unmodified forward.
        if !paused && !self.request_scripts.is_empty() {
            let original = original_target()?;
            let absolute = original.to_string();
            selected = self
                .request_scripts
                .iter()
                .find(|s| s.matches(&method_str, &absolute))
                .map(|s| (s.clone(), original));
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
            reset_framing(&mut headers);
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
                    rules = matched.len(),
                    "proxy.rewrite.request_applied"
                );
            }
            let replace = matched
                .iter()
                .flat_map(|rule| &rule.actions)
                .any(|action| matches!(action, crate::RewriteAction::SetBody { .. }));
            engine.apply_request(
                &method_str,
                &uri_str,
                &mut headers,
                &mut target_uri,
                &mut body_data,
            );
            if replace {
                reset_framing(&mut headers);
            }
        }

        if self.no_cache_enabled {
            apply_no_caching(&method_str, &mut headers);
        }

        if self.config.capture_body {
            headers.insert(
                http::header::ACCEPT_ENCODING,
                http::HeaderValue::from_static("identity"),
            );
        }

        if let Some((script, original)) = selected {
            let slot = self.request_scripts.iter().position(|s| s == &script);
            let blocked = |failure: Failure, record: &mut TrafficRecord| {
                let id = slot
                    .map(|i| (i + 1).to_string())
                    .unwrap_or_else(|| "manual".into());
                record.add_tag(format!("script-{id}-{failure:?}"));
                let mut response = Response::new(ResponseBody::from_string(format!(
                    "Request script {id} · {failure:?}"
                )));
                *response.status_mut() = StatusCode::UNPROCESSABLE_ENTITY;
                Ok(response)
            };
            // Never run on a different origin selected by Map/Rewrite/DNS, or
            // on a handshake or a raw absolute HTTPS URI outside the MITM gate.
            if target_uri != original
                || headers.contains_key(http::header::UPGRADE)
                || (original.scheme_str() == Some("https")
                    && (!tls_enabled
                        || !original
                            .host()
                            .is_some_and(|h| self.mitm_policy.should_decrypt(h))))
            {
                return blocked(Failure::Unsupported, traffic_record);
            }
            if body_data.is_none() && upload_empty {
                body_data = Some(Vec::new());
            }
            // A script may still edit the envelope of an opaque upload.
            let opaque = if body_data
                .as_ref()
                .is_some_and(|data| data.len() > self.config.max_body_capture_size)
                && script.destination.is_empty()
            {
                body_data.take()
            } else {
                None
            };
            let message = Message {
                method,
                uri: target_uri,
                headers,
                body: body_data,
            };
            let next = match message.apply(script).await {
                Ok(next) => next,
                Err(failure) => return blocked(failure, traffic_record),
            };
            let port = next
                .uri
                .port_u16()
                .unwrap_or(if next.uri.scheme_str() == Some("https") {
                    443
                } else {
                    80
                });
            if (self.config.http_port == Some(port) || self.config.https_port == Some(port))
                || self
                    .config
                    .listen_sockets
                    .iter()
                    .any(|addr| addr.port() == port)
            {
                return blocked(Failure::Destination, traffic_record);
            }
            method = next.method;
            target_uri = next.uri;
            headers = next.headers;
            body_data = next.body.or(opaque);
            traffic_record.add_tag("request-script".into());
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

        let websocket = upgrade_key
            .filter(|(key, offered)| {
                ws_upgrade::offer(&method, version, &headers).as_deref() == Some(*key)
                    && ws_upgrade::protocols(&headers) == *offered
            })
            .map(|(key, _)| key);
        if websocket.is_some() {
            forward_req = forward_req
                .header(http::header::CONNECTION, "Upgrade")
                .header(http::header::UPGRADE, "websocket");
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
            let delay_at = timing.now();
            tokio::time::sleep(upload_delay).await;
            timing.data.upload_delay = Some(timing.span(delay_at));
        }

        let response = timing
            .request(&self.forwarder, forward_req)
            .await
            .map_err(|e| ProxyError::FailedToGetResponseFromBackend(e.to_string()))?;

        if empty_stream.is_some_and(|empty| empty.load(std::sync::atomic::Ordering::Acquire)) {
            traffic_record.request.set_body(BodyRecord::empty());
        }

        let switched = response.status() == StatusCode::SWITCHING_PROTOCOLS
            && response.version() == http::Version::HTTP_11;
        let negotiated =
            switched && websocket.is_some_and(|key| ws_upgrade::accepted(response.headers(), key));
        let protocol = response
            .headers()
            .get_all(http::header::SEC_WEBSOCKET_PROTOCOL)
            .iter()
            .cloned()
            .collect::<Vec<_>>();
        let extensions = response
            .headers()
            .get_all(http::header::SEC_WEBSOCKET_EXTENSIONS)
            .iter()
            .cloned()
            .collect::<Vec<_>>();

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
            let delay_at = timing.now();
            tokio::time::sleep(download_delay).await;
            timing.data.download_delay = Some(timing.span(delay_at));
        }

        // Header/status actions operate on parts alone. SetBody is an explicit
        // replacement, so it never needs to collect the upstream payload.
        let (mut parts, mut body) = response.into_parts();
        {
            let engine = self.rewrite_engine.lock().unwrap();
            let matched = engine.find_matching(&method_str, &uri_str);
            if !matched.is_empty() {
                let replace = matched
                    .iter()
                    .flat_map(|rule| &rule.actions)
                    .any(|action| matches!(action, crate::RewriteAction::SetBody { .. }));
                let mut replacement = Vec::new();
                engine.apply_response(
                    &method_str,
                    &uri_str,
                    &mut parts.status,
                    &mut parts.headers,
                    &mut replacement,
                );
                if replace {
                    reset_framing(&mut parts.headers);
                    body = ResponseBody::from_bytes(Bytes::from(replacement));
                }
                info!(target: "qianlier_proxy", method = %method_str, "proxy.rewrite.response_applied");
            }
        }

        // === BREAKPOINT RESPONSE ===
        let rule_id = {
            let engine = self.breakpoint_engine.lock().unwrap();
            engine
                .should_break(&method_str, &uri_str, BreakpointPhase::Response)
                .map(|rule| rule.id.clone())
        };
        let mut response = if self.config.capture_body || rule_id.is_some() {
            let mut payload = match body {
                ResponseBody::Incoming(body) => Self::buffer_incoming(body).await?,
                ResponseBody::Boxed(body) => Self::buffer_incoming(body).await?,
                ResponseBody::Streamed(body) => ForwardBody::Streaming(body.boxed()),
                ResponseBody::Empty => ForwardBody::Buffered(Vec::new()),
            };
            if let Some(rule_id) = rule_id {
                traffic_record.add_tag("breakpoint-response".to_string());
                let text = parts
                    .headers
                    .get(http::header::CONTENT_TYPE)
                    .is_none_or(|value| {
                        value
                            .to_str()
                            .is_ok_and(crate::record::is_text_content_type)
                    });
                let preview = match &payload {
                    ForwardBody::Buffered(bytes)
                        if bytes.len() <= crate::MAX_BODY_CAPTURE_SIZE
                            && (text || bytes.is_empty()) =>
                    {
                        std::str::from_utf8(bytes).ok().map(str::to_owned)
                    }
                    _ => None,
                };
                let pause_at = timing.now();
                let decision = self
                    .breakpoint_coordinator
                    .pause(BreakpointHit {
                        id: String::new(),
                        rule_id,
                        phase: BreakpointPhase::Response,
                        message: BreakpointMessage {
                            method: method_str,
                            url: uri_str,
                            status: Some(parts.status.as_u16()),
                            headers: header_map_to_values(&parts.headers),
                            body: preview,
                        },
                    })
                    .await;
                timing.data.response_pause = Some(timing.span(pause_at));
                match decision {
                    BreakpointDecision::Forward => {}
                    BreakpointDecision::ReplaceAndForward { message } => {
                        parts.status = StatusCode::from_u16(message.status.unwrap_or(200))
                            .map_err(|error| {
                                ProxyError::FailedToGenerateUpstreamRequest(error.to_string())
                            })?;
                        parts.headers = values_to_header_map(&message.headers);
                        reset_framing(&mut parts.headers);
                        payload =
                            ForwardBody::Buffered(message.body.unwrap_or_default().into_bytes());
                    }
                    BreakpointDecision::Abort | BreakpointDecision::Script { .. } => {
                        parts.status = StatusCode::BAD_GATEWAY;
                        parts.headers.clear();
                        payload = ForwardBody::Buffered(b"Response aborted by breakpoint".to_vec());
                    }
                }
            }
            // Record the final response only. A resumed stream must never be
            // collected a second time, including after breakpoint approval.
            let mut record = ResponseRecord::from_parts(parts.status, &parts.headers);
            let body = match payload {
                ForwardBody::Buffered(data) => {
                    if self.config.capture_body {
                        record.content_length.get_or_insert(data.len() as u64);
                        record.set_body(BodyRecord::from_bytes(
                            &data,
                            self.config.max_body_capture_size,
                            record.content_type.as_deref(),
                        ));
                    }
                    ResponseBody::from_bytes(Bytes::from(data))
                }
                ForwardBody::Streaming(stream) => {
                    record.body_omitted = true;
                    ResponseBody::boxed(stream)
                }
            };
            traffic_record.set_response(record);
            Response::from_parts(parts, body)
        } else {
            traffic_record.set_response(ResponseRecord::from_parts(parts.status, &parts.headers));
            Response::from_parts(parts, body)
        };

        if response.status() == StatusCode::SWITCHING_PROTOCOLS
            && (!negotiated
                || !websocket.is_some_and(|key| ws_upgrade::accepted(response.headers(), key))
                || !protocol.iter().eq(response
                    .headers()
                    .get_all(http::header::SEC_WEBSOCKET_PROTOCOL)
                    .iter())
                || !extensions.iter().eq(response
                    .headers()
                    .get_all(http::header::SEC_WEBSOCKET_EXTENSIONS)
                    .iter()))
        {
            traffic_record.response = None;
            return Err(ProxyError::FailedToUpgrade(
                "Unnegotiated WebSocket response".into(),
            ));
        }

        response.headers_mut().insert(
            http::header::SERVER,
            http::HeaderValue::from_static(RESPONSE_HEADER_SERVER),
        );

        Ok(response)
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
                debug!(target: "qianlier_proxy", route = "/cert", "proxy.local.certificate");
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
    async fn buffer_incoming(
        mut body: impl hyper::body::Body<Data = Bytes, Error = hyper::Error>
        + Send
        + Sync
        + Unpin
        + 'static,
    ) -> ProxyResult<ForwardBody> {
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

pub(crate) fn is_hop_by_hop_header(name: &str) -> bool {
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

fn reset_framing(headers: &mut http::HeaderMap) {
    headers.remove(http::header::CONTENT_LENGTH);
    headers.remove(http::header::TRANSFER_ENCODING);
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
    traffic_sender: Option<crate::record::TrafficRecordSender>,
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
        self.traffic_sender = Some(crate::record::TrafficRecordSender::legacy(sender));
        self
    }

    pub fn stamped_traffic_sender(mut self, sender: crate::record::TrafficRecordSender) -> Self {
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

        let request_scripts = self
            .policy
            .request_scripts
            .iter()
            .filter(|s| s.automatic)
            .cloned()
            .collect();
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
            request_scripts,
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
        "The root CA has not been generated yet. Add the exact host in Qianlier → Settings → Connection and restart the proxy, then reload this page. Only listed hosts with matching SNI can be inspected.",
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

    #[tokio::test]
    async fn script_permissions_body_formats_and_origin_boundaries() {
        let mut script = RequestScript {
            name: "local".into(),
            url_pattern: "https://example.test/v1/*".into(),
            source: r#"
                if (request.hasBodyAccess || request.headers.get("Authorization") ||
                    typeof fetch !== "undefined" || typeof require !== "undefined" ||
                    typeof process !== "undefined" || typeof std !== "undefined") throw Error();
                request.headers = [["X-List","1"],["x-list","2"]];
                request.query.set("page","你好");
            "#
            .into(),
            ..Default::default()
        };
        let message = || Message {
            method: http::Method::POST,
            uri: "https://example.test/v1/item?a=%20&page=1&page=2"
                .parse()
                .unwrap(),
            headers: [
                (
                    http::header::AUTHORIZATION,
                    http::HeaderValue::from_static("private"),
                ),
                (
                    http::header::CONTENT_LENGTH,
                    http::HeaderValue::from_static("7"),
                ),
            ]
            .into_iter()
            .collect(),
            body: Some(br#"{"a":1}"#.to_vec()),
        };
        let out = message().apply(script.clone()).await.unwrap();
        assert_eq!(out.headers["authorization"], "private");
        assert_eq!(out.headers.get_all("x-list").iter().count(), 2);
        assert_eq!(out.uri.query(), Some("a=%20&page=%E4%BD%A0%E5%A5%BD"));
        assert_eq!(out.body, message().body);
        for source in [
            "request.headers.set('Authorization','new')",
            "request.query.set('token','new')",
            "request.text='changed'",
            "request.method='CONNECT'",
            "request.path='bad'",
            "request.headers.append('x','a\\r\\nInjected: yes')",
            "request.query=[['a',false]]",
            "Promise.reject('private')",
            "return {bad:true}",
            "request.headers.set('x','a'.repeat(40000))",
            "new ArrayBuffer(20*1024*1024)",
            "request.url='http://example.test/v1/'",
        ] {
            script.source = source.into();
            assert!(message().apply(script.clone()).await.is_err(), "{source}");
        }
        script.source = "request.path='/ok';\nthrow Error('hidden')".into();
        assert_eq!(
            message().apply(script.clone()).await.err(),
            Some(Failure::Line(2))
        );
        script.sensitive = true;
        script.source = "request.json={...request.json,b:2}".into();
        let out = message().apply(script.clone()).await.unwrap();
        assert_eq!(out.headers["content-length"], "13");
        assert_eq!(out.body.unwrap(), br#"{"a":1,"b":2}"#);
        script.source = "request.form=[['a','1'],['a','2']]; request.form.append('a','3 4')".into();
        assert_eq!(
            message().apply(script.clone()).await.unwrap().body.unwrap(),
            b"a=1&a=2&a=3+4"
        );
        script.source = "request.bytes=new Uint8Array([0,255,128])".into();
        assert_eq!(
            message().apply(script.clone()).await.unwrap().body.unwrap(),
            [0, 255, 128]
        );
        let mut encoded = message();
        encoded.headers.insert(
            http::header::CONTENT_ENCODING,
            http::HeaderValue::from_static("gzip"),
        );
        assert!(encoded.apply(script.clone()).await.is_err());
        let mut stream = message();
        stream.body = None;
        assert!(stream.apply(script.clone()).await.is_err());
        script.destination = "https://staging.test:8443".into();
        assert_eq!(script.validate(), Err(Failure::Destination));
        script.sensitive = false;
        script.source = "request.path='/debug'".into();
        let out = message().apply(script).await.unwrap();
        assert_eq!(out.uri, "https://staging.test:8443/debug");
        assert!(out.headers.is_empty() && out.body.unwrap().is_empty());
    }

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
