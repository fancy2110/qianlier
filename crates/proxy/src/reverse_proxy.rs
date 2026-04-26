use crate::body::{RequestBody, ResponseBody};
use crate::config::{ReverseProxyConfig, RoutingRule};
use crate::error::{ProxyError, ProxyResult};
use crate::forwarder::{ForwardRequest, HttpsForwarder, create_forwarder};
use crate::load_balance::{LoadBalance, Upstream};
use http::{Request, Response, StatusCode, Uri};
use hyper::body::Incoming;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;
use tokio::sync::RwLock;
use tracing::debug;

#[derive(Debug, Clone)]
pub struct UpstreamHealth {
    pub healthy: bool,
    pub last_check: std::time::Instant,
    pub response_time_ms: u64,
    pub consecutive_failures: u32,
}

impl Default for UpstreamHealth {
    fn default() -> Self {
        Self {
            healthy: true,
            last_check: std::time::Instant::now(),
            response_time_ms: 0,
            consecutive_failures: 0,
        }
    }
}

pub struct ReverseProxyHandler {
    config: Arc<ReverseProxyConfig>,
    forwarders: Vec<Arc<HttpsForwarder>>,
    load_balancer: Arc<RwLock<LoadBalance>>,
    health_status: Arc<RwLock<Vec<UpstreamHealth>>>,
    sticky_sessions: Arc<RwLock<HashMap<String, usize>>>,
    client_counter: Arc<AtomicUsize>,
    traffic_sender: Option<tokio::sync::mpsc::UnboundedSender<crate::record::TrafficRecord>>,
    static_file_root: PathBuf,
}

impl ReverseProxyHandler {
    pub async fn new(
        config: Arc<ReverseProxyConfig>,
        proxy_config: Arc<crate::config::ProxyConfig>,
        traffic_sender: Option<tokio::sync::mpsc::UnboundedSender<crate::record::TrafficRecord>>,
    ) -> ProxyResult<Self> {
        if config.upstreams.is_empty() && !config.default_internet_proxy {
            return Err(ProxyError::ConfigError(
                "No upstream servers configured and default internet proxy is disabled".to_string(),
            ));
        }

        let mut forwarders = Vec::new();
        for _ in 0..config.upstreams.len().max(1) {
            let forwarder = create_forwarder(&proxy_config).await?;
            forwarders.push(Arc::new(forwarder));
        }

        let num_upstreams = config.upstreams.len().max(1);
        let load_balancer = Arc::new(RwLock::new(LoadBalance::new(
            config.strategy.clone(),
            num_upstreams,
        )));

        let health_status = Arc::new(RwLock::new(
            (0..num_upstreams)
                .map(|_| UpstreamHealth::default())
                .collect(),
        ));

        let sticky_sessions = Arc::new(RwLock::new(HashMap::new()));
        let client_counter = Arc::new(AtomicUsize::new(0));

        let handler = Self {
            config,
            forwarders,
            load_balancer,
            health_status,
            sticky_sessions,
            client_counter,
            traffic_sender,
            static_file_root: PathBuf::from("."),
        };

        if let Some(interval) = handler.config.health_check_interval {
            handler.start_health_checks(interval);
        }

        Ok(handler)
    }

    fn start_health_checks(&self, interval: Duration) {
        let upstreams = self.config.upstreams.clone();
        let health_status = self.health_status.clone();
        let forwarders = self.forwarders.clone();
        let health_path = self.config.health_check_path.clone();

        tokio::spawn(async move {
            let mut interval_timer = tokio::time::interval(interval);
            loop {
                interval_timer.tick().await;
                for (i, upstream) in upstreams.iter().enumerate() {
                    if let Some(forwarder) = forwarders.get(i) {
                        let health = check_upstream_health(forwarder, upstream, &health_path).await;
                        let mut status = health_status.write().await;
                        if let Some(s) = status.get_mut(i) {
                            *s = health;
                        }
                    }
                }
            }
        });
    }

    pub async fn handle_request(
        &self,
        req: Request<Incoming>,
        client_addr: SocketAddr,
    ) -> ProxyResult<Response<ResponseBody>> {
        let path = req.uri().path().to_string();
        let upstream_index = self.select_upstream(&path, &req).await;

        if upstream_index >= self.config.upstreams.len() && !self.config.default_internet_proxy {
            return Err(ProxyError::ConfigError(
                "No available upstream servers".to_string(),
            ));
        }

        let target_upstream = if upstream_index < self.config.upstreams.len() {
            &self.config.upstreams[upstream_index]
        } else {
            &Upstream::new(
                req.uri().host().unwrap_or("localhost"),
                req.uri().port_u16().unwrap_or(80),
            )
        };

        debug!(
            "Routing request {} to upstream {}:{}",
            path, target_upstream.host, target_upstream.port
        );

        let forwarder = &self.forwarders[upstream_index.min(self.forwarders.len() - 1)];

        let forward_req = self.build_forward_request(req, target_upstream)?;
        let response = forwarder
            .request(forward_req)
            .await
            .map_err(|e| ProxyError::FailedToFetchFromUpstream(e.to_string()))?;

        Ok(response)
    }

