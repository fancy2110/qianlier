use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    thread,
};

use anyhow::Error;
use pcap::Device;
use tokio::sync::broadcast;
use tracing::{debug, error, info, warn};

use crate::{
    define_agent,
    service::{
        agent::NetAgent,
        capture_context::CaptureContext,
        capture_source::CaptureSource,
        device::{DeviceEvent, DeviceInfo, PcapDevice},
        filter::FilterConfig,
        traffic::{RawTraffic, TrafficRecord},
    },
};

pub(crate) struct PcapService {
    device_cache: Mutex<HashMap<String, DeviceInfo>>,
    device_tx: broadcast::Sender<DeviceEvent>,
    target_device: Mutex<CaptureSource>,
    capture_running: Arc<AtomicBool>,
    capture_cancel: Mutex<Option<Arc<AtomicBool>>>,
    capture_handle: Mutex<Option<thread::JoinHandle<()>>>,
    traffic_tx: broadcast::Sender<TrafficRecord>,
    filter: Mutex<FilterConfig>,
}

impl PcapService {
    pub fn new() -> Self {
        let (traffic_tx, _) = broadcast::channel(1024);
        let (device_tx, _) = broadcast::channel(64);

        PcapService {
            device_cache: Mutex::new(HashMap::new()),
            device_tx,
            target_device: Mutex::new(CaptureSource::None),
            capture_running: Arc::new(AtomicBool::new(false)),
            capture_cancel: Mutex::new(None),
            capture_handle: Mutex::new(None),
            traffic_tx,
            filter: Mutex::new(FilterConfig::default()),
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
                let context = CaptureContext::from_source(&target, None)?;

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
                let context = CaptureContext::from_source(&target, None)?;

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
            CaptureSource::Proxy(proxy) => {
                info!(
                    "Proxy source selected, traffic capture handled by ProxyService at {}",
                    proxy.addr
                );
            }
            CaptureSource::None => {
                info!("No capture source selected, nothing to connect");
            }
        }

        Ok(())
    }

    fn fetch_devices(&self) -> Result<(), Error> {
        let os_devices = Device::list()?;

        let mut cache = self.device_cache.lock().map_err(|err| {
            let msg = format!("Failed to lock device cache: {}", err);
            error!("{}", msg);
            anyhow::anyhow!(msg)
        })?;

        cache.clear();

        for dev in os_devices {
            let my_dev = DeviceInfo::Pcap(PcapDevice::from_pcap_device(dev));
            let key = pcap_key(&my_dev);
            info!("Found device: {}", my_dev);
            if let Err(err) = self.device_tx.send(DeviceEvent::Added(my_dev.clone())) {
                debug!("No pcap device observers available for add event: {}", err);
            }
            cache.insert(key, my_dev);
        }

        Ok(())
    }
}

