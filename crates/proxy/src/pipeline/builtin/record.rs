use async_trait::async_trait;
use tokio::sync::mpsc;

use crate::error::ProxyResult;
use crate::pipeline::middleware::{Middleware, NextMiddleware, RequestContext};
use crate::record::{RequestRecord, ResponseRecord, TrafficRecord};
use crate::types::request::ProxyRequest;
use crate::types::response::ProxyResponse;

/// Records every request/response pair as a TrafficRecord
pub struct RecordMiddleware {
    traffic_sender: mpsc::UnboundedSender<TrafficRecord>,
}

impl RecordMiddleware {
    pub fn new(traffic_sender: mpsc::UnboundedSender<TrafficRecord>) -> Self {
        Self { traffic_sender }
    }
}

#[async_trait]
impl Middleware for RecordMiddleware {
    fn name(&self) -> &'static str {
        "record"
    }

    async fn handle(
        &self,
        req: ProxyRequest,
        ctx: &mut RequestContext,
        next: &dyn NextMiddleware,
    ) -> ProxyResult<ProxyResponse> {
        let response = next.call(req.clone(), ctx).await;

        let request_record = RequestRecord {
            method: req.method.clone(),
            uri: req.uri.clone(),
            scheme: req.scheme.clone(),
            host: req.host.clone(),
            path: req.path.clone(),
            query: req.query.clone(),
            headers: req.headers.clone(),
            body: None,
            content_type: None,
            content_length: None,
        };

        let mut record = TrafficRecord::new(request_record, ctx.client_addr, ctx.server_addr);

        record.metadata.tls_enabled = ctx.tls_enabled;
        record.metadata.tls_version = if ctx.tls_enabled {
            Some("TLS".to_string())
        } else {
            None
        };

        if let Ok(ref resp) = response {
            record.set_response(ResponseRecord {
                status_code: resp.status_code,
                status_text: resp.status_text.clone(),
                headers: resp.headers.clone(),
                body: None,
                content_type: None,
                content_length: None,
                body_omitted: false,
            });
        } else {
            record.add_tag("error".to_string());
        }

        if let Err(error) = self.traffic_sender.send(record) {
            tracing::warn!(
                target: "qianlier_proxy",
                %error,
                "proxy.record.middleware_send_failed"
            );
        }
        response
    }
}
