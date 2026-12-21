//! System-level packet capture fed by the macOS Network Extension.
//!
//! A signed `NEFilterPacketProvider` system extension runs inside the network
//! stack (as root) and forwards raw IP packets to the container app over a
//! Unix domain socket at a fixed `/tmp` path ([`SOCKET_PATH`]). This agent
//! listens on that socket, decodes the length-prefixed frames and reuses the
//! shared [`crate::service::capture_parser`] so the frontend sees the same
//! [`RawTraffic`] shape produced by the libpcap backend — without opening
//! `/dev/bpf` (which needs root and fails with "Permission denied").

use super::capture::CaptureExit;
use std::path::PathBuf;
use std::sync::mpsc::{self, SyncSender};
use std::thread::{self, JoinHandle};

use anyhow::{Result, anyhow};
use tokio::io::AsyncReadExt;
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;
use tracing::{debug, error, info, warn};

use crate::model::traffic::TrafficRecord;
use crate::service::agent::NetAgent;
use crate::service::capture_parser::{MAX_PACKET_BYTES, parse_ip_packet};

/// Shared Unix socket path used by the container app and the extension. Fixed
/// under `/tmp` because the extension runs as root: its App Group container
/// resolves under `/var/root/Library/Group Containers/…` while the app uses
/// `~/Library/Group Containers/…`, so a `/tmp` path is the only common one.
pub(crate) const SOCKET_PATH: &str = "/tmp/qianlier-packets.sock";

/// Frame header: direction(1) + timestamp_ms(8) + interface_name(32) +
/// captured_length(4) + original_length(4).
const FRAME_HEADER_LEN: usize = 49;
const TIMESTAMP_LEN: usize = 8;
const INTERFACE_NAME_LEN: usize = 32;
const LENGTH_LEN: usize = 4;
const DIRECTION_OUTBOUND: u8 = 0;
const DIRECTION_INBOUND: u8 = 1;

#[derive(Debug)]
struct Frame {
    direction: u8,
    timestamp_ms: i64,
    interface_name: String,
    payload: Vec<u8>,
    original_length: u64,
}

/// Passive capture agent fed by the macOS Network Extension over a UDS.
pub(crate) struct SystemExtensionCapture {
    traffic_tx: broadcast::Sender<TrafficRecord>,
    exit: Option<CaptureExit>,
    cancel: CancellationToken,
    thread: Option<JoinHandle<()>>,
}

impl NetAgent for SystemExtensionCapture {
    fn start(&mut self) -> Result<()> {
        if self.thread.is_some() {
            return Ok(());
        }
        let (startup_tx, startup_rx) = mpsc::sync_channel::<Result<()>>(1);
        let traffic_tx = self.traffic_tx.clone();
        let cancel = self.cancel.clone();
        let exit = self
            .exit
            .take()
            .ok_or_else(|| anyhow!("System capture already stopped"))?;
        self.thread = Some(
            thread::Builder::new()
                .name("qianlier-ne-capture".to_string())
                .spawn(move || {
                    let result = run(traffic_tx, cancel, startup_tx);
                    if exit.send(result).is_err() {
                        debug!("Capture monitor closed");
                    }
                })
                .map_err(|e| anyhow!("Failed to spawn Network Extension capture thread: {e}"))?,
        );
        startup_rx
            .recv()
            .map_err(|_| anyhow!("Network Extension capture thread exited during startup"))?
    }

    fn stop(&mut self) {
        self.cancel.cancel();
        if let Some(handle) = self.thread.take()
            && handle.join().is_err()
        {
            warn!(target: "qianlier_nepacket", "NE capture thread panicked while stopping");
        }
    }

    fn subscribe(&self) -> broadcast::Receiver<TrafficRecord> {
        self.traffic_tx.subscribe()
    }

    fn name(&self) -> &'static str {
        "SystemExtensionCapture"
    }
}

pub(crate) fn factory_system_extension(exit: CaptureExit) -> Box<dyn NetAgent> {
    Box::new(SystemExtensionCapture {
        traffic_tx: broadcast::channel(1024).0,
        exit: Some(exit),
        cancel: CancellationToken::new(),
        thread: None,
    })
}

