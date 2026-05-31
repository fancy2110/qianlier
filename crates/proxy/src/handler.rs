use crate::body::{RequestBody, ResponseBody};
use crate::breakpoint::{BreakpointEngine, BreakpointPhase};
use crate::ca::CertCache;
use crate::config::ProxyConfig;
use crate::constants::RESPONSE_HEADER_SERVER;
use crate::dns_spoof::DnsSpoofEngine;
use crate::error::{ProxyError, ProxyResult};
use crate::forwarder::{ForwardRequest, HttpsForwarder};
use crate::map::MapEngine;
use crate::no_cache::apply_no_caching;
use crate::record::{
    current_timestamp_millis, BodyRecord, RequestRecord, ResponseRecord, TrafficRecord,
};
use crate::rewrite::RewriteEngine;
use crate::throttle::ThrottleEngine;
use bytes::Bytes;
use http::{Request, Response, StatusCode, Uri};
use http_body_util::BodyExt;
use hyper::body::Incoming;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::mpsc;
use tracing::{debug, error, warn};

use crate::tunnel;

pub struct HttpMessageHandler {
    config: Arc<ProxyConfig>,
    forwarder: Arc<HttpsForwarder>,
    traffic_sender: mpsc::UnboundedSender<TrafficRecord>,
    cert_cache: Option<Arc<CertCache>>,
    breakpoint_engine: Arc<std::sync::Mutex<BreakpointEngine>>,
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
            cert_cache: None,
            breakpoint_engine: Arc::new(std::sync::Mutex::new(BreakpointEngine::new())),
            rewrite_engine: Arc::new(std::sync::Mutex::new(RewriteEngine::new())),
            throttle_engine: Arc::new(std::sync::Mutex::new(ThrottleEngine::new())),
            dns_engine: Arc::new(std::sync::Mutex::new(DnsSpoofEngine::load())),
            map_engine: Arc::new(std::sync::Mutex::new(MapEngine::load())),
            no_cache_enabled: false,
        }
    }

    pub fn with_cert_cache(mut self, cert_cache: Arc<CertCache>) -> Self {
        self.cert_cache = Some(cert_cache);
        self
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

    pub async fn handle_request(
        &self,
        req: Request<Incoming>,
        client_addr: SocketAddr,
        server_addr: SocketAddr,
        tls_enabled: bool,
    ) -> ProxyResult<Response<ResponseBody>> {
        if req.method() == http::Method::CONNECT {
            return self.handle_connect(req, client_addr, server_addr).await;
        }
        let request_record = RequestRecord::from_request(&req);
        let mut traffic_record = TrafficRecord::new(request_record, client_addr, server_addr);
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
                let response_record = ResponseRecord::from_response(response);
                traffic_record.set_response(response_record);

                let upload = traffic_record.request.content_length.unwrap_or(0);
                crate::metrics::add_upload(upload);
                crate::metrics::add_download(cl);

                debug!(
                    "Request handled: {} {} -> {}",
                    traffic_record.request.method,
                    traffic_record.request.uri,
                    traffic_record
                        .response
                        .as_ref()
                        .map(|r| r.status_code)
                        .unwrap_or(0)
                );
            }
            Err(e) => {
                error!(
                    "Request failed: {} {} - {}",
                    traffic_record.request.method, traffic_record.request.uri, e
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
    ) -> ProxyResult<Response<ResponseBody>> {
        if let Some(ref cert_cache) = self.cert_cache {
            let result = tunnel::handle_connect_tunnel(
                req,
                client_addr,
                server_addr,
                cert_cache.clone(),
                Arc::new(self.clone_handler()),
                self.traffic_sender.clone(),
            )
            .await;

            match result {
                Ok(response) => {
                    let (parts, body) = response.into_parts();
                    let bytes = body
                        .collect()
                        .await
                        .map(|b| b.to_bytes())
                        .unwrap_or_default();
                    let resp_body = ResponseBody::from_bytes(bytes);
                    Ok(Response::from_parts(parts, resp_body))
                }
                Err(e) => Err(ProxyError::FailedToTlsHandshake(format!(
                    "CONNECT tunnel error: {}",
                    e
                ))),
            }
        } else {
            warn!("CONNECT received but no cert cache configured");
            let resp = Response::builder()
                .status(StatusCode::NOT_IMPLEMENTED)
                .body(ResponseBody::from_string(
                    "CONNECT tunneling not configured".to_string(),
                ))
                .unwrap();
            Ok(resp)
        }
    }

    fn clone_handler(&self) -> Self {
        Self {
            config: self.config.clone(),
            forwarder: self.forwarder.clone(),
            traffic_sender: self.traffic_sender.clone(),
            cert_cache: self.cert_cache.clone(),
            breakpoint_engine: self.breakpoint_engine.clone(),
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
        let method = req.method().clone();
        let uri = req.uri().clone();
        let method_str = method.to_string();
        let uri_str = uri.to_string();
        let version = req.version();
        let headers = req.headers().clone();

        {
            let engine = self.breakpoint_engine.lock().unwrap();
            if engine
                .should_break(&method_str, &uri_str, BreakpointPhase::Request)
                .is_some()
            {
                traffic_record.add_tag("breakpoint-request".to_string());
                debug!("Breakpoint hit for request: {} {}", method_str, uri_str);
            }
        }

        {
            let engine = self.rewrite_engine.lock().unwrap();
            if !engine.find_matching(&method_str, &uri_str).is_empty() {
                traffic_record.add_tag("rewritten".to_string());
                debug!("Rewrite matched for request: {} {}", method_str, uri_str);
            }
        }

        let host_hdr = headers
            .get(http::header::HOST)
            .and_then(|v| v.to_str().ok());
        let mut target_uri = self.build_target_uri(&uri, tls_enabled, host_hdr)?;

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
                debug!("DNS spoofing: {} -> {}", host, spoofed_ip);
                target_uri = new_uri_str.parse().unwrap_or(target_uri);
            }
        }

        {
            let target_host = target_uri.host().unwrap_or("");
            let target_port = target_uri.port_u16().unwrap_or(80);
            if (target_host == "127.0.0.1" || target_host == "localhost")
                && target_port == self.config.http_port.unwrap_or(8080)
            {
                let resp = Response::builder()
                    .status(StatusCode::OK)
                    .header(http::header::CONTENT_TYPE, "text/html; charset=utf-8")
                    .body(ResponseBody::from_string(
                        "<html><body style=\"font-family:sans-serif;padding:2em\"><h1>Qianlier Proxy</h1><p>Proxy server is running on 127.0.0.1</p></body></html>".to_string(),
                    ))
                    .unwrap();
                return Ok(resp);
            }
        }

        debug!("Forwarding request: {} {} -> {}", method, uri, target_uri);

        let (body_data, request_body) = if self.config.capture_body {
            self.capture_request_body(req.into_body()).await?
        } else {
            (None, RequestBody::incoming(req.into_body()))
        };

        if let Some(body_data) = body_data {
            let content_type = traffic_record.request.content_type.as_deref();
            let body_record =
                BodyRecord::from_bytes(&body_data, self.config.max_body_capture_size, content_type);
            traffic_record.request.set_body(body_record);
        }

        let mut forward_req = Request::builder()
            .method(&method)
            .uri(&target_uri)
            .version(version);

        let mut headers = headers.clone();
        if self.no_cache_enabled {
            apply_no_caching(&method_str, &mut headers);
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
            tokio::time::sleep(upload_delay).await;
        }

        traffic_record.set_request_time(current_timestamp_millis());

        let response = self
            .forwarder
            .request(forward_req)
            .await
            .map_err(|e| ProxyError::FailedToGetResponseFromBackend(e.to_string()))?;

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
            tokio::time::sleep(download_delay).await;
        }

        let mut response = self.process_response(response, traffic_record).await?;

        {
            let engine = self.breakpoint_engine.lock().unwrap();
            if engine
                .should_break(&method_str, &uri_str, BreakpointPhase::Response)
                .is_some()
            {
                traffic_record.add_tag("breakpoint-response".to_string());
                debug!("Breakpoint hit for response: {} {}", method_str, uri_str);
            }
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
        _tls_enabled: bool,
        host_header: Option<&str>,
    ) -> ProxyResult<Uri> {
        let uri_str = original_uri.to_string();

        if uri_str.starts_with("http://") || uri_str.starts_with("https://") {
            return Ok(original_uri.clone());
        }

        let host = original_uri
            .host()
            .or_else(|| host_header.and_then(|h| h.split(':').next()))
            .ok_or_else(|| ProxyError::InvalidUri("Missing host in URI".to_string()))?;

        let scheme = original_uri.scheme_str().unwrap_or("http");
        let port = original_uri.port_u16();
        let path_and_query = original_uri
            .path_and_query()
            .map(|pq| pq.as_str())
            .unwrap_or("/");

        let uri_string = if let Some(port) = port {
            format!("{}://{}:{}{}", scheme, host, port, path_and_query)
        } else {
            format!("{}://{}{}", scheme, host, path_and_query)
        };

        uri_string
            .parse::<Uri>()
            .map_err(|e| ProxyError::InvalidUri(e.to_string()))
    }

    async fn capture_request_body(
        &self,
        body: Incoming,
    ) -> ProxyResult<(Option<Vec<u8>>, RequestBody)> {
        let collected = body
            .collect()
            .await
            .map_err(|e| ProxyError::HyperBodyManipulationError(e.to_string()))?;

        let bytes = collected.to_bytes();
        let data = bytes.to_vec();

        let captured = if data.len() > self.config.max_body_capture_size {
            Some(data[..self.config.max_body_capture_size].to_vec())
        } else {
            Some(data.clone())
        };

        let new_body = RequestBody::from(Bytes::from(data));

        Ok((captured, new_body))
    }

    async fn process_response(
        &self,
        response: Response<ResponseBody>,
        traffic_record: &mut TrafficRecord,
    ) -> ProxyResult<Response<ResponseBody>> {
        if !self.config.capture_body {
            return Ok(response);
        }

        let (parts, body) = response.into_parts();
        let content_type = parts
            .headers
            .get(http::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(String::from);

        let body_bytes = match body {
            ResponseBody::Incoming(incoming) => {
                let collected = incoming
                    .collect()
                    .await
                    .map_err(|e| ProxyError::HyperBodyManipulationError(e.to_string()))?;
                collected.to_bytes().to_vec()
            }
            ResponseBody::Boxed(boxed) => {
                let collected = boxed
                    .collect()
                    .await
                    .map_err(|e| ProxyError::HyperBodyManipulationError(e.to_string()))?;
                collected.to_bytes().to_vec()
            }
            ResponseBody::Streamed(_) => {
                return Ok(Response::from_parts(parts, ResponseBody::Empty));
            }
            ResponseBody::Empty => Vec::new(),
        };

        if let Some(ref mut response_record) = traffic_record.response {
            let body_record = BodyRecord::from_bytes(
                &body_bytes,
                self.config.max_body_capture_size,
                content_type.as_deref(),
            );
            response_record.set_body(body_record);
        }

        let new_body = ResponseBody::from_bytes(Bytes::from(body_bytes));
        Ok(Response::from_parts(parts, new_body))
    }

    fn record_traffic(&self, record: TrafficRecord) {
        if let Err(e) = self.traffic_sender.send(record) {
            warn!("Failed to send traffic record: {}", e);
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

pub struct HttpMessageHandlerBuilder {
    config: Option<Arc<ProxyConfig>>,
    forwarder: Option<Arc<HttpsForwarder>>,
    traffic_sender: Option<mpsc::UnboundedSender<TrafficRecord>>,
    cert_cache: Option<Arc<CertCache>>,
    throttle_engine: Option<Arc<std::sync::Mutex<ThrottleEngine>>>,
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
            cert_cache: None,
            throttle_engine: None,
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

    pub fn cert_cache(mut self, cert_cache: Arc<CertCache>) -> Self {
        self.cert_cache = Some(cert_cache);
        self
    }

    pub fn throttle_engine(mut self, engine: Arc<std::sync::Mutex<ThrottleEngine>>) -> Self {
        self.throttle_engine = Some(engine);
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

        Ok(HttpMessageHandler {
            config,
            forwarder,
            traffic_sender,
            cert_cache: self.cert_cache,
            breakpoint_engine: Arc::new(std::sync::Mutex::new(BreakpointEngine::new())),
            rewrite_engine: Arc::new(std::sync::Mutex::new(RewriteEngine::new())),
            throttle_engine: self
                .throttle_engine
                .unwrap_or_else(|| Arc::new(std::sync::Mutex::new(ThrottleEngine::new()))),
            dns_engine: Arc::new(std::sync::Mutex::new(DnsSpoofEngine::load())),
            map_engine: Arc::new(std::sync::Mutex::new(MapEngine::load())),
            no_cache_enabled: false,
        })
    }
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
}
