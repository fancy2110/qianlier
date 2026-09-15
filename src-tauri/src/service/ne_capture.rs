//! System-level packet capture fed by the macOS Network Extension.
//!
//! A signed `NEFilterPacketProvider` system extension runs inside the network
//! stack (as root) and forwards raw Layer-2 frames to the container app over a
//! Unix domain socket at a fixed `/tmp` path ([`SOCKET_PATH`]). This agent
//! listens on that socket, decodes the length-prefixed frames and reuses the
//! shared [`crate::service::capture_parser`] so the frontend sees the same
//! [`RawTraffic`] shape produced by the libpcap backend — without opening
//! `/dev/bpf` (which needs root and fails with "Permission denied").

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{
    Arc, Mutex,
    mpsc::{self, SyncSender},
};
use std::thread::{self, JoinHandle};

use anyhow::{Result, anyhow};
use tokio::io::AsyncReadExt;
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::broadcast;
use tokio_util::sync::CancellationToken;
use tracing::{debug, error, info, warn};

use crate::model::traffic::TrafficRecord;
use crate::service::agent::NetAgent;
use crate::service::capture_parser::{MAX_PACKET_BYTES, parse_packet};

/// Shared Unix socket path used by the container app and the extension. Fixed
/// under `/tmp` because the extension runs as root: its App Group container
/// resolves under `/var/root/Library/Group Containers/…` while the app uses
/// `~/Library/Group Containers/…`, so a `/tmp` path is the only common one.
pub(crate) const SOCKET_PATH: &str = "/tmp/qianlier-packets.sock";

/// Frame header: `direction:u8` + `timestamp_ms:i64 BE` + `length:u32 BE`.
const FRAME_HEADER_LEN: usize = 13;
const DIRECTION_OUTBOUND: u8 = 0;
const DIRECTION_INBOUND: u8 = 1;

#[derive(Debug)]
struct Frame {
    direction: u8,
    timestamp_ms: i64,
    payload: Vec<u8>,
}

/// Passive capture agent fed by the macOS Network Extension over a UDS.
pub(crate) struct SystemExtensionCapture {
    traffic_tx: broadcast::Sender<TrafficRecord>,
    running: Arc<AtomicBool>,
    cancel: CancellationToken,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl SystemExtensionCapture {
    pub(crate) fn new() -> Self {
        let (traffic_tx, _) = broadcast::channel(1024);
        Self {
            traffic_tx,
            running: Arc::new(AtomicBool::new(false)),
            cancel: CancellationToken::new(),
            thread: Mutex::new(None),
        }
    }

    fn spawn(&mut self) -> Result<()> {
        let (startup_tx, startup_rx) = mpsc::sync_channel::<Result<()>>(1);

        let running = self.running.clone();
        let traffic_tx = self.traffic_tx.clone();
        let cancel = self.cancel.clone();

        let handle = thread::Builder::new()
            .name("qianlier-ne-capture".to_string())
            .spawn(move || run(running, traffic_tx, cancel, startup_tx))
            .map_err(|e| anyhow!("Failed to spawn Network Extension capture thread: {e}"))?;
        self.thread
            .lock()
            .map_err(|e| anyhow!("Failed to lock NE capture thread handle: {e}"))?
            .replace(handle);

        startup_rx
            .recv()
            .map_err(|_| anyhow!("Network Extension capture thread exited during startup"))?
    }
}

impl Default for SystemExtensionCapture {
    fn default() -> Self {
        Self::new()
    }
}

impl NetAgent for SystemExtensionCapture {
    fn start(&mut self) -> Result<()> {
        if self.running.load(Ordering::SeqCst) {
            return Ok(());
        }
        self.spawn()
    }

    fn stop(&mut self) {
        if !self.running.swap(false, Ordering::SeqCst) {
            return;
        }
        info!(target: "qianlier_nepacket", "nepacket.stopping");
        self.cancel.cancel();
        if let Ok(mut guard) = self.thread.lock() {
            if let Some(handle) = guard.take() {
                if handle.join().is_err() {
                    warn!(target: "qianlier_nepacket", "NE capture thread panicked while stopping");
                }
            }
        }
    }

    fn subscribe(&self) -> broadcast::Receiver<TrafficRecord> {
        self.traffic_tx.subscribe()
    }

    fn name(&self) -> &'static str {
        "SystemExtensionCapture"
    }
}

