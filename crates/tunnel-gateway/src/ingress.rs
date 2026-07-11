use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tracing::{debug, error, info, warn};

use proxy::TrafficRecord;
use proxy::TunnelType as ProxyTunnelType;

use tunnel_core::error_frame::{FrameErrorCode, error_frame_payload};
use tunnel_core::framing::{StreamFlags, StreamFrame, StreamOpen};
use tunnel_core::session::SessionId;
use tunnel_core::types::{ConnectionTarget, DeviceId, StreamType};

use crate::dns_proxy::DnsProxy;

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

/// Timeout for connecting to an upstream TCP target.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// Idle timeout — close the stream if no data flows in this period.
const IDLE_TIMEOUT: Duration = Duration::from_secs(60);
/// Maximum concurrent streams per device.
const MAX_STREAMS_PER_DEVICE: usize = 64;
/// Buffer size for upstream reads.
const UPSTREAM_READ_BUF: usize = 8192;

// ---------------------------------------------------------------------------
// Protocol hint
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtocolHint {
    Http,
    Tls,
    Unknown,
}

// ---------------------------------------------------------------------------
// Stream state registry (per-device, per-stream)
// ---------------------------------------------------------------------------

type StreamKey = (String, u16); // (device_id, stream_id)

/// Tracks stream state for half-close and RST handling.
#[derive(Debug, Default)]
struct StreamRegistry {
    half_closed_local: Mutex<HashMap<StreamKey, bool>>,
    half_closed_remote: Mutex<HashMap<StreamKey, bool>>,
}

impl StreamRegistry {
    fn mark_local_fin(&self, device_id: &DeviceId, stream_id: u16) {
        self.half_closed_local
            .lock()
            .unwrap()
            .insert((device_id.0.clone(), stream_id), true);
    }

    fn mark_remote_fin(&self, device_id: &DeviceId, stream_id: u16) {
        self.half_closed_remote
            .lock()
            .unwrap()
            .insert((device_id.0.clone(), stream_id), true);
    }

    fn is_fully_closed(&self, device_id: &DeviceId, stream_id: u16) -> bool {
        let key = (device_id.0.clone(), stream_id);
        *self
            .half_closed_local
            .lock()
            .unwrap()
            .get(&key)
            .unwrap_or(&false)
            && *self
                .half_closed_remote
                .lock()
                .unwrap()
                .get(&key)
                .unwrap_or(&false)
    }

    fn remove(&self, device_id: &DeviceId, stream_id: u16) {
        let key = (device_id.0.clone(), stream_id);
        self.half_closed_local.lock().unwrap().remove(&key);
        self.half_closed_remote.lock().unwrap().remove(&key);
    }

    /// Remove all streams for a device (on disconnect).
    fn remove_all(&self, device_id: &DeviceId) {
        self.half_closed_local
            .lock()
            .unwrap()
            .retain(|k, _| k.0 != device_id.0);
        self.half_closed_remote
            .lock()
            .unwrap()
            .retain(|k, _| k.0 != device_id.0);
    }
}

// ---------------------------------------------------------------------------
// Active TCP connection registry
// ---------------------------------------------------------------------------

/// Holds the write-half of an upstream TCP connection so DATA frames can be
/// relayed.
type TcpWriteHalf = tokio::io::WriteHalf<TcpStream>;

#[derive(Debug, Default)]
struct ActiveConnections {
    conns: Mutex<HashMap<StreamKey, Arc<tokio::sync::Mutex<Option<TcpWriteHalf>>>>>,
}

impl ActiveConnections {
    fn insert(&self, device_id: &DeviceId, stream_id: u16, write_half: TcpWriteHalf) {
        self.conns.lock().unwrap().insert(
            (device_id.0.clone(), stream_id),
            Arc::new(tokio::sync::Mutex::new(Some(write_half))),
        );
    }

