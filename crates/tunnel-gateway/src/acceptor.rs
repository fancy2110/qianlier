use bytes::BytesMut;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio_rustls::TlsAcceptor;
use tracing::{debug, info, warn};

use tunnel_core::framing::{FrameHeader, FrameType, StreamFrame};

use tunnel_core::types::DeviceId;

use crate::ingress::TransparentIngress;
use crate::session_manager::SessionManager;

/// Maximum frame payload in bytes — must match `tunnel-core`.
const MAX_FRAME_PAYLOAD: usize = 65535;

/// Accepts encrypted tunnel connections from mobile clients.
pub struct TunnelAcceptor {
    listener: GatewayListener,
    tls_acceptor: TlsAcceptor,
    session_manager: Arc<SessionManager>,
    ingress: Arc<TransparentIngress>,
}

trait TunnelIo: AsyncRead + AsyncWrite {}
impl<T: AsyncRead + AsyncWrite> TunnelIo for T {}
type BoxedTunnelIo = Box<dyn TunnelIo + Send + Unpin>;

enum GatewayListener {
    System(TcpListener),
    #[cfg(feature = "test-support")]
    Memory(crate::test_guard::TestGatewayListener),
}

impl TunnelAcceptor {
    pub fn new(
        listener: TcpListener,
        tls_acceptor: TlsAcceptor,
        session_manager: Arc<SessionManager>,
        ingress: Arc<TransparentIngress>,
    ) -> Self {
        Self {
            listener: GatewayListener::System(listener),
            tls_acceptor,
            session_manager,
            ingress,
        }
    }

    #[cfg(feature = "test-support")]
    pub fn new_with_test_listener(
        listener: crate::test_guard::TestGatewayListener,
        tls_acceptor: TlsAcceptor,
        session_manager: Arc<SessionManager>,
        ingress: Arc<TransparentIngress>,
    ) -> Self {
        Self {
            listener: GatewayListener::Memory(listener),
            tls_acceptor,
            session_manager,
            ingress,
        }
    }

    /// Start accepting connections until `cancel` is fired.
    pub async fn serve(
        &mut self,
        cancel: tokio_util::sync::CancellationToken,
    ) -> anyhow::Result<()> {
        let mut tasks = tokio::task::JoinSet::new();
        loop {
            tokio::select! {
                biased;
                _ = cancel.cancelled() => {
                    tasks.shutdown().await;
                    return Ok(());
                }
                Some(result) = tasks.join_next(), if !tasks.is_empty() => {
                    if let Err(error) = result {
                        warn!(%error, "Tunnel client task failed");
                    }
                }
                accepted = self.listener.accept() => {
                    let (stream, addr) = accepted?;
                    let ingress = self.ingress.clone();
                    let tls = self.tls_acceptor.clone();
                    let sessions = self.session_manager.clone();
                    tasks.spawn(async move {
                        if let Err(error) = handle_connection(stream, addr, tls, ingress, sessions).await {
                            debug!(%error, "Tunnel client disconnected");
                        }
                    });
                }
            }
        }
    }
}

impl GatewayListener {
    async fn accept(&mut self) -> std::io::Result<(BoxedTunnelIo, SocketAddr)> {
        match self {
            Self::System(listener) => {
                let (stream, address) = listener.accept().await?;
                Ok((Box::new(stream), address))
            }
            #[cfg(feature = "test-support")]
            Self::Memory(listener) => {
                let (stream, address) = listener.accept().await?;
                Ok((Box::new(stream), address))
            }
        }
    }
}