    async fn select_upstream(&self, path: &str, req: &Request<Incoming>) -> usize {
        for rule in &self.config.routing_rules {
            if path.starts_with(&rule.path_prefix) {
                if rule.upstream_index < self.config.upstreams.len() {
                    let healthy = {
                        let status = self.health_status.read().await;
                        status
                            .get(rule.upstream_index)
                            .map(|s| s.healthy)
                            .unwrap_or(true)
                    };
                    if healthy {
                        return rule.upstream_index;
                    }
                }
            }
        }

        if self.config.strategy.to_string() == "StickyCookie" {
            if let Some(cookie) = self.extract_sticky_cookie(req) {
                let sessions = self.sticky_sessions.read().await;
                if let Some(&index) = sessions.get(&cookie) {
                    let healthy = {
                        let status = self.health_status.read().await;
                        status.get(index).map(|s| s.healthy).unwrap_or(true)
                    };
                    if healthy {
                        return index;
                    }
                }
            }

            let mut sessions = self.sticky_sessions.write().await;
            let mut lb = self.load_balancer.write().await;
            let index = lb.select();
            let client_id = format!(
                "client_{}",
                self.client_counter.fetch_add(1, Ordering::Relaxed)
            );
            sessions.insert(client_id, index);
            return index;
        }

        let mut lb = self.load_balancer.write().await;
        lb.select()
    }

    fn extract_sticky_cookie(&self, req: &Request<Incoming>) -> Option<String> {
        req.headers()
            .get(http::header::COOKIE)
            .and_then(|v| v.to_str().ok())
            .and_then(|cookie_str| {
                cookie_str
                    .split(';')
                    .map(|c| c.trim())
                    .find(|c| c.starts_with(&format!("{}=", self.config.sticky_cookie_name)))
                    .map(|c| c.split('=').nth(1).unwrap_or("").to_string())
            })
    }

    async fn add_sticky_cookie_header(&self, headers: &mut http::HeaderMap, upstream_index: usize) {
        let session_id = format!("session_{}", upstream_index);
        let cookie_value = format!(
            "{}={}; Path=/; HttpOnly",
            self.config.sticky_cookie_name, session_id
        );
        headers.insert(
            http::header::SET_COOKIE,
            http::HeaderValue::from_str(&cookie_value)
                .unwrap_or_else(|_| http::HeaderValue::from_static("")),
        );
    }

