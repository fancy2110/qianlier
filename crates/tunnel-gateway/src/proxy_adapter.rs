//! Bridges tunneled HTTP/HTTPS streams into the Qianlier proxy engine.
//!
//! The adapter takes a stream that implements [`proxy::ingress::IngressStream`],
//! detects the protocol, and routes it to the appropriate proxy handler
//! (HTTP processing, TLS MITM, or raw TCP passthrough).

use std::net::SocketAddr;

use tokio::sync::mpsc;
use tracing::{debug, info, warn};

use proxy::InspectionMode;
use proxy::TrafficRecord;
use proxy::ingress::IngressStream;

use crate::ingress::detect_protocol;
use crate::record_channel::TunnelRecordSender;

/// Adapts tunnel streams to the proxy engine, attaching tunnel source metadata
/// to every TrafficRecord.
pub struct ProxyIngressAdapter {
    traffic_sender: TunnelRecordSender,
}

impl ProxyIngressAdapter {
    pub fn new(traffic_sender: mpsc::UnboundedSender<TrafficRecord>) -> Self {
        Self::new_with_sender(TunnelRecordSender::legacy(traffic_sender))
    }

    pub fn new_with_sender(traffic_sender: TunnelRecordSender) -> Self {
        Self { traffic_sender }
    }

    /// Detect the protocol from the initial bytes and route accordingly.
    ///
    /// - `initial_bytes` — the first few bytes read from the stream (already
    ///   buffered by the caller).
    /// - `client_addr` / `server_addr` — socket addresses for the record.
    pub async fn handle_stream<S: IngressStream>(
        &self,
        _stream: S,
        initial_bytes: &[u8],
        _client_addr: SocketAddr,
        _server_addr: SocketAddr,
    ) -> anyhow::Result<()> {
        let hint = detect_protocol(initial_bytes);
        let device = _stream.device_id().to_string();
        let session = _stream.session_id().to_string();

        debug!(
            "ProxyIngressAdapter: protocol={:?} device={} session={}",
            hint, device, session
        );

        match hint {
            crate::ingress::ProtocolHint::Http => {
                info!(
                    "Tunnel HTTP stream from device {} (session {})",
                    device, session
                );
                // P2: Feed stream + initial_bytes into proxy handler
                // For now emit a diagnostic record
                let mut record = TrafficRecord::new_tunneled(
                    device,
                    session,
                    "http-tunnel".into(),
                    80,
                    proxy::TunnelType::LanDirect,
                );
                record.add_tag("tunnel-http".to_string());
                record.metadata.inspection_mode = Some(InspectionMode::Http);
                record.set_response_status(200);
                record.set_end_now();
                let _ = self.traffic_sender.send(record);
            }
            crate::ingress::ProtocolHint::Tls => {
                info!(
                    "Tunnel TLS stream from device {} (session {})",
                    device, session
                );
                // P2: Detect MITM policy, route to CONNECT handler or passthrough
                let mut record = TrafficRecord::new_tunneled(
                    device,
                    session,
                    "tls-tunnel".into(),
                    443,
                    proxy::TunnelType::LanDirect,
                );
                record.add_tag("tunnel-tls-passthrough".to_string());
                record.metadata.inspection_mode = Some(InspectionMode::TlsPassthrough);
                record.set_response_status(200);
                record.set_end_now();
                let _ = self.traffic_sender.send(record);
            }
            crate::ingress::ProtocolHint::Unknown => {
                warn!(
                    "Tunnel unknown protocol from device {} (session {})",
                    device, session
                );
                let mut record = TrafficRecord::new_tunneled(
                    device,
                    session,
                    "unknown".into(),
                    0,
                    proxy::TunnelType::LanDirect,
                );
                record.add_tag("tunnel-raw-tcp".to_string());
                record.metadata.inspection_mode = Some(InspectionMode::RawTcp);
                record.set_response_status(0);
                record.set_end_now();
                let _ = self.traffic_sender.send(record);
            }
        }

        Ok(())
    }
}
