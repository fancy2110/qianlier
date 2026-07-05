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

use crate::model::traffic::{RawTraffic, TrafficRecord};
use crate::service::{
    agent::NetAgent, capture_context::CaptureContext, capture_source::CaptureSource,
    device::DeviceInfo,
};

pub(crate) const DEFAULT_LIVE_SNAPLEN: i32 = 65_535;

#[derive(Clone)]
pub(crate) struct PcapStartOptions {
    source: CaptureSource,
    bpf_filter: Option<String>,
    snaplen: i32,
}

impl PcapStartOptions {
    pub(crate) fn new(device: DeviceInfo, bpf_filter: Option<String>) -> Self {
        Self {
            source: CaptureSource::Device(device),
            bpf_filter: bpf_filter.and_then(|filter| {
                let trimmed = filter.trim();
                (!trimmed.is_empty()).then(|| trimmed.to_string())
            }),
            snaplen: DEFAULT_LIVE_SNAPLEN,
        }
    }
}

pub(crate) struct PcapService {
    target_device: Mutex<CaptureSource>,
    bpf_filter: Option<String>,
    snaplen: i32,
    capture_running: Arc<AtomicBool>,
    capture_cancel: Mutex<Option<Arc<AtomicBool>>>,
    capture_handle: Mutex<Option<thread::JoinHandle<()>>>,
    traffic_tx: broadcast::Sender<TrafficRecord>,
}

impl PcapService {
    pub fn new(options: PcapStartOptions) -> Self {
        let (traffic_tx, _) = broadcast::channel(1024);
        PcapService {
            target_device: Mutex::new(options.source),
            bpf_filter: options.bpf_filter,
            snaplen: options.snaplen,
            capture_running: Arc::new(AtomicBool::new(false)),
            capture_cancel: Mutex::new(None),
            capture_handle: Mutex::new(None),
            traffic_tx,
        }
    }

    fn connect_inner(&mut self) -> Result<(), Error> {
        if self.capture_running.load(Ordering::SeqCst) {
            info!("Capture is already running, disconnecting first");
        }

        let target = self.target_device.lock().map_err(|err| {
            let msg = format!("Failed to lock target device: {}", err);
            error!("{}", msg);
            anyhow::anyhow!(msg)
        })?;

        match &*target {
            CaptureSource::Device(device_info) => {
                let Some(pcap_dev) = device_info.clone().into_pcap() else {
                    anyhow::bail!("Not a pcap device");
                };
                info!("Connecting to pcap device: {}", pcap_dev.name);
                let context =
                    CaptureContext::from_source(&target, self.snaplen, self.bpf_filter.as_deref())?;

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
                        info!("Pcap capture loop started on device: {}", pcap_dev.name);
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
                        info!("Offline pcap capture loop started");
                    }
                }
            }
            CaptureSource::File(file_source) => {
                info!("Opening pcap file: {}", file_source.path);
                let context =
                    CaptureContext::from_source(&target, self.snaplen, self.bpf_filter.as_deref())?;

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
                        info!("File capture loop started: {}", file_source.path);
                    }
                    CaptureContext::Live(_) => {
                        anyhow::bail!("Unexpected live context for file source")
                    }
                }
            }
            CaptureSource::None => {
                anyhow::bail!("PCAP capture requires a selected source")
            }
        }

        Ok(())
    }
}

impl NetAgent for PcapService {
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

        info!("Disconnecting capture...");
        if let Ok(mut guard) = self.capture_cancel.lock() {
            if let Some(cancel) = guard.take() {
                cancel.store(true, Ordering::SeqCst);
            }
        } else {
            warn!("Failed to lock capture cancel flag during disconnect");
        }

        if let Ok(mut guard) = self.capture_handle.lock() {
            if let Some(handle) = guard.take() {
                debug!("Waiting for capture thread to finish...");
                drop(guard);
                match handle.join() {
                    Ok(()) => info!("Capture thread joined"),
                    Err(_) => error!("Capture thread panicked while stopping"),
                }
            }
        } else {
            warn!("Failed to lock capture handle during disconnect");
        }

        self.capture_running.store(false, Ordering::SeqCst);
    }

    fn subscribe(&self) -> broadcast::Receiver<TrafficRecord> {
        self.traffic_tx.subscribe()
    }

    fn name(&self) -> &'static str {
        "Pcap"
    }
}

pub(crate) fn factory_pcap(options: PcapStartOptions) -> Box<dyn NetAgent> {
    Box::new(PcapService::new(options))
}

