use std::{collections::HashMap, sync::Mutex};

use anyhow::{anyhow, Result};
use proxy::{ProxyConfig, ProxyOptions, ProxyRuntime};
use tokio::sync::{broadcast, mpsc};
use tracing::{error, info};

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
        let host = record
            .request
            .headers
            .get("host")
            .and_then(|v| v.first())
            .cloned()
            .or(record.request.host.clone());

        let protocol = record
            .request
            .scheme
            .as_deref()
            .unwrap_or("http")
            .to_uppercase();

        let destination = format!(
            "{}://{}{}",
            record.request.scheme.as_deref().unwrap_or("http"),
            host.as_deref().unwrap_or("unknown"),
            record.request.path
        );

        TrafficRecord {
            timestamp: chrono::Utc::now(),
            source: record.metadata.client_addr.clone(),
            destination,
            protocol,
            method: Some(record.request.method.clone()),
            path: Some(record.request.path.clone()),
            status_code: record.response.as_ref().map(|r| r.status_code),
            size: 0,
            metadata: std::collections::HashMap::new(),
        }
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

        let options = ProxyOptions::new(self.config.clone());

        let proxy_rt = rt
            .block_on(async { ProxyRuntime::new(options).await })
            .map_err(|e| {
                let msg = format!("Failed to create proxy runtime: {}", e);
                error!("{}", msg);
                anyhow!(msg)
            })?;

        let receiver = rt.block_on(async { proxy_rt.run().await }).map_err(|e| {
            let msg = format!("Failed to start proxy server: {}", e);
            error!("{}", msg);
            anyhow!(msg)
        })?;

        let traffic_tx = self.traffic_tx.clone();
        rt.spawn(async move {
            let mut rx = receiver;
            while let Some(proxy_record) = rx.recv().await {
                let record = ProxyService::convert_record(proxy_record);
                if traffic_tx.send(record).is_err() {
                    break;
                }
            }
            info!("Proxy traffic receiver closed");
        });

        self.proxy_runtime = Some(proxy_rt);
        self.tokio_rt = Some(rt);
        self.running = true;

        let devices = Self::build_device_list(&self.config);
        if let Ok(mut cache) = self.device_cache.lock() {
            for dev in &devices {
                let key = proxy_key(dev);
                let _ = self.device_tx.send(DeviceEvent::Added(dev.clone()));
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
                let _ = self.device_tx.send(DeviceEvent::Removed(dev.clone()));
            }
            cache.clear();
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
