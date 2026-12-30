use async_trait::async_trait;
use std::sync::Arc;
use tokio::sync::mpsc;

use crate::ca::CertCache;
use crate::error::ProxyResult;
use crate::pipeline::middleware::Pipeline;
use crate::transport::connector::UpstreamConnector;
use crate::types::request::ProxyRequest;
use crate::types::response::ProxyResponse;

use super::handler::ProtocolHandler;

/// CONNECT / MITM tunnel handler — decrypts client TLS, connects upstream
pub struct ConnectHandler {
    cert_cache: Arc<CertCache>,
    traffic_sender: crate::record::TrafficRecordSender,
}

impl ConnectHandler {
    pub fn new(
        cert_cache: Arc<CertCache>,
        traffic_sender: mpsc::UnboundedSender<crate::record::TrafficRecord>,
    ) -> Self {
        Self::new_with_sender(
            cert_cache,
            crate::record::TrafficRecordSender::legacy(traffic_sender),
        )
    }

    pub fn new_with_sender(
        cert_cache: Arc<CertCache>,
        traffic_sender: crate::record::TrafficRecordSender,
    ) -> Self {
        Self {
            cert_cache,
            traffic_sender,
        }
    }
}

#[async_trait]
impl ProtocolHandler for ConnectHandler {
    fn accepts(&self, req: &ProxyRequest) -> bool {
        req.is_connect
    }

    async fn handle(
        &self,
        _req: ProxyRequest,
        _pipeline: &Pipeline,
        _connector: &dyn UpstreamConnector,
    ) -> ProxyResult<ProxyResponse> {
        tracing::debug!(
            target: "qianlier_proxy",
            "proxy.connect.placeholder_handler_called; CONNECT is relayed by tunnel.rs at the listener layer"
        );
        // CONNECT handling is done via tunnel.rs which needs raw TCP access.
        // This handler's handle() method serves as a placeholder for the trait.
        // The actual MITM relay is initiated by the listener layer which has
        // access to the raw TCP stream and calls tunnel::handle_connect_tunnel directly.
        //
        // In the final ProxyEngine integration (Phase 5), the listener will:
        // 1. Accept the TCP connection
        // 2. Parse the initial request to determine it's CONNECT
        // 3. Find ConnectHandler via ProtocolRegistry
        // 4. Call tunnel::handle_connect_tunnel with the raw stream
        //
        // This handler provides the trait interface for protocol routing,
        // while the actual MITM logic remains in tunnel.rs.
        Ok(ProxyResponse {
            status_code: 200,
            status_text: "Connection Established".to_string(),
            headers: std::collections::HashMap::new(),
            body: None,
        })
    }

    fn protocol_name(&self) -> &'static str {
        "CONNECT/MITM"
    }

    fn default_port(&self) -> u16 {
        443
    }
}
