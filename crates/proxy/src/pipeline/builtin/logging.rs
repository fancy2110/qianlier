use async_trait::async_trait;
use tracing::{debug, info};

use crate::error::ProxyResult;
use crate::pipeline::middleware::{Middleware, NextMiddleware, RequestContext};
use crate::types::request::ProxyRequest;
use crate::types::response::ProxyResponse;

/// Logs every request passing through the pipeline
pub struct LoggingMiddleware;

impl LoggingMiddleware {
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl Middleware for LoggingMiddleware {
    fn name(&self) -> &'static str {
        "logging"
    }

    async fn handle(
        &self,
        req: ProxyRequest,
        ctx: &mut RequestContext,
        next: &dyn NextMiddleware,
    ) -> ProxyResult<ProxyResponse> {
        debug!(
            "→ {} {} (host={:?}, tls={})",
            req.method, req.uri, req.host, ctx.tls_enabled
        );

        let response = next.call(req, ctx).await;

        match &response {
            Ok(resp) => {
                info!(
                    "← {} {} {} ({:.1}ms)",
                    resp.status_code,
                    resp.status_text,
                    ctx.request_id,
                    ctx.start_time.elapsed().as_secs_f64() * 1000.0
                );
            }
            Err(e) => {
                info!(
                    "← ERROR {} ({:.1}ms): {}",
                    ctx.request_id,
                    ctx.start_time.elapsed().as_secs_f64() * 1000.0,
                    e
                );
            }
        }

        response
    }
}
