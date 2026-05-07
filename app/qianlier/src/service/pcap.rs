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
use tokio::sync::{broadcast, mpsc};
use tracing::{debug, error, info, warn};

use crate::{
    define_agent,
    service::{
        agent::NetAgent,
        capture_context::CaptureContext,
        capture_source::CaptureSource,
        device::{DeviceEvent, DeviceInfo, PcapDevice},
        filter::FilterConfig,
        traffic::TrafficRecord,
    },
};

pub(crate) struct PcapService {
    device_cache: Mutex<HashMap<String, DeviceInfo>>,
    device_tx: broadcast::Sender<DeviceEvent>,
    target_device: Mutex<CaptureSource>,
    capture_running: AtomicBool,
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
            capture_running: AtomicBool::new(false),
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
                        self.capture_running.store(true, Ordering::SeqCst);
                        let traffic_tx = self.traffic_tx.clone();
                        let handle = thread::spawn(move || {
                            capture_loop_live(live, traffic_tx);
                        });
                        let mut guard = self.capture_handle.lock().map_err(|err| {
                            anyhow::anyhow!("Failed to lock capture handle: {}", err)
                        })?;
                        *guard = Some(handle);
                        info!("Pcap capture loop started on device: {}", pcap_dev.name);
                    }
                    CaptureContext::Offline(offline) => {
                        self.capture_running.store(true, Ordering::SeqCst);
                        let traffic_tx = self.traffic_tx.clone();
                        let handle = thread::spawn(move || {
                            capture_loop_offline(offline, traffic_tx);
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
                        self.capture_running.store(true, Ordering::SeqCst);
                        let traffic_tx = self.traffic_tx.clone();
                        let handle = thread::spawn(move || {
                            capture_loop_offline(offline, traffic_tx);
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
            let _ = self.device_tx.send(DeviceEvent::Added(my_dev.clone()));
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
        self.capture_running.store(false, Ordering::SeqCst);

        if let Ok(mut guard) = self.capture_handle.lock() {
            if let Some(handle) = guard.take() {
                debug!("Waiting for capture thread to finish...");
                drop(guard);
                let _ = handle.join();
                info!("Capture thread joined");
            }
        } else {
            warn!("Failed to lock capture handle during disconnect");
        }
    }

    fn is_running(&self) -> bool {
        self.capture_running.load(Ordering::SeqCst)
    }

    fn subscribe(&self) -> mpsc::Receiver<TrafficRecord> {
        let mut rx = self.traffic_tx.subscribe();
        let (tx, mpsc_rx) = mpsc::channel(1024);
        std::thread::spawn(move || {
            let rt =
                tokio::runtime::Runtime::new().expect("failed to create subscriber tokio runtime");
            rt.block_on(async move {
                while let Ok(record) = rx.recv().await {
                    if tx.send(record).await.is_err() {
                        break;
                    }
                }
            });
        });
        mpsc_rx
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
            let _ = self.connect_inner();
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
) {
    loop {
        match live.cap.next_packet() {
            Ok(packet) => {
                debug!("Captured packet: {} bytes from device", packet.data.len());
                let record = TrafficRecord::Pcap {
                    timestamp: chrono::Utc::now(),
                    source: String::new(),
                    destination: String::new(),
                    protocol: "TCP".into(),
                    size: packet.data.len() as u64,
                    metadata: std::collections::HashMap::new(),
                };
                let _ = traffic_tx.send(record);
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
    info!("Live capture loop ended");
}

fn capture_loop_offline(
    mut offline: crate::service::capture_context::Offline,
    traffic_tx: broadcast::Sender<TrafficRecord>,
) {
    let mut packet_count: u64 = 0;
    loop {
        match offline.next_packet() {
            Ok(packet) => {
                packet_count += 1;
                debug!(
                    "Read offline packet #{}: {} bytes",
                    packet_count,
                    packet.data.len()
                );
                let record = TrafficRecord::Pcap {
                    timestamp: chrono::Utc::now(),
                    source: String::new(),
                    destination: String::new(),
                    protocol: "TCP".into(),
                    size: packet.data.len() as u64,
                    metadata: std::collections::HashMap::new(),
                };
                let _ = traffic_tx.send(record);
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
}

define_agent!(mode: settings::NetworkMode::Pcap, factory: factory_pcap);
