use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    thread,
};

use anyhow::Error;
use tokio::sync::broadcast;
use tracing::{debug, error, info, warn};

use crate::model::traffic::TrafficRecord;
use crate::service::capture_parser::parse_packet;
use crate::service::{
    agent::NetAgent, capture_context::CaptureContext, capture_source::CaptureSource,
    device::DeviceInfo,
};

pub(crate) const DEFAULT_LIVE_SNAPLEN: i32 = 65_535;

#[derive(Clone)]
pub(crate) struct CaptureStartOptions {
    source: CaptureSource,
    bpf_filter: Option<String>,
    promiscuous: bool,
    snaplen: i32,
}

impl CaptureStartOptions {
    pub(crate) fn new(device: DeviceInfo, bpf_filter: Option<String>, promiscuous: bool) -> Self {
        Self {
            source: CaptureSource::Device(device),
            bpf_filter: bpf_filter.and_then(|filter| {
                let trimmed = filter.trim();
                (!trimmed.is_empty()).then(|| trimmed.to_string())
            }),
            promiscuous,
            snaplen: DEFAULT_LIVE_SNAPLEN,
        }
    }

    /// Capture through the macOS Network Extension (system-level, no BPF).
    #[cfg(any(target_os = "macos", test))]
    pub(crate) fn system_extension() -> Self {
        Self {
            source: CaptureSource::SystemExtension,
            bpf_filter: None,
            promiscuous: false,
            snaplen: DEFAULT_LIVE_SNAPLEN,
        }
    }

    pub(crate) fn is_system_extension(&self) -> bool {
        matches!(self.source, CaptureSource::SystemExtension)
    }
}

pub(crate) struct CaptureService {
    target_device: Mutex<CaptureSource>,
    bpf_filter: Option<String>,
    promiscuous: bool,
    snaplen: i32,
    capture_running: Arc<AtomicBool>,
    capture_cancel: Mutex<Option<Arc<AtomicBool>>>,
    capture_handle: Mutex<Option<thread::JoinHandle<()>>>,
    traffic_tx: broadcast::Sender<TrafficRecord>,
}

impl CaptureService {
    pub fn new(options: CaptureStartOptions) -> Self {
        let (traffic_tx, _) = broadcast::channel(1024);
        CaptureService {
            target_device: Mutex::new(options.source),
            bpf_filter: options.bpf_filter,
            promiscuous: options.promiscuous,
            snaplen: options.snaplen,
            capture_running: Arc::new(AtomicBool::new(false)),
            capture_cancel: Mutex::new(None),
            capture_handle: Mutex::new(None),
            traffic_tx,
        }
    }

