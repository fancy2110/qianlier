use std::collections::HashMap;
use std::net::SocketAddr;
use std::time::Instant;

use async_trait::async_trait;
use uuid::Uuid;

use crate::error::ProxyResult;
use crate::types::request::ProxyRequest;
use crate::types::response::ProxyResponse;

/// Context passed through the middleware pipeline
#[derive(Debug, Clone)]
pub struct RequestContext {
    pub request_id: Uuid,
    pub client_addr: SocketAddr,
    pub server_addr: SocketAddr,
    pub start_time: Instant,
    pub tls_enabled: bool,
    pub metadata: HashMap<String, String>,
}

impl RequestContext {
    pub fn new(client_addr: SocketAddr, server_addr: SocketAddr, tls_enabled: bool) -> Self {
        Self {
            request_id: Uuid::new_v4(),
            client_addr,
            server_addr,
            start_time: Instant::now(),
            tls_enabled,
            metadata: HashMap::new(),
        }
    }

    #[cfg(test)]
    pub fn new_test() -> Self {
        Self::new(
            "127.0.0.1:0".parse().unwrap(),
            "127.0.0.1:8080".parse().unwrap(),
            false,
        )
    }
}

/// Marker trait for the "rest of the pipeline"
#[async_trait]
pub trait NextMiddleware: Send + Sync {
    async fn call(
        &self,
        req: ProxyRequest,
        ctx: &mut RequestContext,
    ) -> ProxyResult<ProxyResponse>;
}

/// Core middleware trait — each middleware processes a request and can delegate to the next
#[async_trait]
pub trait Middleware: Send + Sync {
    async fn handle(
        &self,
        req: ProxyRequest,
        ctx: &mut RequestContext,
        next: &dyn NextMiddleware,
    ) -> ProxyResult<ProxyResponse>;

    fn name(&self) -> &'static str;
}

/// Concrete middleware pipeline
pub struct Pipeline {
    middlewares: Vec<Box<dyn Middleware>>,
}

impl Pipeline {
    pub fn new() -> Self {
        Self {
            middlewares: vec![],
        }
    }

    pub fn add<M: Middleware + 'static>(mut self, m: M) -> Self {
        self.middlewares.push(Box::new(m));
        self
    }

    pub fn is_empty(&self) -> bool {
        self.middlewares.is_empty()
    }

    pub fn len(&self) -> usize {
        self.middlewares.len()
    }

    pub async fn execute(
        &self,
        req: ProxyRequest,
        ctx: &mut RequestContext,
    ) -> ProxyResult<ProxyResponse> {
        self.call_index(0, req, ctx).await
    }

    async fn call_index(
        &self,
        index: usize,
        req: ProxyRequest,
        ctx: &mut RequestContext,
    ) -> ProxyResult<ProxyResponse> {
        if index >= self.middlewares.len() {
            return Err(crate::error::ProxyError::RequestBlocked(
                "Pipeline exhausted — no middleware handled the request".into(),
            ));
        }
        let current = self.middlewares[index].as_ref();
        let remaining = PipelineSlice {
            middlewares: &self.middlewares,
            start: index + 1,
        };
        current.handle(req, ctx, &remaining).await
    }
}

impl Default for Pipeline {
    fn default() -> Self {
        Self::new()
    }
}

// Internal helper: represents the rest of the pipeline after current middleware
struct PipelineSlice<'a> {
    middlewares: &'a [Box<dyn Middleware>],
    start: usize,
}

#[async_trait]
impl NextMiddleware for PipelineSlice<'_> {
    async fn call(
        &self,
        req: ProxyRequest,
        ctx: &mut RequestContext,
    ) -> ProxyResult<ProxyResponse> {
        if self.start >= self.middlewares.len() {
            return Err(crate::error::ProxyError::RequestBlocked(
                "Pipeline exhausted — no middleware handled the request".into(),
            ));
        }
        let current = self.middlewares[self.start].as_ref();
        let remaining = PipelineSlice {
            middlewares: self.middlewares,
            start: self.start + 1,
        };
        current.handle(req, ctx, &remaining).await
    }
}
