use async_trait::async_trait;

use crate::error::ProxyResult;

/// Target address for upstream connections
#[derive(Debug, Clone)]
pub struct TargetAddr {
    pub host: String,
    pub port: u16,
}

impl TargetAddr {
    pub fn new(host: impl Into<String>, port: u16) -> Self {
        Self {
            host: host.into(),
            port,
        }
    }
}

impl std::fmt::Display for TargetAddr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{}", self.host, self.port)
    }
}

/// Bidirectional upstream stream
#[async_trait]
pub trait UpstreamStream: Send + Unpin {
    async fn read(&mut self, buf: &mut [u8]) -> ProxyResult<usize>;
    async fn write(&mut self, buf: &[u8]) -> ProxyResult<usize>;
    async fn shutdown(&mut self) -> ProxyResult<()>;
}

/// Establishes upstream connections
#[async_trait]
pub trait UpstreamConnector: Send + Sync {
    async fn connect(&self, target: &TargetAddr) -> ProxyResult<Box<dyn UpstreamStream>>;

    fn name(&self) -> &'static str;
}