    fn connect_inner(&mut self) -> Result<(), Error> {
        if self.capture_running.load(Ordering::SeqCst) {
            info!(target: "qianlier_capture", "Capture is already running, disconnecting first");
        }

        let target = self.target_device.lock().map_err(|err| {
            let msg = format!("Failed to lock target device: {}", err);
            error!(target: "qianlier_capture", "{}", msg);
            anyhow::anyhow!(msg)
        })?;

        match &*target {
            CaptureSource::Device(device_info) => {
                let Some(capture_dev) = device_info.clone().into_capture() else {
                    anyhow::bail!("Not a capture device");
                };
                info!(target: "qianlier_capture", "Connecting to capture device: {}", capture_dev.name);
                let context = CaptureContext::from_source(
                    &target,
                    self.snaplen,
                    self.bpf_filter.as_deref(),
                    self.promiscuous,
                )?;

                match context {
                    CaptureContext::Live(live) => {
                        let traffic_tx = self.traffic_tx.clone();
                        let cancel = Arc::new(AtomicBool::new(false));
                        let running = self.capture_running.clone();
                        self.capture_cancel
                            .lock()
                            .map_err(|err| anyhow::anyhow!("Failed to lock cancel flag: {}", err))?
                            .replace(cancel.clone());
                        self.capture_running.store(true, Ordering::SeqCst);
                        let handle = thread::spawn(move || {
                            capture_loop_live(live, traffic_tx, cancel, running);
                        });
                        let mut guard = self.capture_handle.lock().map_err(|err| {
                            anyhow::anyhow!("Failed to lock capture handle: {}", err)
                        })?;
                        *guard = Some(handle);
                        info!(target: "qianlier_capture", "Capture loop started on device: {}", capture_dev.name);
                    }
                    CaptureContext::Offline(offline) => {
                        let traffic_tx = self.traffic_tx.clone();
                        let cancel = Arc::new(AtomicBool::new(false));
                        let running = self.capture_running.clone();
                        self.capture_cancel
                            .lock()
                            .map_err(|err| anyhow::anyhow!("Failed to lock cancel flag: {}", err))?
                            .replace(cancel.clone());
                        self.capture_running.store(true, Ordering::SeqCst);
                        let handle = thread::spawn(move || {
                            capture_loop_offline(offline, traffic_tx, cancel, running);
                        });
                        let mut guard = self.capture_handle.lock().map_err(|err| {
                            anyhow::anyhow!("Failed to lock capture handle: {}", err)
                        })?;
                        *guard = Some(handle);
                        info!(target: "qianlier_capture", "Offline capture loop started");
                    }
                }
            }
            CaptureSource::File(file_source) => {
                info!(target: "qianlier_capture", "Opening pcap file: {}", file_source.path);
                let context = CaptureContext::from_source(
                    &target,
                    self.snaplen,
                    self.bpf_filter.as_deref(),
                    self.promiscuous,
                )?;

                match context {
                    CaptureContext::Offline(offline) => {
                        let traffic_tx = self.traffic_tx.clone();
                        let cancel = Arc::new(AtomicBool::new(false));
                        let running = self.capture_running.clone();
                        self.capture_cancel
                            .lock()
                            .map_err(|err| anyhow::anyhow!("Failed to lock cancel flag: {}", err))?
                            .replace(cancel.clone());
                        self.capture_running.store(true, Ordering::SeqCst);
                        let handle = thread::spawn(move || {
                            capture_loop_offline(offline, traffic_tx, cancel, running);
                        });
                        let mut guard = self.capture_handle.lock().map_err(|err| {
                            anyhow::anyhow!("Failed to lock capture handle: {}", err)
                        })?;
                        *guard = Some(handle);
                        info!(target: "qianlier_capture", "File capture loop started: {}", file_source.path);
                    }
                    CaptureContext::Live(_) => {
                        anyhow::bail!("Unexpected live context for file source")
                    }
                }
            }
            CaptureSource::None => {
                anyhow::bail!("Capture requires a selected source")
            }
            CaptureSource::SystemExtension => {
                anyhow::bail!("System Extension capture is handled by its own agent")
            }
        }

        Ok(())
    }
}

impl NetAgent for CaptureService {
    fn start(&mut self) -> Result<(), anyhow::Error> {
        if self.capture_running.load(Ordering::SeqCst) {
            return Ok(());
        }

        self.connect_inner()?;
        Ok(())
    }

    fn stop(&mut self) {
        if !self.capture_running.load(Ordering::SeqCst) {
            return;
        }

        info!(target: "qianlier_capture", "Disconnecting capture...");
        if let Ok(mut guard) = self.capture_cancel.lock() {
            if let Some(cancel) = guard.take() {
                cancel.store(true, Ordering::SeqCst);
            }
        } else {
            warn!(target: "qianlier_capture", "Failed to lock capture cancel flag during disconnect");
        }

        if let Ok(mut guard) = self.capture_handle.lock() {
            if let Some(handle) = guard.take() {
                debug!(target: "qianlier_capture", "Waiting for capture thread to finish...");
                drop(guard);
                match handle.join() {
                    Ok(()) => info!(target: "qianlier_capture", "Capture thread joined"),
                    Err(_) => {
                        error!(target: "qianlier_capture", "Capture thread panicked while stopping")
                    }
                }
            }
        } else {
            warn!(target: "qianlier_capture", "Failed to lock capture handle during disconnect");
        }

        self.capture_running.store(false, Ordering::SeqCst);
    }

    fn subscribe(&self) -> broadcast::Receiver<TrafficRecord> {
        self.traffic_tx.subscribe()
    }

    fn name(&self) -> &'static str {
        "Capture"
    }
}

pub(crate) fn factory_capture(options: CaptureStartOptions) -> Box<dyn NetAgent> {
    Box::new(CaptureService::new(options))
}

fn capture_loop_live(
    mut live: crate::service::capture_context::Live,
    traffic_tx: broadcast::Sender<TrafficRecord>,
    cancel: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
) {
    loop {
        if cancel.load(Ordering::SeqCst) {
            info!(target: "qianlier_capture", "Live capture cancelled");
            break;
        }
        match live.cap.next_packet() {
            Ok(packet) => {
                debug!(target: "qianlier_capture", "Captured packet: {} bytes from device", packet.data.len());
                let record =
                    TrafficRecord::Capture(parse_packet(packet.data, packet.header.len as u64));
                if let Err(err) = traffic_tx.send(record) {
                    debug!(target: "qianlier_capture", "No capture traffic subscribers available: {}", err);
                }
            }
            Err(pcap::Error::TimeoutExpired) => {
                continue;
            }
            Err(e) => {
                error!(target: "qianlier_capture", "Error reading packet: {}", e);
                break;
            }
        }
    }
    running.store(false, Ordering::SeqCst);
    info!(target: "qianlier_capture", "Live capture loop ended");
}