fn capture_loop_live(
    mut live: crate::service::capture_context::Live,
    traffic_tx: broadcast::Sender<TrafficRecord>,
    cancel: Arc<AtomicBool>,
    running: Arc<AtomicBool>,
) {
    loop {
        if cancel.load(Ordering::SeqCst) {
            info!("Live capture cancelled");
            break;
        }
        match live.cap.next_packet() {
            Ok(packet) => {
                debug!("Captured packet: {} bytes from device", packet.data.len());
                let record =
                    TrafficRecord::Pcap(parse_packet(packet.data, packet.header.len as u64));
                if let Err(err) = traffic_tx.send(record) {
                    debug!("No pcap traffic subscribers available: {}", err);
                }
            }
            Err(pcap::Error::TimeoutExpired) => {
                continue;
            }
            Err(e) => {
                error!("Error reading packet: {}", e);
                break;
            }
        }
    }
    running.store(false, Ordering::SeqCst);
    info!("Live capture loop ended");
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
                "Offline capture cancelled, {} packets processed",
                packet_count
            );
            break;
        }

        match offline.next_packet() {
            Ok(packet) => {
                packet_count += 1;
                debug!(
                    "Read offline packet #{}: {} bytes",
                    packet_count,
                    packet.data.len()
                );
                let record =
                    TrafficRecord::Pcap(parse_packet(packet.data, packet.header.len as u64));
                if let Err(err) = traffic_tx.send(record) {
                    debug!("No pcap traffic subscribers available: {}", err);
                }
            }
            Err(pcap::Error::NoMorePackets) => {
                info!(
                    "Offline capture complete, {} packets processed",
                    packet_count
                );
                break;
            }
            Err(e) => {
                error!("Error reading offline packet: {}", e);
                break;
            }
        }
    }
    info!(
        "Offline capture loop ended, total packets: {}",
        packet_count
    );
    running.store(false, Ordering::SeqCst);
}

/// Parse Ethernet/IP/TCP/UDP packet headers to extract source, destination, protocol, and size.
/// Falls back gracefully on parse errors — returns empty strings for unparseable fields.
const MAX_PACKET_BYTES: usize = 16 * 1024;

fn parse_packet(data: &[u8], original_length: u64) -> RawTraffic {
    use crate::model::traffic::{PacketField, ProtocolLayer};
    let bytes = &data[..data.len().min(MAX_PACKET_BYTES)];
    let mut traffic = RawTraffic {
        timestamp: chrono::Utc::now().timestamp_millis(),
        source: String::new(),
        destination: String::new(),
        protocol: "RAW".to_string(),
        size: original_length,
        metadata: std::collections::HashMap::new(),
        raw_bytes: bytes.to_vec(),
        captured_length: bytes.len() as u64,
        truncated: original_length > bytes.len() as u64,
        layers: Vec::new(),
    };
    if bytes.len() < 14 {
        return traffic;
    }
    let ethertype = u16::from_be_bytes([bytes[12], bytes[13]]);
    traffic.layers.push(ProtocolLayer {
        name: "Ethernet".to_string(),
        summary: format!("EtherType 0x{ethertype:04x}"),
        offset: 0,
        length: 14,
        fields: vec![
            PacketField {
                name: "Destination MAC".to_string(),
                value: mac(&bytes[0..6]),
                offset: 0,
                length: 6,
            },
            PacketField {
                name: "Source MAC".to_string(),
                value: mac(&bytes[6..12]),
                offset: 6,
                length: 6,
            },
            PacketField {
                name: "EtherType".to_string(),
                value: format!("0x{ethertype:04x}"),
                offset: 12,
                length: 2,
            },
        ],
    });
    match ethertype {
        0x0800 => parse_ipv4(bytes, &mut traffic),
        0x86dd => parse_ipv6(bytes, &mut traffic),
        0x0806 => traffic.protocol = "ARP".to_string(),
        _ => traffic.protocol = "L2".to_string(),
    }
    traffic
}

fn parse_ipv4(bytes: &[u8], traffic: &mut RawTraffic) {
    use crate::model::traffic::{PacketField, ProtocolLayer};
    let offset = 14;
    if bytes.len() < offset + 20 {
        traffic.protocol = "Malformed IPv4".to_string();
        return;
    }
    let header_len = usize::from(bytes[offset] & 0x0f) * 4;
    if header_len < 20 || bytes.len() < offset + header_len {
        traffic.protocol = "Malformed IPv4".to_string();
        return;
    }
    let source = std::net::Ipv4Addr::new(
        bytes[offset + 12],
        bytes[offset + 13],
        bytes[offset + 14],
        bytes[offset + 15],
    )
    .to_string();
    let destination = std::net::Ipv4Addr::new(
        bytes[offset + 16],
        bytes[offset + 17],
        bytes[offset + 18],
        bytes[offset + 19],
    )
    .to_string();
    let protocol = bytes[offset + 9];
    traffic.source = source.clone();
    traffic.destination = destination.clone();
    traffic.layers.push(ProtocolLayer {
        name: "IPv4".to_string(),
        summary: format!("{source} -> {destination}"),
        offset,
        length: header_len,
        fields: vec![
            PacketField {
                name: "Source".to_string(),
                value: source,
                offset: offset + 12,
                length: 4,
            },
            PacketField {
                name: "Destination".to_string(),
                value: destination,
                offset: offset + 16,
                length: 4,
            },
            PacketField {
                name: "Protocol".to_string(),
                value: protocol.to_string(),
                offset: offset + 9,
                length: 1,
            },
        ],
    });
    parse_transport(bytes, offset + header_len, protocol, traffic);
}