fn run(
    traffic_tx: broadcast::Sender<TrafficRecord>,
    cancel: CancellationToken,
    startup_tx: SyncSender<Result<()>>,
) -> Result<()> {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            let message = format!("Failed to build NE capture runtime: {e}");
            if let Err(error) = startup_tx.send(Err(anyhow!(message))) {
                warn!(target: "qianlier_nepacket", %error, "nepacket.startup_channel_closed");
            }
            return Ok(());
        }
    };

    runtime.block_on(async move {
        let socket_path = PathBuf::from(SOCKET_PATH);
        // Remove a stale socket left behind by a previous run.
        if let Err(error) = std::fs::remove_file(&socket_path) {
            debug!(target: "qianlier_nepacket", path = %socket_path.display(), %error, "nepacket.stale_socket_remove_failed");
        }

        let listener = match UnixListener::bind(&socket_path) {
            Ok(listener) => listener,
            Err(e) => {
                let msg = format!(
                    "Failed to bind packet socket {}: {e}",
                    socket_path.display()
                );
                error!(target: "qianlier_nepacket", "{}", msg);
                if let Err(error) = startup_tx.send(Err(anyhow!(msg))) {
                    warn!(target: "qianlier_nepacket", %error, "nepacket.startup_channel_closed");
                }
                return Ok(());
            }
        };
        info!(
            target: "qianlier_nepacket",
            path = %socket_path.display(),
            "nepacket.listener.bound"
        );

        if let Err(error) = startup_tx.send(Ok(())) {
            warn!(target: "qianlier_nepacket", %error, "nepacket.startup_channel_closed");
        }

        let result = loop {
            tokio::select! {
                _ = cancel.cancelled() => break Ok(()),
                accepted = listener.accept() => match accepted {
                    Ok((stream, _)) => {
                        debug!(target: "qianlier_nepacket", "nepacket.connection.accepted");
                        tokio::spawn(relay_frames(stream, traffic_tx.clone(), cancel.clone()));
                    }
                    Err(e) => {
                        error!(target: "qianlier_nepacket", error = %e, "nepacket.accept.failed");
                        break Err(anyhow!("Network Extension listener failed: {e}"));
                    }
                },
            }
        };

        drop(listener);
        if let Err(error) = std::fs::remove_file(&socket_path) {
            debug!(target: "qianlier_nepacket", path = %socket_path.display(), %error, "nepacket.socket_remove_failed_on_close");
        }
        debug!(target: "qianlier_nepacket", "nepacket.listener.closed");
        result
    })
}

async fn relay_frames(
    mut stream: UnixStream,
    traffic_tx: broadcast::Sender<TrafficRecord>,
    cancel: CancellationToken,
) {
    let mut packet_count: u64 = 0;
    loop {
        tokio::select! {
            _ = cancel.cancelled() => break,
            frame = read_frame(&mut stream) => match frame {
                Ok(Some(frame)) => {
                    let mut raw = parse_ip_packet(&frame.payload, frame.original_length);
                    raw.timestamp = frame.timestamp_ms;
                    raw.metadata
                        .insert("capture_source".to_string(), "network_extension".to_string());
                    if !frame.interface_name.is_empty() {
                        raw.metadata.insert("interface".to_string(), frame.interface_name);
                    }
                    raw.metadata.insert(
                        "direction".to_string(),
                        match frame.direction {
                            DIRECTION_OUTBOUND => "outbound",
                            DIRECTION_INBOUND => "inbound",
                            _ => "unknown",
                        }
                        .to_string(),
                    );
                    if traffic_tx.send(TrafficRecord::Capture(raw)).is_err() {
                        debug!(target: "qianlier_nepacket", "nepacket.no_subscribers");
                        break;
                    }
                    packet_count += 1;
                }
                Ok(None) => break, // extension closed this connection
                Err(e) => {
                    warn!(target: "qianlier_nepacket", error = %e, "nepacket.frame.read_error");
                    break;
                }
            },
        }
    }
    debug!(
        target: "qianlier_nepacket",
        packet_count, "nepacket.relay.ended"
    );
}