/// Handle a single mobile-client connection.
async fn handle_connection(
    stream: BoxedTunnelIo,
    peer_addr: SocketAddr,
    tls_acceptor: TlsAcceptor,
    ingress: Arc<TransparentIngress>,
    sessions: Arc<SessionManager>,
) -> anyhow::Result<()> {
    let connection_started = std::time::Instant::now();
    debug!(
        target: "qianlier_tunnel",
        peer = %peer_addr,
        "tunnel.connection.start"
    );

    // ── Step 1: TLS handshake ──
    let tls_stream = tls_acceptor.accept(stream).await?;
    info!(
        target: "qianlier_tunnel",
        peer = %peer_addr,
        elapsed_ms = connection_started.elapsed().as_millis(),
        "tunnel.connection.tls_ok"
    );
    let (mut reader, mut writer) = tokio::io::split(tls_stream);

    // ── Step 2: Read initial device claim ──
    let device_id = {
        let mut hdr_buf = [0u8; 6];
        reader.read_exact(&mut hdr_buf).await?;
        let hdr = FrameHeader::decode(&mut bytes::Bytes::copy_from_slice(&hdr_buf))
            .ok_or_else(|| anyhow::anyhow!("invalid initial frame header"))?;

        if hdr.frame_type != FrameType::Control {
            anyhow::bail!(
                "expected Control frame as first frame, got {:?}",
                hdr.frame_type
            );
        }

        let mut payload = vec![0u8; hdr.payload_length as usize];
        reader.read_exact(&mut payload).await?;
        let claim: serde_json::Value = serde_json::from_slice(&payload)?;
        let raw_id = claim["device_id"]
            .as_str()
            .ok_or_else(|| anyhow::anyhow!("missing device_id in control frame"))?
            .to_string();
        DeviceId(raw_id)
    };

    let conn = sessions
        .admit(device_id)
        .ok_or_else(|| anyhow::anyhow!("device not authorized"))?;
    let (incoming, rx) = mpsc::channel(16);
    let (tx, mut outgoing) = mpsc::channel(16);
    let read = async {
        while let Some((hdr, payload)) = read_frame(&mut reader).await? {
            sessions.touch(&conn.id);
            if hdr.frame_type == FrameType::Stream {
                let frame = StreamFrame::decode(payload)
                    .ok_or_else(|| anyhow::anyhow!("truncated stream frame"))?;
                incoming.send(frame).await?;
            }
        }
        Ok(())
    };
    let write = async {
        let mut seq = 0;
        while let Some(frame) = outgoing.recv().await {
            write_stream_frame(&mut writer, &frame, &mut seq).await?;
        }
        Ok(())
    };
    tokio::select! {
        biased;
        _ = conn.cancel.cancelled() => Ok(()),
        result = read => result,
        result = write => result,
        result = ingress.run(&conn, rx, tx) => result,
    }
}

/// Write a single StreamFrame to the TLS stream in wire format.
///
/// Layout: FrameHeader (6 bytes) + encoded StreamFrame payload.
async fn write_stream_frame<W: AsyncWriteExt + Unpin>(
    writer: &mut W,
    frame: &StreamFrame,
    seq: &mut u16,
) -> anyhow::Result<()> {
    // Encode the StreamFrame payload first to know its length
    let mut payload_buf = BytesMut::with_capacity(4 + frame.payload.len());
    frame.encode(&mut payload_buf);

    // Build and write the frame header
    let mut header_buf = BytesMut::with_capacity(6);
    let hdr = FrameHeader {
        frame_type: FrameType::Stream,
        sequence: *seq,
        payload_length: payload_buf.len() as u16,
    };
    hdr.encode(&mut header_buf);
    *seq = seq.wrapping_add(1);

    writer.write_all(&header_buf).await?;
    writer.write_all(&payload_buf).await?;

    Ok(())
}

/// Read a single frame header + payload from the stream.
async fn read_frame<R: AsyncReadExt + Unpin>(
    reader: &mut R,
) -> anyhow::Result<Option<(FrameHeader, bytes::Bytes)>> {
    let mut hdr_buf = [0u8; 6];
    match reader.read_exact(&mut hdr_buf).await {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e.into()),
    }

    let hdr = FrameHeader::decode(&mut bytes::Bytes::copy_from_slice(&hdr_buf))
        .ok_or_else(|| anyhow::anyhow!("invalid frame header"))?;

    if hdr.payload_length as usize > MAX_FRAME_PAYLOAD {
        anyhow::bail!("frame payload too large: {}", hdr.payload_length);
    }

    let mut payload = vec![0u8; hdr.payload_length as usize];
    reader.read_exact(&mut payload).await?;
    Ok(Some((hdr, bytes::Bytes::from(payload))))
}