    fn remove(&self, device_id: &DeviceId, stream_id: u16) {
        self.conns
            .lock()
            .unwrap()
            .remove(&(device_id.0.clone(), stream_id));
    }

    fn get(
        &self,
        device_id: &DeviceId,
        stream_id: u16,
    ) -> Option<Arc<tokio::sync::Mutex<Option<TcpWriteHalf>>>> {
        self.conns
            .lock()
            .unwrap()
            .get(&(device_id.0.clone(), stream_id))
            .cloned()
    }

    /// Remove all connections for a device (on disconnect).
    fn remove_all(&self, device_id: &DeviceId) {
        self.conns.lock().unwrap().retain(|k, _| k.0 != device_id.0);
    }
}

// ---------------------------------------------------------------------------
// Transparent ingress
// ---------------------------------------------------------------------------

pub struct TransparentIngress {
    traffic_sender: mpsc::UnboundedSender<TrafficRecord>,
    /// Per-device frame senders: device_id → sender for the active connection.
    /// Arc-wrapped so spawned tasks can clone and look up the sender.
    frame_senders: Arc<Mutex<HashMap<String, mpsc::UnboundedSender<StreamFrame>>>>,
    dns_proxy: Option<DnsProxy>,
    udp_bind: Option<SocketAddr>,
    streams: Arc<StreamRegistry>,
    active_conns: Arc<ActiveConnections>,
    stream_count: Arc<Mutex<HashMap<String, usize>>>,
}

