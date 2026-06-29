use async_trait::async_trait;
use http::{Request, Response as HttpResponse};
use std::collections::HashMap;
use std::sync::Arc;

use crate::body::{RequestBody, ResponseBody};
use crate::error::ProxyResult;
use crate::forwarder::{ForwardRequest, HttpsForwarder};
use crate::pipeline::middleware::Pipeline;
use crate::transport::connector::UpstreamConnector;
use crate::types::body::ProxyBody;
use crate::types::request::ProxyRequest;
use crate::types::response::ProxyResponse;
use crate::types::version::ProtocolVersion;

use super::handler::ProtocolHandler;

/// HTTP/1.1 protocol handler — forwards proxy requests using Hyper
pub struct Http1Handler {
    forwarder: Arc<HttpsForwarder>,
}

impl Http1Handler {
    pub fn new(forwarder: Arc<HttpsForwarder>) -> Self {
        Self { forwarder }
    }

    fn to_hyper_request(&self, req: ProxyRequest) -> ProxyResult<Request<RequestBody>> {
        let uri = req
            .uri
            .parse::<http::Uri>()
            .map_err(|e| crate::error::ProxyError::InvalidUri(e.to_string()))?;

        let method = req
            .method
            .parse::<http::Method>()
            .map_err(|e| crate::error::ProxyError::InvalidUri(e.to_string()))?;

        let mut builder = Request::builder().method(method).uri(uri);

        for (key, values) in &req.headers {
            let header_name: http::HeaderName = key.parse()?;
            for v in values {
                builder = builder.header(&header_name, v.as_str());
            }
        }

        let body = match req.body {
            Some(ProxyBody::Text(s)) => {
                RequestBody::Boxed(crate::body::full(s.into_bytes().into()))
            }
            Some(ProxyBody::Binary(b)) => RequestBody::Boxed(crate::body::full(b.into())),
            Some(ProxyBody::Base64(_)) => RequestBody::Empty,
            _ => RequestBody::Empty,
        };

        builder.body(body).map_err(|e| e.into())
    }

    fn from_hyper_response(resp: HttpResponse<ResponseBody>) -> ProxyResponse {
        // NOTE: Response body is intentionally dropped here.
        // Body capture is handled separately by the BodyCaptureMiddleware
        // in the pipeline. This keeps the protocol handler focused on forwarding.
        let status_code = resp.status().as_u16();
        let status_text = resp
            .status()
            .canonical_reason()
            .unwrap_or("Unknown")
            .to_string();

        let mut headers: HashMap<String, Vec<String>> = HashMap::new();
        for (name, value) in resp.headers() {
            let key = name.as_str().to_string();
            if let Ok(v) = value.to_str() {
                headers.entry(key).or_default().push(v.to_string());
            }
        }

        ProxyResponse {
            status_code,
            status_text,
            headers,
            body: None,
        }
    }
}

#[async_trait]
impl ProtocolHandler for Http1Handler {
    fn accepts(&self, req: &ProxyRequest) -> bool {
        !req.is_connect && !matches!(req.version, ProtocolVersion::Http3)
    }

    async fn handle(
        &self,
        req: ProxyRequest,
        _pipeline: &Pipeline,
        _connector: &dyn UpstreamConnector,
    ) -> ProxyResult<ProxyResponse> {
        let hyper_req = self.to_hyper_request(req)?;
        let hyper_resp = self.forwarder.request(hyper_req).await?;
        Ok(Self::from_hyper_response(hyper_resp))
    }

    fn protocol_name(&self) -> &'static str {
        "HTTP/1.1"
    }

    fn default_port(&self) -> u16 {
        80
    }
}