pub(crate) fn factory_system_extension() -> Box<dyn NetAgent> {
    Box::new(SystemExtensionCapture::new())
}

fn run(
    running: Arc<AtomicBool>,
    traffic_tx: broadcast::Sender<TrafficRecord>,
    cancel: CancellationToken,
    startup_tx: SyncSender<Result<()>>,
) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(e) => {
            let _ = startup_tx.send(Err(anyhow!("Failed to build NE capture runtime: {e}")));
            return;
        }
    };

    runtime.block_on(async move {
        let socket_path = PathBuf::from(SOCKET_PATH);
        // Remove a stale socket left behind by a previous run.
        let _ = std::fs::remove_file(&socket_path);

        let listener = match UnixListener::bind(&socket_path) {
            Ok(listener) => listener,
            Err(e) => {
                let msg = format!(
                    "Failed to bind packet socket {}: {e}",
                    socket_path.display()
                );
                error!(target: "qianlier_nepacket", "{}", msg);
                let _ = startup_tx.send(Err(anyhow!(msg)));
                return;
            }
        };
        info!(
            target: "qianlier_nepacket",
            path = %socket_path.display(),
            "nepacket.listener.bound"
        );
        running.store(true, Ordering::SeqCst);
        let _ = startup_tx.send(Ok(()));

        loop {
            tokio::select! {
                _ = cancel.cancelled() => break,
                accepted = listener.accept() => match accepted {
                    Ok((stream, _)) => {
                        debug!(target: "qianlier_nepacket", "nepacket.connection.accepted");
                        tokio::spawn(relay_frames(stream, traffic_tx.clone(), cancel.clone()));
                    }
                    Err(e) => {
                        error!(target: "qianlier_nepacket", error = %e, "nepacket.accept.failed");
                        break;
                    }
                },
            }
        }

        drop(listener);
        let _ = std::fs::remove_file(&socket_path);
        running.store(false, Ordering::SeqCst);
        debug!(target: "qianlier_nepacket", "nepacket.listener.closed");
    });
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
                    packet_count += 1;
                    let mut raw = parse_packet(&frame.payload, frame.payload.len() as u64);
                    raw.timestamp = frame.timestamp_ms;
                    raw.metadata
                        .insert("capture_source".to_string(), "network_extension".to_string());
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
    let timestamp_ms = i64::from_be_bytes([
        header[1], header[2], header[3], header[4], header[5], header[6], header[7], header[8],
    ]);
    let length = u32::from_be_bytes([header[9], header[10], header[11], header[12]]) as usize;
    let capped = length.min(MAX_PACKET_BYTES);

    let mut payload = vec![0u8; capped];
    stream.read_exact(&mut payload).await?;

    Ok(Some(Frame {
        direction,
        timestamp_ms,
        payload,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[tokio::test]
    async fn decodes_direction_timestamp_and_payload() {
        let mut buf = Vec::new();
        buf.push(DIRECTION_INBOUND);
        buf.extend_from_slice(&1_700_000_000_000_i64.to_be_bytes());
        buf.extend_from_slice(&4u32.to_be_bytes());
        buf.extend_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]);

        let frame = read_frame(&mut Cursor::new(buf))
            .await
            .expect("valid frame")
            .expect("frame present");
        assert_eq!(frame.direction, DIRECTION_INBOUND);
        assert_eq!(frame.timestamp_ms, 1_700_000_000_000);
        assert_eq!(frame.payload, vec![0xDE, 0xAD, 0xBE, 0xEF]);
    }

    #[tokio::test]
    async fn clean_eof_yields_none() {
        let frame = read_frame(&mut Cursor::new(Vec::new())).await.unwrap();
        assert!(frame.is_none());
    }

    #[tokio::test]
    async fn oversized_length_is_capped_before_read() {
        let mut buf = Vec::new();
        buf.push(DIRECTION_OUTBOUND);
        buf.extend_from_slice(&1_i64.to_be_bytes());
        // Claim 1 MiB but provide only a few bytes; read must fail rather than
        // allocate 1 MiB of zeros. We assert it errors on the short read.
        buf.extend_from_slice(&(1024 * 1024u32).to_be_bytes());
        buf.extend_from_slice(&[1, 2, 3]);
        assert!(read_frame(&mut Cursor::new(buf)).await.is_err());
    }
}
