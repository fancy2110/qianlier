use std::{
    collections::HashMap,
    sync::mpsc,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use anyhow::{Result, anyhow};
use proxy::{ProxyConfig, ProxyOptions, ProxyRuntime};
use tokio::sync::{broadcast, oneshot};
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
    relay_thread: Option<thread::JoinHandle<()>>,
    relay_stop: Option<oneshot::Sender<()>>,
    config: ProxyConfig,
    ssl_proxying_enabled: bool,
    running: bool,
    traffic_tx: broadcast::Sender<TrafficRecord>,
    filter: FilterConfig,
    device_cache: Mutex<HashMap<String, DeviceInfo>>,
    device_tx: broadcast::Sender<DeviceEvent>,
    target_device: Mutex<Option<DeviceInfo>>,
}

impl ProxyService {
    pub fn new(config: ProxyConfig, ssl_proxying_enabled: bool) -> Self {
        let (traffic_tx, _) = broadcast::channel(1024);
        let (device_tx, _) = broadcast::channel(64);

        Self {
            proxy_runtime: Arc::new(Mutex::new(None)),
            relay_thread: None,
            relay_stop: None,
            config,
            ssl_proxying_enabled,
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

        let cert_cache = if self.ssl_proxying_enabled {
            let ca = proxy::ca::RootCa::load_or_create(proxy::ca::CaAlgorithm::EcdsaP256)
                .map_err(|e| anyhow!("Failed to load/create Root CA: {}", e))?;
            let cert_cache = Arc::new(proxy::ca::CertCache::new(ca, 256));
            info!("Root CA ready at {:?}", cert_cache.ca().cert_path());
            Some(cert_cache)
        } else {
            info!("SSL proxying disabled; HTTPS CONNECT will use passthrough tunneling");
            None
        };

        let config = self.config.clone();
        let traffic_tx = self.traffic_tx.clone();
        let proxy_rt_ref = self.proxy_runtime.clone();
        let (startup_tx, startup_rx) = mpsc::sync_channel(1);
        let (relay_stop_tx, mut relay_stop_rx) = oneshot::channel();

        let handle = thread::Builder::new()
            .name("qianlier-proxy-runtime".to_string())
            .spawn(move || {
                let runtime = match tokio::runtime::Builder::new_multi_thread()
                    .worker_threads(2)
                    .enable_all()
                    .build()
                {
                    Ok(runtime) => runtime,
                    Err(err) => {
                        let msg = format!("Failed to create proxy async runtime: {}", err);
                        error!("{}", msg);
                        if startup_tx.send(Err(msg)).is_err() {
                            debug!("Proxy startup receiver dropped");
                        }
                        return;
                    }
                };

                runtime.block_on(async move {
                    let options = ProxyOptions::new(config.clone());

                    let proxy_rt = match ProxyRuntime::new(options, cert_cache).await {
                        Ok(rt) => rt,
                        Err(e) => {
                            let msg = format!("Failed to create proxy runtime: {}", e);
                            error!("{}", msg);
                            if startup_tx.send(Err(msg)).is_err() {
                                debug!("Proxy startup receiver dropped");
                            }
                            return;
                        }
                    };

                    let receiver = match proxy_rt.run().await {
                        Ok(rx) => rx,
                        Err(e) => {
                            let msg = format!("Failed to start proxy server: {}", e);
                            error!("{}", msg);
                            proxy_rt.shutdown();
                            if startup_tx.send(Err(msg)).is_err() {
                                debug!("Proxy startup receiver dropped");
                            }
                            return;
                        }
                    };

                    match proxy_rt_ref.lock() {
                        Ok(mut guard) => {
                            *guard = Some(proxy_rt);
                        }
                        Err(err) => {
                            let msg = format!("Failed to store proxy runtime: {}", err);
                            error!("{}", msg);
                            if startup_tx.send(Err(msg)).is_err() {
                                debug!("Proxy startup receiver dropped");
                            }
                            return;
                        }
                    }

                    info!(
                        "Proxy server started on ports {:?} / {:?}",
                        config.http_port, config.https_port
                    );
                    if startup_tx.send(Ok(())).is_err() {
                        debug!("Proxy startup receiver dropped");
                    }

                    let mut rx = receiver;
                    loop {
                        tokio::select! {
                            _ = &mut relay_stop_rx => break,
                            record = rx.recv() => {
                                let Some(proxy_record) = record else {
                                    break;
                                };
                                let record = Self::convert_record(proxy_record);
                                if let Err(err) = traffic_tx.send(record) {
                                    debug!("Proxy traffic relay has no receivers: {}", err);
                                }
                            }
                        }
                    }

                    info!("Proxy traffic receiver closed");
                    if let Ok(mut guard) = proxy_rt_ref.lock() {
                        if let Some(rt) = guard.take() {
                            rt.shutdown();
                        }
                    } else {
                        error!("Failed to lock proxy runtime during cleanup");
                    }
                });
            })
            .map_err(|err| anyhow!("Failed to spawn proxy runtime thread: {}", err))?;

        match startup_rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Ok(())) => {}
            Ok(Err(msg)) => {
                if relay_stop_tx.send(()).is_err() {
                    debug!("Proxy relay already stopped after startup failure");
                }
                if handle.join().is_err() {
                    error!("Proxy runtime thread panicked after startup failure");
                }
                return Err(anyhow!(msg));
            }
            Err(err) => {
                if relay_stop_tx.send(()).is_err() {
                    debug!("Proxy relay already stopped after startup timeout");
                }
                if handle.join().is_err() {
                    error!("Proxy runtime thread panicked after startup timeout");
                }
                return Err(anyhow!("Timed out waiting for proxy startup: {}", err));
            }
        }

