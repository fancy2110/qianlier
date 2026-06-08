use async_trait::async_trait;
use tokio::net::TcpStream;
use crate::error::{ProxyError, ProxyResult};
use super::connector::{TargetAddr, UpstreamConnector, UpstreamStream};

/// TCP connection wrapper implementing UpstreamStream
pub struct TcpStreamWrapper {
    inner: TcpStream,
}

#[async_trait]
impl UpstreamStream for TcpStreamWrapper {
    async fn read(&mut self, buf: &mut [u8]) -> ProxyResult<usize> {
        use tokio::io::AsyncReadExt;
        self.inner.readable().await.map_err(|e| ProxyError::Io(e))?;
        self.inner.try_read(buf).map_err(|e| ProxyError::Io(e))
    }

    async fn write(&mut self, buf: &[u8]) -> ProxyResult<usize> {
        use tokio::io::AsyncWriteExt;
        self.inner.writable().await.map_err(|e| ProxyError::Io(e))?;
        self.inner.try_write(buf).map_err(|e| ProxyError::Io(e))
    }

    async fn shutdown(&mut self) -> ProxyResult<()> {
        use tokio::io::AsyncWriteExt;
        self.inner.shutdown().await.map_err(|_| {
            ProxyError::Io(std::io::Error::new(std::io::ErrorKind::Other, "shutdown failed"))
        })
    }
}

/// Plain TCP upstream connector
#[derive(Clone)]
pub struct TcpConnector;

impl TcpConnector {
    pub fn new() -> Self { Self }
}

#[async_trait]
impl UpstreamConnector for TcpConnector {
    async fn connect(
        &self,
        target: &TargetAddr,
    ) -> ProxyResult<Box<dyn UpstreamStream>> {
        let addr = format!("{}:{}", target.host, target.port);
        let stream = TcpStream::connect(&addr).await.map_err(|e| {
            ProxyError::Io(e)
        })?;
        Ok(Box::new(TcpStreamWrapper { inner: stream }))
    }

    fn name(&self) -> &'static str {
        "tcp"
    }
}
