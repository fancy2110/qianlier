use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use anyhow::{anyhow, Result};
use proxy::{ProxyConfig, ProxyOptions, ProxyRuntime};
use tokio::{sync::broadcast, task::JoinHandle};
use tracing::{debug, error, info, warn};

use crate::{
    define_agent,
    service::{
        agent::NetAgent,
        device::{DeviceEvent, DeviceInfo, ProxyDevice},
        filter::FilterConfig,
        traffic::TrafficRecord,
    },
};

pub(crate) struct ProxyService {
    proxy_runtime: Option<ProxyRuntime>,
    tokio_rt: Option<tokio::runtime::Runtime>,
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
            proxy_runtime: None,
            tokio_rt: None,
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

        let rt = tokio::runtime::Runtime::new().map_err(|e| {
            let msg = format!("Failed to create tokio runtime: {}", e);
            error!("{}", msg);
            anyhow!(msg)
        })?;

        // ── Create CA for HTTPS MITM ──
        let ca = proxy::ca::RootCa::load_or_create(proxy::ca::CaAlgorithm::EcdsaP256)
            .map_err(|e| anyhow!("Failed to load/create Root CA: {}", e))?;
        let cert_cache = Arc::new(proxy::ca::CertCache::new(ca, 256));
        info!("Root CA ready at {:?}", cert_cache.ca().cert_path());

        // Auto-copy cert to Downloads for easy sharing
        match crate::cert_util::copy_cert_to_downloads(cert_cache.ca()) {
            Ok(path) => info!("CA cert copied to {}", path),
            Err(e) => warn!("Failed to copy cert to Downloads: {}", e),
        }

        let options = ProxyOptions::new(self.config.clone());

        let proxy_rt = rt
            .block_on(async { ProxyRuntime::new(options, Some(cert_cache)).await })
            .map_err(|e| {
                let msg = format!("Failed to create proxy runtime: {}", e);
                error!("{}", msg);
                anyhow!(msg)
            })?;

        let receiver = match rt.block_on(async { proxy_rt.run().await }) {
            Ok(receiver) => receiver,
            Err(e) => {
                proxy_rt.shutdown();
                let msg = format!("Failed to start proxy server: {}", e);
                error!("{}", msg);
                return Err(anyhow!(msg));
            }
        };

        let traffic_tx = self.traffic_tx.clone();
        let relay_task = rt.spawn(async move {
            let mut rx = receiver;
            while let Some(proxy_record) = rx.recv().await {
                let record = ProxyService::convert_record(proxy_record);
                if let Err(err) = traffic_tx.send(record) {
                    debug!("Proxy traffic relay has no receivers: {}", err);
                    break;
                }
            }
            info!("Proxy traffic receiver closed");
        });

        self.proxy_runtime = Some(proxy_rt);
        self.relay_task = Some(relay_task);
        self.tokio_rt = Some(rt);
        self.running = true;

        let devices = Self::build_device_list(&self.config);
        if let Ok(mut cache) = self.device_cache.lock() {
            for dev in &devices {
                let key = proxy_key(dev);
                if let Err(err) = self.device_tx.send(DeviceEvent::Added(dev.clone())) {
                    debug!("Proxy device event has no receivers: {}", err);
                }
                cache.insert(key, dev.clone());
            }
        }

        info!("Proxy service started successfully");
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

        if let Some(ref rt) = self.proxy_runtime {
            rt.shutdown();
        }

        self.proxy_runtime.take();
        self.tokio_rt.take();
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
        // Proxy traffic is filtered in the UI TrafficFilter model; keep this value for future agent-side filtering.
        self.filter = filter;
    }

    fn network_mode(&self) -> settings::NetworkMode {
        settings::NetworkMode::Proxy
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
}

fn factory_proxy(dao: Option<&settings::DaoSettings>) -> Box<dyn NetAgent> {
    let config = dao.map_or_else(
        || ::proxy::ProxyConfig::builder().build(),
        |d| {
            ::proxy::ProxyConfig::builder()
                .http_port(d.http_port.unwrap_or(8080))
                .https_port(d.https_port.unwrap_or(8443))
                .keepalive(d.keepalive)
                .sni_consistency(d.sni_consistency)
                .max_clients(d.max_clients)
                .max_concurrent_streams(d.max_concurrent_streams)
                .capture_body(d.capture_body)
                .max_body_capture_size(d.max_body_capture_size)
                .build()
        },
    );
    Box::new(ProxyService::new(config))
}

define_agent!(mode: settings::NetworkMode::Proxy, factory: factory_proxy);