impl TransparentIngress {
    pub fn new(traffic_sender: mpsc::UnboundedSender<TrafficRecord>) -> Self {
        Self {
            traffic_sender,
            frame_senders: Arc::new(Mutex::new(HashMap::new())),
            dns_proxy: None,
            udp_bind: None,
            streams: Arc::new(StreamRegistry::default()),
            active_conns: Arc::new(ActiveConnections::default()),
            stream_count: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Set a DNS proxy for DNS query forwarding.
    pub fn with_dns_proxy(mut self, proxy: DnsProxy) -> Self {
        self.dns_proxy = Some(proxy);
        self
    }

    /// Set a UDP bind address for UDP relay.
    pub fn with_udp_bind(mut self, addr: SocketAddr) -> Self {
        self.udp_bind = Some(addr);
        self
    }

    // ── Per-connection frame sender management ──

    /// Register a per-device frame sender for the duration of a TLS connection.
    pub fn register_frame_sender(
        &self,
        device_id: &DeviceId,
        sender: mpsc::UnboundedSender<StreamFrame>,
    ) {
        self.frame_senders
            .lock()
            .unwrap()
            .insert(device_id.0.clone(), sender);
    }

    /// Remove the frame sender when the device disconnects.
    pub fn unregister_frame_sender(&self, device_id: &DeviceId) {
        self.frame_senders.lock().unwrap().remove(&device_id.0);
        // Clean up all streams and connections for this device
        self.streams.remove_all(device_id);
        self.active_conns.remove_all(device_id);
        self.stream_count.lock().unwrap().remove(&device_id.0);
    }

    /// Try to send a StreamFrame to the device's connection. No-op if the
    /// device is not connected or the channel is closed.
    fn try_send_frame(
        senders: &Mutex<HashMap<String, mpsc::UnboundedSender<StreamFrame>>>,
        device_id: &DeviceId,
        frame: StreamFrame,
    ) {
        let guard = senders.lock().unwrap();
        if let Some(sender) = guard.get(&device_id.0) {
            if sender.send(frame).is_err() {
                debug!(
                    "Frame sender closed for device {}, dropping frame",
                    device_id.0
                );
            }
        } else {
            debug!(
                "No frame sender registered for device {}, dropping frame",
                device_id.0
            );
        }
    }

    fn send_frame(&self, device_id: &DeviceId, frame: StreamFrame) {
        Self::try_send_frame(&self.frame_senders, device_id, frame);
    }

    // ── Per-device stream count ──

    fn register_stream(&self, device_id: &DeviceId) -> bool {
        let mut counts = self.stream_count.lock().unwrap();
        let current = counts.entry(device_id.0.clone()).or_insert(0);
        if *current >= MAX_STREAMS_PER_DEVICE {
            return false;
        }
        *current += 1;
        true
    }

    fn unregister_stream(&self, device_id: &DeviceId) {
        let mut counts = self.stream_count.lock().unwrap();
        if let Some(c) = counts.get_mut(&device_id.0) {
            *c = c.saturating_sub(1);
        }
    }

    // ── Stream frame handling ──

    pub async fn handle_stream_frame(
        &self,
        sf: &StreamFrame,
        device_id: &DeviceId,
        session_id: &SessionId,
    ) -> anyhow::Result<()> {
        if sf.flags.contains(StreamFlags::SYN) {
            self.handle_stream_open(sf, device_id, session_id).await
        } else if sf.flags.contains(StreamFlags::DATA) {
            self.handle_data_frame(sf, device_id).await
        } else if sf.flags.contains(StreamFlags::FIN) {
            self.handle_stream_fin(sf, device_id).await
        } else if sf.flags.contains(StreamFlags::RST) {
            self.handle_stream_rst(sf, device_id).await
        } else {
            warn!("Unknown stream flags: {:?}", sf.flags);
            Ok(())
        }
    }

    /// Write DATA payload to the upstream TCP connection.
    async fn handle_data_frame(
        &self,
        sf: &StreamFrame,
        device_id: &DeviceId,
    ) -> anyhow::Result<()> {
        let Some(conn) = self.active_conns.get(device_id, sf.stream_id) else {
            debug!(
                "DATA on unknown stream {} (device {}), ignoring",
                sf.stream_id, device_id.0
            );
            return Ok(());
        };

        let mut guard = conn.lock().await;
        if let Some(ref mut write_half) = *guard {
            write_half.write_all(&sf.payload).await?;
            debug!(
                "Relayed {} bytes upstream on stream {}",
                sf.payload.len(),
                sf.stream_id
            );
        } else {
            debug!(
                "DATA dropped: upstream write half closed for stream {}",
                sf.stream_id
            );
        }
        Ok(())
    }

    /// Handle RST — clean up stream and upstream.
    async fn handle_stream_rst(
        &self,
        sf: &StreamFrame,
        device_id: &DeviceId,
    ) -> anyhow::Result<()> {
        debug!("RST on stream {} from device {}", sf.stream_id, device_id.0);
        self.active_conns.remove(device_id, sf.stream_id);
        self.streams.remove(device_id, sf.stream_id);
        self.unregister_stream(device_id);
        Ok(())
    }

    /// Handle FIN — track half-close.
    async fn handle_stream_fin(
        &self,
        sf: &StreamFrame,
        device_id: &DeviceId,
    ) -> anyhow::Result<()> {
        // FIN from mobile = client is done writing (remote close from desktop
        // perspective).
        self.streams.mark_remote_fin(device_id, sf.stream_id);

        // Shut down the write half of the upstream so it sees EOF.
        if let Some(conn) = self.active_conns.get(device_id, sf.stream_id) {
            let mut guard = conn.lock().await;
            *guard = None; // drop write half → sends TCP FIN to upstream
        }

        debug!(
            "FIN on stream {} (fully_closed={})",
            sf.stream_id,
            self.streams.is_fully_closed(device_id, sf.stream_id)
        );

        if self.streams.is_fully_closed(device_id, sf.stream_id) {
            self.active_conns.remove(device_id, sf.stream_id);
            self.streams.remove(device_id, sf.stream_id);
            self.unregister_stream(device_id);
        }

        Ok(())
    }

    // ── Stream open dispatch ──

    async fn handle_stream_open(
        &self,
        sf: &StreamFrame,
        device_id: &DeviceId,
        session_id: &SessionId,
    ) -> anyhow::Result<()> {
        // Check stream limit
        if !self.register_stream(device_id) {
            warn!(
                "Stream limit exceeded for device {} (max {})",
                device_id.0, MAX_STREAMS_PER_DEVICE
            );
            let err_frame = StreamFrame::data(
                sf.stream_id,
                error_frame_payload(FrameErrorCode::StreamLimit, "max streams exceeded"),
            );
            self.send_frame(device_id, err_frame);
            return Ok(());
        }

        let open = match StreamOpen::decode_from_bytes(&sf.payload) {
            Ok(open) => open,
            Err(error) => {
                self.unregister_stream(device_id);
                return Err(error.into());
            }
        };
        let target = &open.target;

        debug!(
            "Stream OPEN: {:?} → {}:{}, device={}",
            open.stream_type, target.host, target.port, device_id.0
        );

        let result = match open.stream_type {
            StreamType::TcpConnect => {
                self.handle_tcp_connect(sf.stream_id, target, device_id, session_id)
                    .await
            }
            StreamType::DnsQuery => self.handle_dns_query(target, device_id, session_id).await,
            StreamType::UdpAssociate => {
                self.handle_udp_associate(target, device_id, session_id)
                    .await
            }
        };

        if !matches!(open.stream_type, StreamType::TcpConnect) || result.is_err() {
            self.unregister_stream(device_id);
        }

        result
    }

    // ── DNS query ──

    async fn handle_dns_query(
        &self,
        target: &ConnectionTarget,
        device_id: &DeviceId,
        session_id: &SessionId,
    ) -> anyhow::Result<()> {
        let _proxy = match &self.dns_proxy {
            Some(p) => p,
            None => {
                debug!("DNS query dropped: no DnsProxy configured");
                return Ok(());
            }
        };

        let mut record = TrafficRecord::new_tunneled(
            device_id.0.clone(),
            session_id.to_string(),
            target.host.clone(),
            target.port,
            ProxyTunnelType::LanDirect,
        );
        record.add_tag("dns-proxy".to_string());
        record.set_response_status(0);
        record.set_end_now();
        let _ = self.traffic_sender.send(record);

        Ok(())
    }

    // ── UDP associate ──

    async fn handle_udp_associate(
        &self,
        target: &ConnectionTarget,
        device_id: &DeviceId,
        session_id: &SessionId,
    ) -> anyhow::Result<()> {
        debug!(
            "UDP associate for {}:{} from device {} (P1)",
            target.host, target.port, device_id.0
        );

        let mut record = TrafficRecord::new_tunneled(
            device_id.0.clone(),
            session_id.to_string(),
            target.host.clone(),
            target.port,
            ProxyTunnelType::LanDirect,
        );
        record.add_tag("udp-relay".to_string());
        record.set_response_status(0);
        record.set_end_now();
        let _ = self.traffic_sender.send(record);

        Ok(())
    }

    // ── TCP connect + bidirectional relay ──

    async fn handle_tcp_connect(
        &self,
        stream_id: u16,
        target: &ConnectionTarget,
        device_id: &DeviceId,
        session_id: &SessionId,
    ) -> anyhow::Result<()> {
        let upstream_addr = format!("{}:{}", target.host, target.port);

        let mut record = TrafficRecord::new_tunneled(
            device_id.0.clone(),
            session_id.to_string(),
            target.host.clone(),
            target.port,
            ProxyTunnelType::LanDirect,
        );

        // Connect upstream with timeout
        let upstream =
            match tokio::time::timeout(CONNECT_TIMEOUT, TcpStream::connect(&upstream_addr)).await {
                Ok(Ok(s)) => s,
                Ok(Err(e)) => {
                    warn!("Failed to connect upstream {}: {}", upstream_addr, e);
                    record.set_error(format!("upstream connect: {}", e));
                    let _ = self.traffic_sender.send(record);

                    let err_frame = StreamFrame::data(
                        stream_id,
                        error_frame_payload(FrameErrorCode::ConnectRefused, &format!("{}", e)),
                    );
                    self.send_frame(device_id, err_frame);
                    self.unregister_stream(device_id);
                    return Ok(());
                }
                Err(_timeout) => {
                    warn!("Connect timeout to upstream {}", upstream_addr);
                    record.set_error("connect timeout".to_string());
                    let _ = self.traffic_sender.send(record);

                    let err_frame = StreamFrame::data(
                        stream_id,
                        error_frame_payload(FrameErrorCode::Timeout, "connect timeout"),
                    );
                    self.send_frame(device_id, err_frame);
                    self.unregister_stream(device_id);
                    return Ok(());
                }
            };

        // Split the upstream connection
        let (read_half, write_half) = tokio::io::split(upstream);

        // Store the write half for DATA frame forwarding
        self.active_conns.insert(device_id, stream_id, write_half);

        record.add_tag("tcp-connected".to_string());
        if self.traffic_sender.send(record).is_err() {
            warn!("Traffic receiver closed while recording TCP tunnel traffic");
        }

        info!(
            "Tunnel TCP connected: stream={} device={} target={}",
            stream_id, device_id.0, upstream_addr
        );
        #[cfg(debug_assertions)]
        eprintln!(
            "[tunnel-validation] device={} stream={} target={} bidirectional",
            device_id.0, stream_id, upstream_addr
        );

        // Spawn upstream reader task: reads from upstream TCP, sends DATA
        // frames back to the mobile client via the per-device frame sender.
        //
        // Clone Arc-wrapped state so the spawned task is 'static.
        let streams = Arc::clone(&self.streams);
        let active_conns = Arc::clone(&self.active_conns);
        let stream_count = Arc::clone(&self.stream_count);
        let frame_senders = Arc::clone(&self.frame_senders);
        let dev_clone = device_id.clone();
        let dev_id_str = device_id.0.clone();

        tokio::spawn(async move {
            use tokio::io::AsyncReadExt;

            let mut reader = read_half;
            let mut buf = vec![0u8; UPSTREAM_READ_BUF];
            let mut total_bytes = 0u64;

            loop {
                match tokio::time::timeout(IDLE_TIMEOUT, reader.read(&mut buf)).await {
                    Ok(Ok(0)) => {
                        // EOF — upstream closed
                        debug!("Upstream EOF on stream {}", stream_id);
                        streams.mark_local_fin(&dev_clone, stream_id);
                        // Send FIN frame back to client
                        let fin = StreamFrame {
                            stream_id,
                            flags: StreamFlags::FIN,
                            payload: Default::default(),
                        };
                        TransparentIngress::try_send_frame(&frame_senders, &dev_clone, fin);

                        if streams.is_fully_closed(&dev_clone, stream_id) {
                            streams.remove(&dev_clone, stream_id);
                            active_conns.remove(&dev_clone, stream_id);
                            stream_count
                                .lock()
                                .unwrap()
                                .entry(dev_id_str.clone())
                                .and_modify(|c| *c = c.saturating_sub(1));
                        }
                        break;
                    }
                    Ok(Ok(n)) => {
                        total_bytes += n as u64;
                        let data_frame = StreamFrame::data(stream_id, buf[..n].to_vec());
                        TransparentIngress::try_send_frame(&frame_senders, &dev_clone, data_frame);
                    }
                    Ok(Err(e)) => {
                        error!("Upstream read error on stream {}: {}", stream_id, e);
                        let rst = StreamFrame {
                            stream_id,
                            flags: StreamFlags::RST,
                            payload: Default::default(),
                        };
                        TransparentIngress::try_send_frame(&frame_senders, &dev_clone, rst);
                        active_conns.remove(&dev_clone, stream_id);
                        streams.remove(&dev_clone, stream_id);
                        stream_count
                            .lock()
                            .unwrap()
                            .entry(dev_id_str.clone())
                            .and_modify(|c| *c = c.saturating_sub(1));
                        break;
                    }
                    Err(_timeout) => {
                        // Idle timeout — send RST and clean up
                        warn!(
                            "Upstream idle timeout on stream {} ({}s)",
                            stream_id,
                            IDLE_TIMEOUT.as_secs()
                        );
                        let rst = StreamFrame {
                            stream_id,
                            flags: StreamFlags::RST,
                            payload: Default::default(),
                        };
                        TransparentIngress::try_send_frame(&frame_senders, &dev_clone, rst);
                        active_conns.remove(&dev_clone, stream_id);
                        streams.remove(&dev_clone, stream_id);
                        stream_count
                            .lock()
                            .unwrap()
                            .entry(dev_id_str.clone())
                            .and_modify(|c| *c = c.saturating_sub(1));
                        break;
                    }
                }
            }

            debug!(
                "Upstream reader for stream {} done ({} bytes total)",
                stream_id, total_bytes
            );
        });

        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Protocol detection
// ---------------------------------------------------------------------------

pub fn detect_protocol(bytes: &[u8]) -> ProtocolHint {
    if bytes.len() < 2 {
        return ProtocolHint::Unknown;
    }
    if bytes[0] == 0x16 && bytes[1] == 0x03 && bytes.len() >= 3 {
        match bytes[2] {
            0x01..=0x04 => return ProtocolHint::Tls,
            _ => {}
        }
    }
    if bytes.len() >= 4 {
        let method = &bytes[..bytes.len().min(4)];
        match method {
            b"GET " | b"POST" | b"PUT " | b"DELE" | b"HEAD" | b"OPTI" | b"PATC" | b"CONN"
            | b"TRAC" => return ProtocolHint::Http,
            _ => {}
        }
    }
    if bytes.len() >= 24 && &bytes[..24] == b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n" {
        return ProtocolHint::Http;
    }
    ProtocolHint::Unknown
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_tls_client_hello() {
        assert_eq!(detect_protocol(&[0x16, 0x03, 0x01]), ProtocolHint::Tls);
        assert_eq!(detect_protocol(&[0x16, 0x03, 0x03]), ProtocolHint::Tls);
    }

    #[test]
    fn detect_http_methods() {
        assert_eq!(detect_protocol(b"GET / HTTP/1.1"), ProtocolHint::Http);
        assert_eq!(detect_protocol(b"POST /api HTTP/1.1"), ProtocolHint::Http);
    }

    #[test]
    fn detect_http2_preface() {
        assert_eq!(
            detect_protocol(b"PRI * HTTP/2.0\r\n\r\nSM\r\n\r\n"),
            ProtocolHint::Http
        );
    }

    #[test]
    fn detect_unknown() {
        assert_eq!(detect_protocol(b"\x00\x01\x02"), ProtocolHint::Unknown);
    }

    #[test]
    fn stream_registry_half_close() {
        let reg = StreamRegistry::default();
        let dev = DeviceId("test".into());
        assert!(!reg.is_fully_closed(&dev, 1));
        reg.mark_local_fin(&dev, 1);
        assert!(!reg.is_fully_closed(&dev, 1));
        reg.mark_remote_fin(&dev, 1);
        assert!(reg.is_fully_closed(&dev, 1));
        reg.remove(&dev, 1);
        assert!(!reg.is_fully_closed(&dev, 1));
    }

    #[test]
    fn stream_count_limit() {
        let (tx, _rx) = mpsc::unbounded_channel();
        let ingress = TransparentIngress::new(tx);
        let dev = DeviceId("test-dev".into());

        // Register up to the limit
        for i in 0..MAX_STREAMS_PER_DEVICE {
            assert!(ingress.register_stream(&dev), "should allow stream {}", i);
        }
        // Next one should fail
        assert!(!ingress.register_stream(&dev));

        // Unregister one, then register again
        ingress.unregister_stream(&dev);
        assert!(ingress.register_stream(&dev));
    }
}