fn capture_loop_offline(
    mut offline: crate::service::capture_context::Offline,
    traffic_tx: broadcast::Sender<TrafficRecord>,
    cancel: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
) {
    let mut packet_count: u64 = 0;
    loop {
        if cancel.load(Ordering::SeqCst) {
            info!(
                target: "qianlier_capture",
                "Offline capture cancelled, {} packets processed",
                packet_count
            );
            break;
        }

        match offline.next_packet() {
            Ok(packet) => {
                packet_count += 1;
                debug!(
                    target: "qianlier_capture",
                    "Read offline packet #{}: {} bytes",
                    packet_count,
                    packet.data.len()
                );
                let record =
                    TrafficRecord::Capture(parse_packet(packet.data, packet.header.len as u64));
                if let Err(err) = traffic_tx.send(record) {
                    debug!(target: "qianlier_capture", "No capture traffic subscribers available: {}", err);
                }
            }
            Err(pcap::Error::NoMorePackets) => {
                info!(
                    target: "qianlier_capture",
                    "Offline capture complete, {} packets processed",
                    packet_count
                );
                break;
            }
            Err(e) => {
                error!(target: "qianlier_capture", "Error reading offline packet: {}", e);
                break;
            }
        }
    }
    info!(
        target: "qianlier_capture",
        "Offline capture loop ended, total packets: {}",
        packet_count
    );
    running.store(false, Ordering::SeqCst);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::capture_parser::MAX_PACKET_BYTES;
    use crate::service::device::CaptureDevice;

    fn test_device() -> DeviceInfo {
        DeviceInfo::Capture(CaptureDevice {
            name: "test0".to_string(),
            desc: None,
            addresses: Vec::new(),
            link_type: 0,
            version: String::new(),
        })
    }

    #[test]
    fn capture_start_options_trim_filter_and_use_full_snaplen() {
        let options =
            CaptureStartOptions::new(test_device(), Some("  tcp port 443  ".to_string()), true);
        assert_eq!(options.bpf_filter.as_deref(), Some("tcp port 443"));
        assert!(options.promiscuous);
        assert_eq!(options.snaplen, DEFAULT_LIVE_SNAPLEN);
    }

    #[test]
    fn capture_start_options_drop_empty_filter() {
        let options = CaptureStartOptions::new(test_device(), Some("  ".to_string()), false);
        assert_eq!(options.bpf_filter, None);
        assert!(!options.promiscuous);
    }

    #[test]
    fn short_packet_reports_raw_size() {
        let packet = [0_u8; 8];
        let parsed = parse_packet(&packet, packet.len() as u64);
        assert_eq!(parsed.protocol, "RAW");
        assert_eq!(parsed.size, 8);
        assert_eq!(parsed.raw_bytes, packet);
    }

    #[test]
    fn parses_ipv4_tcp_fixture_and_preserves_original_bytes() {
        let mut packet = vec![0_u8; 54];
        packet[12..14].copy_from_slice(&0x0800_u16.to_be_bytes());
        packet[14] = 0x45;
        packet[23] = 6;
        packet[26..30].copy_from_slice(&[192, 168, 1, 10]);
        packet[30..34].copy_from_slice(&[93, 184, 216, 34]);
        packet[34..36].copy_from_slice(&51_234_u16.to_be_bytes());
        packet[36..38].copy_from_slice(&443_u16.to_be_bytes());

        let parsed = parse_packet(&packet, packet.len() as u64);

        assert_eq!(parsed.raw_bytes, packet);
        assert_eq!(parsed.source, "192.168.1.10");
        assert_eq!(parsed.destination, "93.184.216.34");
        assert_eq!(parsed.protocol, "TCP");
        assert_eq!(
            parsed
                .layers
                .iter()
                .map(|layer| layer.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Ethernet", "IPv4", "TCP"]
        );
        assert_eq!(parsed.layers[2].fields[1].value, "443");
    }

    #[test]
    fn bounds_ipc_packet_bytes_and_marks_truncation() {
        let packet = vec![0_u8; MAX_PACKET_BYTES + 100];
        let parsed = parse_packet(&packet, packet.len() as u64);
        assert_eq!(parsed.raw_bytes.len(), MAX_PACKET_BYTES);
        assert!(parsed.truncated);
    }
}
