//! Deterministic local origin server.
//!
//! Scenarios name public-looking hosts (`api.example.com`), but offline runs must
//! never touch the network. The origin answers every request from the fixture
//! corpus by matching on the request path, so the proxy sees a realistic upstream
//! while the whole run stays hermetic and reproducible.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;

use anyhow::{Context, Result};
use proxy::fixtures::{FixtureBody, FixtureIngress, TrafficScenario, traffic_scenarios};

/// A canned upstream response keyed by method and request path.
struct CannedResponse {
    status: u16,
    content_type: Option<String>,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl CannedResponse {
    fn from_scenario(scenario: &TrafficScenario) -> Self {
        Self {
            status: scenario.status,
            content_type: scenario.body.content_type().map(String::from),
            headers: scenario
                .response_headers
                .iter()
                .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
                .collect(),
            body: match &scenario.body {
                FixtureBody::Empty => Vec::new(),
                other => other.bytes(),
            },
        }
    }
}

/// Handle to a running origin server.
pub struct OriginServer {
    addr: SocketAddr,
}

impl OriginServer {
    /// Address the origin listens on.
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }
}

/// Start the fixture origin on an ephemeral port.
///
/// Only HTTP-proxy scenarios are served here; `CONNECT` and tunnel scenarios use
/// their own transports. Routes are keyed by `(method, path)` because several
/// scenarios legitimately share a path with a different method or ingress.
pub async fn spawn_origin() -> Result<OriginServer> {
    let mut routes: HashMap<(String, String), CannedResponse> = HashMap::new();
    for scenario in traffic_scenarios() {
        if !matches!(scenario.ingress, FixtureIngress::HttpProxy) {
            continue;
        }
        let key = (scenario.method.to_string(), scenario.path.to_string());
        if routes
            .insert(key, CannedResponse::from_scenario(&scenario))
            .is_some()
        {
            anyhow::bail!(
                "fixture corpus has two HTTP scenarios for {} {}; keys must stay addressable",
                scenario.method,
                scenario.path
            );
        }
    }
    let routes = Arc::new(routes);

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
        .await
        .context("bind fixture origin")?;
    let addr = listener.local_addr().context("origin local addr")?;

    tokio::spawn(async move {
        loop {
            let Ok((stream, _)) = listener.accept().await else {
                break;
            };
            let routes = routes.clone();
            tokio::spawn(async move {
                let io = hyper_util::rt::TokioIo::new(stream);
                let service =
                    hyper::service::service_fn(move |req: http::Request<hyper::body::Incoming>| {
                        let routes = routes.clone();
                        async move {
                            let path = req
                                .uri()
                                .path_and_query()
                                .map(|pq| pq.as_str().to_string())
                                .unwrap_or_else(|| req.uri().path().to_string());
                            let response = build_response(&routes, req.method().as_str(), &path);
                            Ok::<_, std::convert::Infallible>(response)
                        }
                    });
                if let Err(error) = hyper_util::server::conn::auto::Builder::new(
                    hyper_util::rt::TokioExecutor::new(),
                )
                .serve_connection(io, service)
                .await
                {
                    // Client-side aborts are expected while the driver tears down.
                    eprintln!("origin connection ended: {error}");
                }
            });
        }
    });

    Ok(OriginServer { addr })
}

fn build_response(
    routes: &HashMap<(String, String), CannedResponse>,
    method: &str,
    path: &str,
) -> http::Response<http_body_util::Full<bytes::Bytes>> {
    let Some(canned) = routes.get(&(method.to_string(), path.to_string())) else {
        return http::Response::builder()
            .status(404)
            .header("content-type", "text/plain")
            .body(http_body_util::Full::new(bytes::Bytes::from_static(
                b"fixture origin: unknown path",
            )))
            .unwrap_or_else(|_| http::Response::new(http_body_util::Full::default()));
    };

    let mut builder = http::Response::builder().status(canned.status);
    if let Some(content_type) = canned.content_type.as_deref() {
        builder = builder.header("content-type", content_type);
    }
    for (name, value) in &canned.headers {
        builder = builder.header(name.as_str(), value.as_str());
    }

    builder
        .body(http_body_util::Full::new(bytes::Bytes::from(
            canned.body.clone(),
        )))
        .unwrap_or_else(|_| http::Response::new(http_body_util::Full::default()))
}