    fn build_forward_request(
        &self,
        req: Request<Incoming>,
        upstream: &Upstream,
    ) -> ProxyResult<Request<RequestBody>> {
        let uri_str = req.uri().to_string();
        let target_uri = if uri_str.starts_with("http://") || uri_str.starts_with("https://") {
            let uri = req.uri().clone();
            let authority = format!("{}:{}", upstream.host, upstream.port);
            let mut parts = uri.clone().into_parts();
            if let Some(path_and_query) = uri.path_and_query() {
                parts.scheme = Some(match uri.scheme_str() {
                    Some("https") => http::uri::Scheme::HTTPS,
                    _ => http::uri::Scheme::HTTP,
                });
                parts.authority =
                    Some(authority.parse().map_err(|e| {
                        ProxyError::InvalidUri(format!("Invalid authority: {}", e))
                    })?);
                parts.path_and_query = Some(path_and_query.clone());
            }
            Uri::from_parts(parts).map_err(|e| ProxyError::InvalidUri(e.to_string()))?
        } else {
            let scheme = if req.uri().scheme_str() == Some("https") {
                "https"
            } else {
                "http"
            };
            format!(
                "{}://{}:{}{}",
                scheme,
                upstream.host,
                upstream.port,
                req.uri()
                    .path_and_query()
                    .map(|pq| pq.as_str())
                    .unwrap_or("/")
            )
            .parse::<Uri>()
            .map_err(|e| ProxyError::InvalidUri(e.to_string()))?
        };

        let (parts, body) = req.into_parts();
        let mut builder = Request::builder()
            .method(parts.method)
            .uri(target_uri)
            .version(parts.version);

        for (name, value) in parts.headers.iter() {
            if !is_hop_by_hop_header(name.as_str()) {
                builder = builder.header(name, value);
            }
        }

        builder
            .body(RequestBody::incoming(body))
            .map_err(|e| ProxyError::FailedToGenerateUpstreamRequest(e.to_string()))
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

async fn check_upstream_health(
    forwarder: &Arc<HttpsForwarder>,
    upstream: &Upstream,
    health_path: &str,
) -> UpstreamHealth {
    let start = std::time::Instant::now();
    let uri = format!("http://{}:{}{}", upstream.host, upstream.port, health_path)
        .parse::<Uri>()
        .ok();

    if let Some(uri) = uri {
        if let Ok(req) = Request::builder()
            .method(http::Method::GET)
            .uri(&uri)
            .body(crate::body::RequestBody::Empty)
        {
            match forwarder.request(req).await {
                Ok(response) => {
                    let healthy = response.status().is_success();
                    UpstreamHealth {
                        healthy,
                        last_check: std::time::Instant::now(),
                        response_time_ms: start.elapsed().as_millis() as u64,
                        consecutive_failures: if healthy { 0 } else { 1 },
                    }
                }
                Err(_) => UpstreamHealth {
                    healthy: false,
                    last_check: std::time::Instant::now(),
                    response_time_ms: start.elapsed().as_millis() as u64,
                    consecutive_failures: 1,
                },
            }
        } else {
            UpstreamHealth {
                healthy: false,
                last_check: std::time::Instant::now(),
                response_time_ms: 0,
                consecutive_failures: 1,
            }
        }
    } else {
        UpstreamHealth {
            healthy: false,
            last_check: std::time::Instant::now(),
            response_time_ms: 0,
            consecutive_failures: 1,
        }
    }
}

pub struct StaticFileServer {
    root: PathBuf,
}

impl StaticFileServer {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub async fn serve_file(&self, path: &str) -> ProxyResult<Response<ResponseBody>> {
        let file_path = if path == "/" || path.is_empty() {
            self.root.join("index.html")
        } else {
            self.root.join(path.trim_start_matches('/'))
        };

        if !file_path.exists() {
            return Ok(Response::builder()
                .status(StatusCode::NOT_FOUND)
                .body(ResponseBody::from_string("Not Found".to_string()))
                .map_err(|e| ProxyError::FailedToGenerateUpstreamRequest(e.to_string()))?);
        }

        let content = tokio::fs::read_to_string(&file_path)
            .await
            .map_err(|e| ProxyError::FailedToGenerateUpstreamRequest(e.to_string()))?;

        let content_type = guess_content_type(&file_path);

        Response::builder()
            .status(StatusCode::OK)
            .header(http::header::CONTENT_TYPE, content_type)
            .body(ResponseBody::from_string(content))
            .map_err(|e| ProxyError::FailedToGenerateUpstreamRequest(e.to_string()))
    }
}

fn guess_content_type(path: &std::path::Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("html") | Some("htm") => "text/html",
        Some("css") => "text/css",
        Some("js") => "application/javascript",
        Some("json") => "application/json",
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("svg") => "image/svg+xml",
        Some("txt") => "text/plain",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::ProxyConfig;
    use crate::load_balance::LoadBalanceStrategy;

    #[test]
    fn test_is_hop_by_hop_header() {
        assert!(is_hop_by_hop_header("Connection"));
        assert!(is_hop_by_hop_header("Transfer-Encoding"));
        assert!(!is_hop_by_hop_header("Content-Type"));
        assert!(!is_hop_by_hop_header("Host"));
    }

    #[test]
    fn test_guess_content_type() {
        assert_eq!(
            guess_content_type(std::path::Path::new("test.html")),
            "text/html"
        );
        assert_eq!(
            guess_content_type(std::path::Path::new("style.css")),
            "text/css"
        );
        assert_eq!(
            guess_content_type(std::path::Path::new("script.js")),
            "application/javascript"
        );
        assert_eq!(
            guess_content_type(std::path::Path::new("data.json")),
            "application/json"
        );
        assert_eq!(
            guess_content_type(std::path::Path::new("image.png")),
            "image/png"
        );
        assert_eq!(
            guess_content_type(std::path::Path::new("unknown.xyz")),
            "application/octet-stream"
        );
    }

    #[test]
    fn test_static_file_server_path_resolution() {
        let server = StaticFileServer::new(PathBuf::from("/var/www"));
        assert_eq!(
            server.root.join("index.html"),
            PathBuf::from("/var/www/index.html")
        );
        assert_eq!(
            server.root.join("css/style.css"),
            PathBuf::from("/var/www/css/style.css")
        );
    }

    #[test]
    fn test_upstream_health_default() {
        let health = UpstreamHealth::default();
        assert!(health.healthy);
        assert_eq!(health.consecutive_failures, 0);
    }

    #[test]
    fn test_reverse_proxy_config_routing() {
        let config = ReverseProxyConfig {
            routing_rules: vec![RoutingRule {
                path_prefix: "/api".to_string(),
                upstream_index: 0,
            }],
            ..Default::default()
        };
        assert_eq!(config.routing_rules.len(), 1);
        assert_eq!(config.routing_rules[0].path_prefix, "/api");
    }
}
