use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use anyhow::{anyhow, Result};
use proxy::{ProxyConfig, ProxyOptions, ProxyRuntime};
use tokio::{sync::broadcast, task::JoinHandle};
use tracing::{debug, error, info};

use crate::model::traffic::NetworkMode;
use crate::model::traffic::TrafficRecord;
use crate::service::{
    agent::NetAgent,
    device::{DeviceEvent, DeviceInfo, ProxyDevice},
    filter::FilterConfig,
};

pub(crate) struct ProxyService {
    proxy_runtime: Arc<Mutex<Option<ProxyRuntime>>>,
    relay_task: Option<JoinHandle<()>>,
    config: ProxyConfig,
    running: bool,
    traffic_tx: broadcast::Sender<TrafficRecord>,
    filter: FilterConfig,
    device_cache: Mutex<HashMap<String, DeviceInfo>>,
    device_tx: broadcast::Sender<DeviceEvent>,
    target_device: Mutex<Option<DeviceInfo>>,
}

impl ProxyService {
    pub fn new(config: ProxyConfig) -> Self {
        let (traffic_tx, _) = broadcast::channel(1024);
        let (device_tx, _) = broadcast::channel(64);

        Self {
            proxy_runtime: Arc::new(Mutex::new(None)),
            relay_task: None,
            config,
            running: false,
            traffic_tx,
            filter: FilterConfig::default(),
            device_cache: Mutex::new(HashMap::new()),
            device_tx,
            target_device: Mutex::new(None),
        }
    }

    pub fn update_config(&mut self, config: ProxyConfig) {
        self.config = config;
    }

    fn build_device_list(config: &ProxyConfig) -> Vec<DeviceInfo> {
        let http_addr = format!("127.0.0.1:{}", config.http_port.unwrap_or(8080));
        let https_addr = format!("127.0.0.1:{}", config.https_port.unwrap_or(8443));

        vec![
            DeviceInfo::Proxy(ProxyDevice {
                listen_addr: http_addr,
                server_info: "HTTP Proxy".into(),
            }),
            DeviceInfo::Proxy(ProxyDevice {
                listen_addr: https_addr,
                server_info: "HTTPS Proxy".into(),
            }),
        ]
    }

    fn convert_record(record: proxy::TrafficRecord) -> TrafficRecord {
        TrafficRecord::Proxy(record)
    }
}

fn proxy_key(dev: &DeviceInfo) -> String {
    match dev {
        DeviceInfo::Proxy(d) => d.listen_addr.clone(),
        _ => String::new(),
    }
}

