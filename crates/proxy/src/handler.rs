use crate::body::{RequestBody, ResponseBody};
use crate::config::ProxyConfig;
use crate::constants::RESPONSE_HEADER_SERVER;
use crate::error::{ProxyError, ProxyResult};
use crate::forwarder::{ForwardRequest, HttpsForwarder};
use crate::record::{BodyRecord, RequestRecord, ResponseRecord, TrafficRecord};
use bytes::Bytes;
use http::{Request, Response, StatusCode, Uri};
use http_body_util::BodyExt;
use hyper::body::Incoming;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::sync::mpsc;
use tracing::{debug, error, warn};

#[cfg(feature = "cache")]
use crate::cache::{build_cache_key, is_cacheable, InMemoryCache};

pub struct HttpMessageHandler {
    config: Arc<ProxyConfig>,
    forwarder: Arc<HttpsForwarder>,
    traffic_sender: mpsc::UnboundedSender<TrafficRecord>,
    #[cfg(feature = "cache")]
    cache: Option<Arc<InMemoryCache>>,
}

impl HttpMessageHandler {
    pub fn new(
        config: Arc<ProxyConfig>,
        forwarder: Arc<HttpsForwarder>,
        traffic_sender: mpsc::UnboundedSender<TrafficRecord>,
    ) -> Self {
        #[cfg(feature = "cache")]
        let cache = if config.cache_config.enabled {
            Some(Arc::new(InMemoryCache::new(config.cache_config.clone())))
        } else {
            None
        };

        Self {
            config,
            forwarder,
            traffic_sender,
            #[cfg(feature = "cache")]
            cache,
        }
    }

    pub async fn handle_request(
        &self,
        req: Request<Incoming>,
        client_addr: SocketAddr,
        server_addr: SocketAddr,
        tls_enabled: bool,
    ) -> ProxyResult<Response<ResponseBody>> {
        let request_record = RequestRecord::from_request(&req);
        let mut traffic_record = TrafficRecord::new(request_record, client_addr, server_addr);
        traffic_record.set_tls_info(tls_enabled, None);
        traffic_record.set_http_version(&req.version());

        let result = self
            .handle_request_inner(req, &mut traffic_record, tls_enabled)
            .await;

        match &result {
            Ok(response) => {
                let response_record = ResponseRecord::from_response(response);
                traffic_record.set_response(response_record);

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

    async fn handle_request_inner(
        &self,
        req: Request<Incoming>,
        traffic_record: &mut TrafficRecord,
        tls_enabled: bool,
    ) -> ProxyResult<Response<ResponseBody>> {
        let method = req.method().clone();
        let uri = req.uri().clone();
        let version = req.version();
        let headers = req.headers().clone();

        let target_uri = self.build_target_uri(&uri, tls_enabled)?;

        let host_str = target_uri.host().unwrap_or("");
        let url_str = target_uri.to_string();

        if !self.config.filter.is_allowed(&url_str, host_str) {
            debug!(
                "Request blocked by proxy filter: host={} url={}",
                host_str, url_str
            );
            return Err(ProxyError::RequestBlocked(format!(
                "host={} url={}",
                host_str, url_str
            )));
        }

        // Check cache
        #[cfg(feature = "cache")]
        if let Some(cache) = &self.cache {
            let cache_key = format!("{}:{}", method, target_uri);
            if let Some(cached_entry) = cache.get(&cache_key) {
                debug!("Cache hit for: {}", cache_key);
                let mut response = Response::builder().status(cached_entry.status);
                for (name, values) in &cached_entry.headers {
                    if let Some(value) = values.first() {
                        response = response.header(name.as_str(), value.as_str());
                    }
                }
                if let Ok(response) = response
                    .header(http::header::SERVER, RESPONSE_HEADER_SERVER)
                    .body(ResponseBody::from_bytes(cached_entry.body.clone()))
                {
                    return Ok(response);
                }
            }
        }

        // SNI consistency check
        if tls_enabled && self.config.sni_consistency {
            // In a real implementation, we would extract the SNI from the TLS handshake
            // For now, we'll simulate this by checking the Host header against the URI
            if let Some(host) = req.headers().get(http::header::HOST) {
                if let Ok(host_str) = host.to_str() {
                    if let Some(uri_host) = target_uri.host() {
                        if host_str != uri_host {
                            return Err(ProxyError::InvalidUri(format!(
                                "SNI consistency check failed: Host header '{}' does not match URI host '{}'",
                                host_str, uri_host
                            )));
                        }
                    }
                }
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
            .method(method)
            .uri(&target_uri)
            .version(version);

        for (name, value) in headers.iter() {
            if !is_hop_by_hop_header(name.as_str()) {
                forward_req = forward_req.header(name, value);
            }
        }

        let forward_req = forward_req
            .body(request_body)
            .map_err(|e| ProxyError::FailedToGenerateUpstreamRequest(e.to_string()))?;

        let response = self
            .forwarder
            .request(forward_req)
            .await
            .map_err(|e| ProxyError::FailedToGetResponseFromBackend(e.to_string()))?;

        let mut response = self.process_response(response, traffic_record).await?;

        response.headers_mut().insert(
            http::header::SERVER,
            http::HeaderValue::from_static(RESPONSE_HEADER_SERVER),
        );

        Ok(response)
    }

    fn build_target_uri(&self, original_uri: &Uri, _tls_enabled: bool) -> ProxyResult<Uri> {
        let uri_str = original_uri.to_string();

        if uri_str.starts_with("http://") || uri_str.starts_with("https://") {
            return Ok(original_uri.clone());
        }

        debug!("handle target uri {}", original_uri);
        let host = original_uri
            .host()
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

        Ok(HttpMessageHandler::new(config, forwarder, traffic_sender))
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
