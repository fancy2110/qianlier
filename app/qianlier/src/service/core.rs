use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{channel, Sender},
        Arc, Mutex,
    },
    thread,
};

use anyhow::Error;
use pcap::Device;
use tracing::{debug, error, info, warn};

use crate::service::{
    capture_context::CaptureContext, capture_source::CaptureSource, device::DeviceInfo, Message,
};

pub(crate) struct CoreService {
    pub(crate) devices: Mutex<Vec<DeviceInfo>>,
    target_device: Mutex<CaptureSource>,
    tx: Sender<Message>,
    capture_running: AtomicBool,
    capture_handle: Mutex<Option<thread::JoinHandle<()>>>,
}

impl CoreService {
    pub fn init() -> Arc<Self> {
        let (tx, rx) = channel();
        let service = Arc::new(CoreService {
            devices: Mutex::new(vec![]),
            tx: tx,
            target_device: Mutex::new(CaptureSource::None),
            capture_running: AtomicBool::new(false),
            capture_handle: Mutex::new(None),
        });

        let service_clone = Arc::clone(&service);
        thread::spawn(move || {
            while let Ok(cmd) = rx.recv() {
                debug!("Command: {:?}", cmd);

                match cmd {
                    Message::Init => {
                        if let Err(err) = service_clone.fetch_devices() {
                            error!("Failed to fetch devices: {}", err);
                        }
                    }
                    Message::Connect(_) => {
                        if let Err(err) = service_clone.connect() {
                            error!("Failed to connect in worker thread: {}", err);
                        }
                    }
                    Message::Disconnect => {
                        service_clone.disconnect();
                    }
                    Message::Refresh => {}
                }
            }
            info!("CoreService command channel closed, worker thread exiting");
        });

        service.send(Message::Init);
        service
    }

    pub fn send(&self, message: Message) {
        if let Err(err) = self.tx.send(message) {
            error!("Failed to send message: {}", err);
        }
    }

    pub fn connect(&self) -> Result<(), Error> {
        if self.capture_running.load(Ordering::SeqCst) {
            info!("Capture is already running, disconnecting first");
            self.disconnect();
        }

        let target = self.target_device.lock().map_err(|err| {
            let msg = format!("Failed to lock target device: {}", err);
            error!("{}", msg);
            anyhow::anyhow!(msg)
        })?;

        match &*target {
            CaptureSource::Device(device) => {
                info!("Connecting to pcap device: {}", device.name);
                let context = CaptureContext::from_source(&target, None)?;

                match context {
                    CaptureContext::Live(live) => {
                        self.capture_running.store(true, Ordering::SeqCst);
                        let handle = thread::spawn(move || {
                            Self::capture_loop_live(live);
                        });
                        let mut guard = self.capture_handle.lock().map_err(|err| {
                            anyhow::anyhow!("Failed to lock capture handle: {}", err)
                        })?;
                        *guard = Some(handle);
                        info!("Pcap capture loop started on device: {}", device.name);
                    }
                    CaptureContext::Offline(offline) => {
                        self.capture_running.store(true, Ordering::SeqCst);
                        let handle = thread::spawn(move || {
                            Self::capture_loop_offline(offline);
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
                        let handle = thread::spawn(move || {
                            Self::capture_loop_offline(offline);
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

    pub fn disconnect(&self) {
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

    fn capture_loop_live(mut live: crate::service::capture_context::Live) {
        loop {
            match live.cap.next_packet() {
                Ok(packet) => {
                    debug!("Captured packet: {} bytes from device", packet.data.len());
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

    fn capture_loop_offline(mut offline: crate::service::capture_context::Offline) {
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

    fn fetch_devices(&self) -> Result<(), Error> {
        let os_devices = Device::list()?;

        let mut devices = self.devices.lock().map_err(|err| {
            let msg = format!("Failed to lock devices: {}", err);
            error!("{}", msg);
            anyhow::anyhow!(msg)
        })?;

        devices.clear();

        for dev in os_devices {
            let my_dev = DeviceInfo::from_pcap_device(dev);
            info!("Added device: {}", my_dev);
            devices.push(my_dev);
        }

        Ok(())
    }

    pub fn set_target_device(&self, device: Option<DeviceInfo>) {
        let target = self.target_device.lock();
        if let Ok(mut target) = target {
            *target = CaptureSource::from(&device);
        } else {
            error!("Failed to lock target device");
        }
    }
}
