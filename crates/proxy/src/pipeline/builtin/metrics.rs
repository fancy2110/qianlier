use async_trait::async_trait;

use crate::error::ProxyResult;
use crate::pipeline::middleware::{Middleware, NextMiddleware, RequestContext};
use crate::types::request::ProxyRequest;
use crate::types::response::ProxyResponse;

/// Counts connections and bytes; delegates to existing global atomic counters
pub struct MetricsMiddleware;

impl MetricsMiddleware {
    pub fn new() -> Self {
        Self
    }
}

#[async_trait]
impl Middleware for MetricsMiddleware {
    fn name(&self) -> &'static str {
        "metrics"
    }

    async fn handle(
        &self,
        req: ProxyRequest,
        ctx: &mut RequestContext,
        next: &dyn NextMiddleware,
    ) -> ProxyResult<ProxyResponse> {
        crate::metrics::inc_connections();

        let response = next.call(req, ctx).await;

        if let Ok(ref resp) = response {
            if let Some(ref body) = resp.body {
                crate::metrics::add_download(body.size() as u64);
            }
        }

        crate::metrics::dec_connections();
        response
    }
}