async fn read_frame<R: tokio::io::AsyncRead + Unpin>(stream: &mut R) -> Result<Option<Frame>> {
    let mut header = [0u8; FRAME_HEADER_LEN];
    match stream.read_exact(&mut header).await {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e.into()),
    }

    let direction = header[0];
    let timestamp_start = 1;
    let interface_start = timestamp_start + TIMESTAMP_LEN;
    let captured_length_start = interface_start + INTERFACE_NAME_LEN;
    let original_length_start = captured_length_start + LENGTH_LEN;
    let timestamp_ms = i64::from_be_bytes(
        header[timestamp_start..interface_start]
            .try_into()
            .map_err(|error: std::array::TryFromSliceError| anyhow::anyhow!(error))?,
    );
    let interface_name = String::from_utf8_lossy(&header[interface_start..captured_length_start])
        .trim_end_matches('\0')
        .to_string();
    let captured_length = u32::from_be_bytes(
        header[captured_length_start..original_length_start]
            .try_into()
            .map_err(|error: std::array::TryFromSliceError| anyhow::anyhow!(error))?,
    );
    let original_length = u32::from_be_bytes(
        header[original_length_start..FRAME_HEADER_LEN]
            .try_into()
            .map_err(|error: std::array::TryFromSliceError| anyhow::anyhow!(error))?,
    );
    if original_length < captured_length {
        anyhow::bail!("NE frame original length is shorter than captured length");
    }
    let capped = captured_length.min(MAX_PACKET_BYTES as u32) as usize;

    let mut payload = vec![0u8; capped];
    stream.read_exact(&mut payload).await?;

    Ok(Some(Frame {
        direction,
        timestamp_ms,
        interface_name,
        payload,
        original_length: u64::from(original_length),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn frame(payload: &[u8], interface: &str, original_length: u32) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.push(DIRECTION_INBOUND);
        buf.extend_from_slice(&1_700_000_000_000_i64.to_be_bytes());
        let mut name = interface.as_bytes().to_vec();
        name.resize(INTERFACE_NAME_LEN, 0);
        buf.extend_from_slice(&name);
        buf.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        buf.extend_from_slice(&original_length.to_be_bytes());
        buf.extend_from_slice(payload);
        buf
    }

    #[tokio::test]
    async fn decodes_direction_timestamp_interface_and_payload() {
        let buf = frame(&[0xDE, 0xAD, 0xBE, 0xEF], "en0", 4);

        let frame = read_frame(&mut Cursor::new(buf))
            .await
            .expect("valid frame")
            .expect("frame present");
        assert_eq!(frame.direction, DIRECTION_INBOUND);
        assert_eq!(frame.timestamp_ms, 1_700_000_000_000);
        assert_eq!(frame.interface_name, "en0");
        assert_eq!(frame.payload, vec![0xDE, 0xAD, 0xBE, 0xEF]);
        assert_eq!(frame.original_length, 4);
    }

    #[tokio::test]
    async fn clean_eof_yields_none() {
        let frame = read_frame(&mut Cursor::new(Vec::new())).await.unwrap();
        assert!(frame.is_none());
    }

    #[tokio::test]
    async fn inconsistent_lengths_are_rejected() {
        let buf = frame(&[1, 2, 3, 4], "en0", 3);
        assert!(read_frame(&mut Cursor::new(buf)).await.is_err());
    }

    #[tokio::test]
    async fn oversized_length_is_capped_before_read() {
        let mut buf = Vec::new();
        buf.push(DIRECTION_OUTBOUND);
        buf.extend_from_slice(&1_i64.to_be_bytes());
        let mut name = [0u8; INTERFACE_NAME_LEN];
        name[..3].copy_from_slice(b"en0");
        buf.extend_from_slice(&name);
        // Claim 1 MiB but provide only a few bytes; read must fail rather than
        // allocate 1 MiB of zeros. We assert it errors on the short read.
        buf.extend_from_slice(&(1024 * 1024u32).to_be_bytes());
        buf.extend_from_slice(&(1024 * 1024u32).to_be_bytes());
        buf.extend_from_slice(&[1, 2, 3]);
        assert!(read_frame(&mut Cursor::new(buf)).await.is_err());
    }
}
