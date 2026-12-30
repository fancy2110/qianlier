use crate::record_channel::TunnelRecordSender;
use crate::{dns_proxy::DnsProxy, session_manager::Connection};
use futures::{StreamExt, stream::FuturesUnordered};
use proxy::{TrafficRecord, TunnelType};
use std::{collections::HashMap, net::SocketAddr, time::Duration};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::mpsc,
    time::timeout,
};
use tokio_util::sync::CancellationToken;
use tracing::{debug, warn};
use tunnel_core::{
    error_frame::{FrameErrorCode, error_frame_payload},
    framing::{StreamFlags, StreamFrame, StreamOpen},
    types::StreamType,
};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const IDLE_TIMEOUT: Duration = Duration::from_secs(60);
const MAX_STREAMS_PER_DEVICE: u64 = 64;
const UPSTREAM_READ_BUF: usize = 8192;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProtocolHint {
    Http,
    Tls,
    Unknown,
}

pub struct TransparentIngress {
    traffic_sender: TunnelRecordSender,
    dns_proxy: Option<DnsProxy>,
    udp_bind: Option<SocketAddr>,
}

type Frames = mpsc::Sender<StreamFrame>;

impl TransparentIngress {
    pub fn new(traffic_sender: mpsc::UnboundedSender<TrafficRecord>) -> Self {
        Self::new_with_sender(TunnelRecordSender::legacy(traffic_sender))
    }

    pub fn new_with_sender(traffic_sender: TunnelRecordSender) -> Self {
        Self {
            traffic_sender,
            dns_proxy: None,
            udp_bind: None,
        }
    }
    pub fn with_dns_proxy(mut self, proxy: DnsProxy) -> Self {
        self.dns_proxy = Some(proxy);
        self
    }
    pub fn with_udp_bind(mut self, addr: SocketAddr) -> Self {
        self.udp_bind = Some(addr);
        self
    }

    /// The route table and every upstream future are owned by one TLS connection.
    /// Dropping this future synchronously drops all sockets, even during connect.
    pub(crate) async fn run(
        &self,
        conn: &Connection,
        mut input: mpsc::Receiver<StreamFrame>,
        output: Frames,
    ) -> anyhow::Result<()> {
        let mut routes: HashMap<u16, (Frames, CancellationToken)> = HashMap::new();
        let mut relays = FuturesUnordered::new();
        loop {
            let frame = tokio::select! {
                biased;
                Some(id) = relays.next(), if !relays.is_empty() => {
                    routes.remove(&id);
                    continue;
                }
                next = input.recv() => match next {
                    Some(frame) => frame,
                    None => return Ok(()),
                }
            };
            let id = frame.stream_id;
            if frame.flags.contains(StreamFlags::SYN) {
                anyhow::ensure!(!routes.contains_key(&id), "duplicate active stream");
                let open = StreamOpen::decode_from_bytes(&frame.payload)?;
                let Some(slot) = conn.reserve(MAX_STREAMS_PER_DEVICE) else {
                    output
                        .send(StreamFrame::data(
                            id,
                            error_frame_payload(
                                FrameErrorCode::StreamLimit,
                                "max streams exceeded",
                            ),
                        ))
                        .await?;
                    continue;
                };
                let (tx, rx) = mpsc::channel(16);
                let cancel = CancellationToken::new();
                routes.insert(id, (tx, cancel.clone()));
                let out = output.clone();
                relays.push(async move {
                    let _slot = slot;
                    tokio::select! {
                        biased;
                        _ = cancel.cancelled() => {},
                        result = self.open(conn, id, open, rx, &out) => {
                            if let Err(error) = result {
                                debug!(%error, id, "tunnel stream closed");
                                if out.send(control(id, StreamFlags::RST)).await.is_err() {
                                    debug!("tunnel writer closed");
                                }
                            }
                        }
                    }
                    id
                });
            } else if let Some((tx, cancel)) = routes.get(&id) {
                if frame.flags.contains(StreamFlags::RST) {
                    cancel.cancel();
                } else {
                    // Backpressure must still poll the upstream that drains this queue.
                    let sender = tx.clone();
                    let send = sender.send(frame);
                    tokio::pin!(send);
                    loop {
                        tokio::select! {
                            result = &mut send => {
                                if result.is_err() {
                                    debug!(id, "stream already closed");
                                }
                                break;
                            }
                            Some(done) = relays.next(), if !relays.is_empty() => {
                                routes.remove(&done);
                            }
                        }
                    }
                }
            }
        }
    }

