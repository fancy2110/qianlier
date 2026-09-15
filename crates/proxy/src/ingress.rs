use async_trait::async_trait;
use tokio::io::{AsyncRead, AsyncWrite};

use crate::record::InspectionMode;

/// Trait for streams that enter the proxy engine from non-standard ingress
/// paths (e.g. tunnel gateway, raw capture reassembly).
///
/// Implementors provide metadata about the traffic source so the proxy
/// handler can tag records correctly.
#[async_trait]
pub trait IngressStream: AsyncRead + AsyncWrite + Send + Unpin {
    /// Stable device identifier (e.g. SHA-256 of public key).
    fn device_id(&self) -> &str;

    /// Tunnel session identifier.
    fn session_id(&self) -> &str;

    /// How this traffic should be inspected.
    fn inspection_mode(&self) -> InspectionMode;

    /// Target hostname (from SNI, CONNECT, or StreamOpen).
    fn target_host(&self) -> &str;

    /// Target port.
    fn target_port(&self) -> u16;
}
