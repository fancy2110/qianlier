use bytes::BytesMut;
use std::net::SocketAddr;
use std::sync::Arc;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_rustls::TlsAcceptor;
use tracing::{debug, error, info, warn};

use tunnel_core::framing::{FrameHeader, FrameType, StreamFrame};
use tunnel_core::session::{SessionState, TunnelSession};
use tunnel_core::types::DeviceId;

use crate::ingress::TransparentIngress;
use crate::session_manager::SessionManager;

/// Maximum frame payload in bytes — must match `tunnel-core`.
const MAX_FRAME_PAYLOAD: usize = 65535;

/// Accepts encrypted tunnel connections from mobile clients.
pub struct TunnelAcceptor {
    bind_addr: SocketAddr,
    tls_acceptor: TlsAcceptor,
    session_manager: Arc<SessionManager>,
    ingress: Arc<TransparentIngress>,
}

impl TunnelAcceptor {
    pub fn new(
        bind_addr: SocketAddr,
        tls_acceptor: TlsAcceptor,
        session_manager: Arc<SessionManager>,
        ingress: Arc<TransparentIngress>,
    ) -> Self {
        Self {
            bind_addr,
            tls_acceptor,
            session_manager,
            ingress,
        }
    }

    /// Start accepting connections until `cancel` is fired.
    pub async fn serve(&self, cancel: tokio_util::sync::CancellationToken) -> anyhow::Result<()> {
        let listener = TcpListener::bind(&self.bind_addr).await?;
        info!("Tunnel acceptor listening on {}", self.bind_addr);

        loop {
            tokio::select! {
                _ = cancel.cancelled() => {
                    info!("Tunnel acceptor shutting down");
                    return Ok(());
                }
                result = listener.accept() => {
                    match result {
                        Ok((stream, addr)) => {
                            let ingress = self.ingress.clone();
                            let tls = self.tls_acceptor.clone();
                            let sessions = self.session_manager.clone();
                            tokio::spawn(async move {
                                if let Err(e) = handle_connection(stream, addr, tls, ingress, sessions).await {
                                    warn!("Tunnel connection from {} closed: {}", addr, e);
                                    #[cfg(debug_assertions)]
                                    eprintln!("[tunnel-validation] connection from {addr} failed: {e:#}");
                                }
                            });
                        }
                        Err(e) => {
                            error!("Tunnel accept error: {}", e);
                        }
                    }
                }
            }
        }
    }
}

/// Handle a single mobile-client connection.
async fn handle_connection(
    stream: TcpStream,
    peer_addr: SocketAddr,
    tls_acceptor: TlsAcceptor,
    ingress: Arc<TransparentIngress>,
    sessions: Arc<SessionManager>,
) -> anyhow::Result<()> {
    debug!("New tunnel connection from {}", peer_addr);

    // ── Step 1: TLS handshake ──
    let tls_stream = tls_acceptor.accept(stream).await?;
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

    info!("Device {} connected from {}", device_id.0, peer_addr);

    // ── Step 3: Create frame-writer channel ──
    // StreamFrames produced by the ingress are sent through this channel and
    // written to the TLS stream by a dedicated writer task.
    let (frame_tx, mut frame_rx) = mpsc::unbounded_channel::<StreamFrame>();
    ingress.register_frame_sender(&device_id, frame_tx);

    // Spawn the frame-writer task: encodes StreamFrames into wire format and
    // writes them to the TLS write half.
    let mut write_seq: u16 = 0;
    tokio::spawn(async move {
        while let Some(frame) = frame_rx.recv().await {
            if let Err(e) = write_stream_frame(&mut writer, &frame, &mut write_seq).await {
                debug!("Frame writer for device {} closed: {}", peer_addr, e);
                break;
            }
        }
        debug!("Frame writer for device {} ended", peer_addr);
    });

    // ── Step 4: Device authorization ──
    if !sessions.is_device_authorized(&device_id) {
        warn!("Unauthorized device {} rejected", device_id.0);
        ingress.unregister_frame_sender(&device_id);
        anyhow::bail!("device not authorized");
    }

    // ── Step 5: Register session ──
    let mut session = TunnelSession::new(device_id.0.clone());
    session.state = SessionState::Active;
    let session_id = session.session_id.clone();
    sessions.register(session_id.clone(), session);

    // ── Step 6: Frame read loop ──
    let mut seq: u16 = 0;
    loop {
        let result = read_frame(&mut reader).await;
        match result {
            Ok(Some((hdr, payload))) => {
                sessions.touch(&session_id);
                // Basic sequence check (anti-replay for P1)
                if hdr.sequence <= seq && hdr.sequence != 0 {
                    debug!(
                        "Out-of-order frame from {}: seq {} <= {}",
                        device_id.0, hdr.sequence, seq
                    );
                }
                seq = hdr.sequence;

                match hdr.frame_type {
                    FrameType::Stream => {
                        let sf = StreamFrame::decode(payload)
                            .ok_or_else(|| anyhow::anyhow!("truncated stream frame"))?;

                        let ingress = ingress.clone();
                        let dev_id = DeviceId(device_id.0.clone());
                        let sid2 = session_id.clone();

                        tokio::spawn(async move {
                            if let Err(e) = ingress.handle_stream_frame(&sf, &dev_id, &sid2).await {
                                warn!(
                                    "Stream {} from device {} failed: {}",
                                    sf.stream_id, dev_id.0, e
                                );
                            }
                        });
                    }
                    FrameType::Control => {
                        debug!(
                            "Control frame from {}: {} bytes",
                            device_id.0, hdr.payload_length
                        );
                    }
                    FrameType::Padding => {
                        // Drop
                    }
                }
            }
            Ok(None) => {
                debug!("Tunnel connection from {} closed cleanly", device_id.0);
                break;
            }
            Err(e) => {
                warn!("Tunnel read error from {}: {}", device_id.0, e);
                break;
            }
        }
    }

    sessions.remove(&session_id);
    ingress.unregister_frame_sender(&device_id);
    info!("Tunnel session {} ended", session_id);
    Ok(())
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