    async fn open(
        &self,
        conn: &Connection,
        id: u16,
        open: StreamOpen,
        rx: mpsc::Receiver<StreamFrame>,
        out: &Frames,
    ) -> anyhow::Result<()> {
        let target = open.target;
        let mut record = TrafficRecord::new_tunneled(
            conn.device.0.clone(),
            conn.id.to_string(),
            target.host.clone(),
            target.port,
            TunnelType::LanDirect,
        );
        record.metadata.device_name = Some(conn.name.clone());
        match open.stream_type {
            StreamType::TcpConnect => {}
            StreamType::DnsQuery if self.dns_proxy.is_none() => return Ok(()),
            kind => {
                record.add_tag(
                    if kind == StreamType::DnsQuery {
                        "dns-proxy"
                    } else {
                        "udp-relay"
                    }
                    .into(),
                );
                record.set_response_status(0);
                record.set_end_now();
                self.record(record);
                return Ok(());
            }
        }
        let result = timeout(
            CONNECT_TIMEOUT,
            TcpStream::connect((target.host.as_str(), target.port)),
        )
        .await;
        let socket = match result {
            Ok(Ok(socket)) => socket,
            failure => {
                let (code, message) = match failure {
                    Ok(Err(e)) => (FrameErrorCode::ConnectRefused, e.to_string()),
                    _ => (FrameErrorCode::Timeout, "connect timeout".into()),
                };
                record.set_error(message.clone());
                self.record(record);
                out.send(StreamFrame::data(id, error_frame_payload(code, &message)))
                    .await?;
                return Ok(());
            }
        };
        record.add_tag("tcp-connected".into());
        self.record(record);
        relay(conn, id, socket, rx, out, IDLE_TIMEOUT).await
    }

    fn record(&self, record: TrafficRecord) {
        if self.traffic_sender.send(record).is_err() {
            warn!("Tunnel traffic receiver closed");
        }
    }
}

fn control(stream_id: u16, flags: StreamFlags) -> StreamFrame {
    StreamFrame {
        stream_id,
        flags,
        payload: Default::default(),
    }
}

/// FIN closes just one direction. RST, disconnect and revocation drop both.
async fn relay(
    conn: &Connection,
    id: u16,
    mut socket: TcpStream,
    mut rx: mpsc::Receiver<StreamFrame>,
    out: &Frames,
    idle: Duration,
) -> anyhow::Result<()> {
    let (mut reader, mut writer) = socket.split();
    // One idle clock per stream. A large one-way transfer may outlast the timeout.
    let progress = tokio::sync::Notify::new();
    let upload = async {
        while let Some(frame) = rx.recv().await {
            if frame.flags.contains(StreamFlags::DATA) && !frame.payload.is_empty() {
                timeout(idle, writer.write_all(&frame.payload)).await??;
                conn.received(frame.payload.len());
                progress.notify_one();
            }
            if frame.flags.contains(StreamFlags::FIN) {
                break;
            }
        }
        writer.shutdown().await?;
        Ok::<_, anyhow::Error>(())
    };
    let download = async {
        let mut buf = vec![0; UPSTREAM_READ_BUF];
        loop {
            let n = reader.read(&mut buf).await?;
            if n == 0 {
                out.send(control(id, StreamFlags::FIN)).await?;
                break;
            }
            out.send(StreamFrame::data(id, buf[..n].to_vec())).await?;
            conn.sent(n);
            progress.notify_one();
        }
        Ok::<_, anyhow::Error>(())
    };
    let transfer = async {
        tokio::try_join!(upload, download)?;
        Ok(())
    };
    tokio::pin!(transfer);
    loop {
        tokio::select! {
            result = &mut transfer => return result,
            activity = timeout(idle, progress.notified()) => activity?,
        }
    }
}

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

    #[tokio::test]
    async fn downstream_progress_keeps_the_stream_alive_until_both_sides_idle() {
        let sessions = std::sync::Arc::new(crate::SessionManager::new());
        let device = tunnel_core::types::DeviceId("download".into());
        sessions
            .authorize_device(device.clone(), "Lab".into())
            .unwrap();
        let connection = sessions.admit(device).unwrap();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let mut server = TcpStream::connect(listener.local_addr().unwrap())
            .await
            .unwrap();
        let (client, _) = listener.accept().await.unwrap();
        let (_input, rx) = mpsc::channel(1);
        let (out, mut output) = mpsc::channel(1);
        let idle = Duration::from_millis(300);
        let download = async {
            for byte in 0..5 {
                server.write_all(&[byte]).await.unwrap();
                let frame: StreamFrame = output.recv().await.unwrap();
                assert_eq!(&frame.payload[..], &[byte]);
                tokio::time::sleep(idle / 3).await;
            }
        };
        let flow = relay(&connection, 1, client, rx, &out, idle);
        tokio::pin!(flow);
        tokio::select! {
            result = &mut flow => panic!("active download closed: {result:?}"),
            () = download => {}
        }
        assert!(timeout(idle * 2, flow).await.unwrap().is_err());
    }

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
}