impl NetAgent for ProxyService {
    fn start(&mut self) -> Result<()> {
        if self.running {
            info!("Proxy is already running, stopping first");
            self.stop();
        }

        let ca = proxy::ca::RootCa::load_or_create(proxy::ca::CaAlgorithm::EcdsaP256)
            .map_err(|e| anyhow!("Failed to load/create Root CA: {}", e))?;
        let cert_cache = Arc::new(proxy::ca::CertCache::new(ca, 256));
        info!("Root CA ready at {:?}", cert_cache.ca().cert_path());

        let config = self.config.clone();
        let traffic_tx = self.traffic_tx.clone();
        let device_tx = self.device_tx.clone();
        let proxy_rt_ref = self.proxy_runtime.clone();

        // Spawn the proxy on Tauri's async runtime to avoid blocking
        let handle = tokio::spawn(async move {
            let options = ProxyOptions::new(config.clone());

            let proxy_rt = match ProxyRuntime::new(options, Some(cert_cache)).await {
                Ok(rt) => rt,
                Err(e) => {
                    error!("Failed to create proxy runtime: {}", e);
                    return;
                }
            };

            // Store proxy_rt for stop()/respond_breakpoint() access
            {
                let mut guard = proxy_rt_ref.lock().unwrap();
                *guard = Some(proxy_rt);
                // Drop guard before any await to keep future Send
            }

            // Take proxy_rt out of shared ref to avoid holding MutexGuard across await
            let proxy_rt = {
                let mut guard = proxy_rt_ref.lock().unwrap();
                guard.take().expect("proxy_rt just stored")
            };

            let receiver = match proxy_rt.run().await {
                Ok(rx) => rx,
                Err(e) => {
                    error!("Failed to start proxy server: {}", e);
                    proxy_rt.shutdown();
                    return;
                }
            };

            // Store back for stop() access during relay loop
            {
                let mut guard = proxy_rt_ref.lock().unwrap();
                *guard = Some(proxy_rt);
            }

            info!("Proxy server started on ports {:?} / {:?}", config.http_port, config.https_port);

            // Publish device list
            let devices = Self::build_device_list(&config);
            for dev in &devices {
                let key = proxy_key(dev);
                info!("Proxy device: {}", key);
                if let Err(err) = device_tx.send(DeviceEvent::Added(dev.clone())) {
                    debug!("Proxy device event has no receivers: {}", err);
                }
            }

            // Relay traffic
            let mut rx = receiver;
            while let Some(proxy_record) = rx.recv().await {
                let record = Self::convert_record(proxy_record);
                if let Err(err) = traffic_tx.send(record) {
                    debug!("Proxy traffic relay has no receivers: {}", err);
                    break;
                }
            }
            info!("Proxy traffic receiver closed");

            // Cleanup
            for dev in &devices {
                if let Err(err) = device_tx.send(DeviceEvent::Removed(dev.clone())) {
                    debug!("Proxy device event has no receivers: {}", err);
                }
            }
            {
                let mut guard = proxy_rt_ref.lock().unwrap();
                if let Some(rt) = guard.take() {
                    rt.shutdown();
                }
            }
        });

        self.relay_task = Some(handle);
        self.running = true;
        info!("Proxy service start initiated");

        Ok(())
    }

    fn stop(&mut self) {
        if !self.running {
            return;
        }

        info!("Stopping proxy service...");

        if let Ok(mut cache) = self.device_cache.lock() {
            for dev in cache.values() {
                if let Err(err) = self.device_tx.send(DeviceEvent::Removed(dev.clone())) {
                    debug!("Proxy device event has no receivers: {}", err);
                }
            }
            cache.clear();
        }

        if let Some(task) = self.relay_task.take() {
            task.abort();
        }

        if let Ok(mut guard) = self.proxy_runtime.lock() {
            if let Some(rt) = guard.take() {
                rt.shutdown();
            }
        }

        self.running = false;

        info!("Proxy service stopped");
    }

    fn is_running(&self) -> bool {
        self.running
    }

    fn subscribe(&self) -> broadcast::Receiver<TrafficRecord> {
        self.traffic_tx.subscribe()
    }

    fn set_filter(&mut self, filter: FilterConfig) {
        self.filter = filter;
    }

    fn network_mode(&self) -> NetworkMode {
        NetworkMode::Proxy
    }

    fn name(&self) -> &'static str {
        "Proxy"
    }

    fn all_devices(&self) -> Vec<DeviceInfo> {
        let Ok(cache) = self.device_cache.lock() else {
            return Vec::new();
        };
        cache.values().cloned().collect()
    }

    fn set_target_device(&mut self, device: Option<DeviceInfo>) {
        if let Ok(mut target) = self.target_device.lock() {
            *target = device;
        }
    }

    fn observe_devices(&self) -> broadcast::Receiver<DeviceEvent> {
        self.device_tx.subscribe()
    }

    fn respond_breakpoint(&self) {
        if let Ok(guard) = self.proxy_runtime.lock() {
            if let Some(ref rt) = *guard {
                rt.respond_breakpoint();
            }
        }
    }
}

pub fn factory_proxy(config: ProxyConfig) -> Box<dyn NetAgent> {
    Box::new(ProxyService::new(config))
}
