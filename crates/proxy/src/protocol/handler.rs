use async_trait::async_trait;

use crate::error::ProxyResult;
use crate::pipeline::middleware::Pipeline;
use crate::transport::connector::UpstreamConnector;
use crate::types::request::ProxyRequest;
use crate::types::response::ProxyResponse;

/// Protocol handler — processes a request for a specific protocol
#[async_trait]
pub trait ProtocolHandler: Send + Sync {
    /// Check if this handler can process the request
    fn accepts(&self, req: &ProxyRequest) -> bool;

    /// Handle the request using the given pipeline and upstream connector
    async fn handle(
        &self,
        req: ProxyRequest,
        pipeline: &Pipeline,
        connector: &dyn UpstreamConnector,
    ) -> ProxyResult<ProxyResponse>;

    /// Human-readable protocol name
    fn protocol_name(&self) -> &'static str;

    /// Default port for this protocol
    fn default_port(&self) -> u16;
}

/// Registry of protocol handlers — finds the right handler for a request
pub struct ProtocolRegistry {
    handlers: Vec<Box<dyn ProtocolHandler>>,
}

impl ProtocolRegistry {
    pub fn new() -> Self {
        Self {
            handlers: vec![],
        }
    }

    pub fn register<H: ProtocolHandler + 'static>(mut self, handler: H) -> Self {
        self.handlers.push(Box::new(handler));
        self
    }

    pub fn find(&self, req: &ProxyRequest) -> Option<&dyn ProtocolHandler> {
        self.handlers
            .iter()
            .find(|h| h.accepts(req))
            .map(|h| h.as_ref())
    }
}

impl Default for ProtocolRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl ProtocolRegistry {
    pub fn handler_count(&self) -> usize {
        self.handlers.len()
    }
}