fn parse_ipv6(bytes: &[u8], traffic: &mut RawTraffic) {
    use crate::model::traffic::{PacketField, ProtocolLayer};
    let offset = 14;
    if bytes.len() < offset + 40 {
        traffic.protocol = "Malformed IPv6".to_string();
        return;
    }
    let source = std::net::Ipv6Addr::from(
        <[u8; 16]>::try_from(&bytes[offset + 8..offset + 24]).unwrap_or([0; 16]),
    )
    .to_string();
    let destination = std::net::Ipv6Addr::from(
        <[u8; 16]>::try_from(&bytes[offset + 24..offset + 40]).unwrap_or([0; 16]),
    )
    .to_string();
    let next = bytes[offset + 6];
    traffic.source = source.clone();
    traffic.destination = destination.clone();
    traffic.layers.push(ProtocolLayer {
        name: "IPv6".to_string(),
        summary: format!("{source} -> {destination}"),
        offset,
        length: 40,
        fields: vec![
            PacketField {
                name: "Source".to_string(),
                value: source,
                offset: offset + 8,
                length: 16,
            },
            PacketField {
                name: "Destination".to_string(),
                value: destination,
                offset: offset + 24,
                length: 16,
            },
            PacketField {
                name: "Next Header".to_string(),
                value: next.to_string(),
                offset: offset + 6,
                length: 1,
            },
        ],
    });
    parse_transport(bytes, offset + 40, next, traffic);
}

fn parse_transport(bytes: &[u8], offset: usize, protocol: u8, traffic: &mut RawTraffic) {
    use crate::model::traffic::{PacketField, ProtocolLayer};
    let (name, minimum) = match protocol {
        6 => ("TCP", 20),
        17 => ("UDP", 8),
        1 => ("ICMP", 4),
        58 => ("ICMPv6", 4),
        _ => {
            traffic.protocol = if traffic.layers.last().is_some_and(|l| l.name == "IPv6") {
                "IPv6"
            } else {
                "IPv4"
            }
            .to_string();
            return;
        }
    };
    traffic.protocol = name.to_string();
    if bytes.len() < offset + minimum {
        traffic.protocol = format!("Malformed {name}");
        return;
    }
    let mut fields = Vec::new();
    let summary = if protocol == 6 || protocol == 17 {
        let source = u16::from_be_bytes([bytes[offset], bytes[offset + 1]]);
        let destination = u16::from_be_bytes([bytes[offset + 2], bytes[offset + 3]]);
        fields.push(PacketField {
            name: "Source Port".to_string(),
            value: source.to_string(),
            offset,
            length: 2,
        });
        fields.push(PacketField {
            name: "Destination Port".to_string(),
            value: destination.to_string(),
            offset: offset + 2,
            length: 2,
        });
        format!("{source} -> {destination}")
    } else {
        fields.push(PacketField {
            name: "Type".to_string(),
            value: bytes[offset].to_string(),
            offset,
            length: 1,
        });
        fields.push(PacketField {
            name: "Code".to_string(),
            value: bytes[offset + 1].to_string(),
            offset: offset + 1,
            length: 1,
        });
        format!("Type {}, code {}", bytes[offset], bytes[offset + 1])
    };
    traffic.layers.push(ProtocolLayer {
        name: name.to_string(),
        summary,
        offset,
        length: minimum,
        fields,
    });
}

fn mac(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(":")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::device::PcapDevice;

    fn test_device() -> DeviceInfo {
        DeviceInfo::Pcap(PcapDevice {
            name: "test0".to_string(),
            desc: None,
            addresses: Vec::new(),
            link_type: 0,
            version: String::new(),
        })
    }

    #[test]
    fn pcap_start_options_trim_filter_and_use_full_snaplen() {
        let options = PcapStartOptions::new(test_device(), Some("  tcp port 443  ".to_string()));
        assert_eq!(options.bpf_filter.as_deref(), Some("tcp port 443"));
        assert_eq!(options.snaplen, DEFAULT_LIVE_SNAPLEN);
    }

    #[test]
    fn pcap_start_options_drop_empty_filter() {
        let options = PcapStartOptions::new(test_device(), Some("  ".to_string()));
        assert_eq!(options.bpf_filter, None);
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