impl NetAgent for PcapService {
    fn start(&mut self) -> Result<(), anyhow::Error> {
        if self.capture_running.load(Ordering::SeqCst) {
            return Ok(());
        }

        if let Err(e) = self.fetch_devices() {
            error!("Failed to fetch devices: {}", e);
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

    fn is_running(&self) -> bool {
        self.capture_running.load(Ordering::SeqCst)
    }

    fn subscribe(&self) -> broadcast::Receiver<TrafficRecord> {
        self.traffic_tx.subscribe()
    }

    fn set_filter(&mut self, filter: FilterConfig) {
        if let Ok(mut f) = self.filter.lock() {
            *f = filter;
        }
    }

    fn network_mode(&self) -> settings::NetworkMode {
        settings::NetworkMode::Pcap
    }

    fn name(&self) -> &'static str {
        "Pcap"
    }

    fn all_devices(&self) -> Vec<DeviceInfo> {
        let Ok(cache) = self.device_cache.lock() else {
            return Vec::new();
        };
        cache.values().cloned().collect()
    }

    fn set_target_device(&mut self, device: Option<DeviceInfo>) {
        let mut target = match self.target_device.lock() {
            Ok(t) => t,
            Err(e) => {
                error!("Failed to lock target device: {}", e);
                return;
            }
        };
        *target = match device {
            Some(DeviceInfo::Pcap(d)) => CaptureSource::Device(DeviceInfo::Pcap(d)),
            _ => CaptureSource::None,
        };
        drop(target);

        if self.capture_running.load(Ordering::SeqCst) {
            self.stop();
            if let Err(err) = self.connect_inner() {
                error!("Failed to reconnect pcap service after target change: {}", err);
            }
        }
    }

    fn observe_devices(&self) -> broadcast::Receiver<DeviceEvent> {
        self.device_tx.subscribe()
    }
}

fn factory_pcap(_dao: Option<&settings::DaoSettings>) -> Box<dyn NetAgent> {
    Box::new(PcapService::new())
}

fn pcap_key(dev: &DeviceInfo) -> String {
    match dev {
        DeviceInfo::Pcap(d) => d.name.to_string(),
        _ => String::new(),
    }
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
                let (source, destination, protocol, size) = parse_packet_info(&packet.data);
                let record = TrafficRecord::Pcap(RawTraffic {
                    timestamp: chrono::Utc::now(),
                    source,
                    destination,
                    protocol,
                    size,
                    metadata: std::collections::HashMap::new(),
                });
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
            info!("Offline capture cancelled, {} packets processed", packet_count);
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
                let (source, destination, protocol, size) = parse_packet_info(&packet.data);
                let record = TrafficRecord::Pcap(RawTraffic {
                    timestamp: chrono::Utc::now(),
                    source,
                    destination,
                    protocol,
                    size,
                    metadata: std::collections::HashMap::new(),
                });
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

define_agent!(mode: settings::NetworkMode::Pcap, factory: factory_pcap);

/// Parse Ethernet/IP/TCP/UDP packet headers to extract source, destination, protocol, and size.
/// Falls back gracefully on parse errors — returns empty strings for unparseable fields.
fn parse_packet_info(data: &[u8]) -> (String, String, String, u64) {
    // Minimum ethernet frame is 14 bytes
    if data.len() < 14 {
        return (String::new(), String::new(), "RAW".into(), data.len() as u64);
    }

    // Check EtherType at bytes 12-13
    let ethertype = u16::from_be_bytes([data[12], data[13]]);
    let ip_start = 14;

    match ethertype {
        0x0800 => {
            // IPv4
            if data.len() < ip_start + 20 {
                return (String::new(), String::new(), "IPv4".into(), data.len() as u64);
            }
            let src = format!(
                "{}.{}.{}.{}",
                data[ip_start + 12],
                data[ip_start + 13],
                data[ip_start + 14],
                data[ip_start + 15]
            );
            let dst = format!(
                "{}.{}.{}.{}",
                data[ip_start + 16],
                data[ip_start + 17],
                data[ip_start + 18],
                data[ip_start + 19]
            );
            let protocol = data[ip_start + 9];
            let ihl = ((data[ip_start] & 0x0F) * 4) as usize;
            let layer4_start = ip_start + ihl;

            let proto_name = match protocol {
                1 => "ICMP",
                6 => "TCP",
                17 => "UDP",
                _ => "IPv4",
            };

            if data.len() < layer4_start + 4 {
                return (src, dst, proto_name.into(), data.len() as u64);
            }

            // For TCP/UDP, we could extract ports here but keep it simple
            (src, dst, proto_name.into(), data.len() as u64)
        }
        0x86DD => {
            // IPv6
            if data.len() < ip_start + 40 {
                return (String::new(), String::new(), "IPv6".into(), data.len() as u64);
            }
            let src = format!(
                "{:02x}{:02x}:{:02x}{:02x}:{:02x}{:02x}:{:02x}{:02x}:{:02x}{:02x}:{:02x}{:02x}:{:02x}{:02x}:{:02x}{:02x}",
                data[ip_start + 8], data[ip_start + 9],
                data[ip_start + 10], data[ip_start + 11],
                data[ip_start + 12], data[ip_start + 13],
                data[ip_start + 14], data[ip_start + 15],
                data[ip_start + 16], data[ip_start + 17],
                data[ip_start + 18], data[ip_start + 19],
                data[ip_start + 20], data[ip_start + 21],
                data[ip_start + 22], data[ip_start + 23],
            );
            let dst = format!(
                "{:02x}{:02x}:{:02x}{:02x}:{:02x}{:02x}:{:02x}{:02x}:{:02x}{:02x}:{:02x}{:02x}:{:02x}{:02x}:{:02x}{:02x}",
                data[ip_start + 24], data[ip_start + 25],
                data[ip_start + 26], data[ip_start + 27],
                data[ip_start + 28], data[ip_start + 29],
                data[ip_start + 30], data[ip_start + 31],
                data[ip_start + 32], data[ip_start + 33],
                data[ip_start + 34], data[ip_start + 35],
                data[ip_start + 36], data[ip_start + 37],
                data[ip_start + 38], data[ip_start + 39],
            );
            let next_header = data[ip_start + 6];
            let proto_name = match next_header {
                6 => "TCP",
                17 => "UDP",
                58 => "ICMPv6",
                _ => "IPv6",
            };
            (src, dst, proto_name.into(), data.len() as u64)
        }
        0x0806 => {
            // ARP
            (String::new(), String::new(), "ARP".into(), data.len() as u64)
        }
        _ => (String::new(), String::new(), "L2".into(), data.len() as u64),
    }
}