        let devices = Self::build_device_list(&self.config);
        if let Ok(mut cache) = self.device_cache.lock() {
            cache.clear();
            for dev in &devices {
                let key = proxy_key(dev);
                info!("Proxy device: {}", key);
                cache.insert(key, dev.clone());
                if let Err(err) = self.device_tx.send(DeviceEvent::Added(dev.clone())) {
                    debug!("Proxy device event has no receivers: {}", err);
                }
            }
        } else {
            if relay_stop_tx.send(()).is_err() {
                debug!("Proxy relay already stopped after device cache failure");
            }
            if handle.join().is_err() {
                error!("Proxy runtime thread panicked after device cache failure");
            }
            return Err(anyhow!("Failed to lock proxy device cache"));
        }

        self.relay_thread = Some(handle);
        self.relay_stop = Some(relay_stop_tx);
        self.running = true;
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

        if let Some(stop) = self.relay_stop.take() {
            if stop.send(()).is_err() {
                debug!("Proxy relay was already stopped");
            }
        }

        if let Ok(mut guard) = self.proxy_runtime.lock() {
            if let Some(rt) = guard.take() {
                rt.shutdown();
            }
        }

        if let Some(handle) = self.relay_thread.take() {
            if handle.join().is_err() {
                error!("Proxy runtime thread panicked during shutdown");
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

pub fn factory_proxy(config: ProxyConfig, ssl_proxying_enabled: bool) -> Box<dyn NetAgent> {
    Box::new(ProxyService::new(config, ssl_proxying_enabled))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn available_ports() -> (u16, u16) {
        let http = std::net::TcpListener::bind("127.0.0.1:0").expect("bind HTTP test port");
        let https = std::net::TcpListener::bind("127.0.0.1:0").expect("bind HTTPS test port");
        let ports = (
            http.local_addr().expect("HTTP test address").port(),
            https.local_addr().expect("HTTPS test address").port(),
        );
        drop((http, https));
        ports
    }

    #[test]
    fn starts_without_a_caller_tokio_runtime() {
        let (http_port, https_port) = available_ports();
        let config = ProxyConfig::builder()
            .http_port(http_port)
            .https_port(https_port)
            .capture_body(true)
            .build();
        let mut service = ProxyService::new(config, false);

        service.start().expect("proxy should start");
        assert!(service.is_running());

        service.stop();
        assert!(!service.is_running());
    }
}
