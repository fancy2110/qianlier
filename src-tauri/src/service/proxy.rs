use std::{
    sync::mpsc,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use anyhow::{Result, anyhow};
use proxy::{ProxyConfig, ProxyOptions, ProxyRuntime};
use tokio::sync::{broadcast, oneshot};
use tracing::{debug, error, info};

use crate::model::traffic::TrafficRecord;
use crate::service::agent::NetAgent;
use crate::settings::{BreakpointPhase, DaoSettings, MapType, RewriteAction};

#[derive(Clone)]
pub(crate) struct ProxyLaunchConfig {
    engine: ProxyConfig,
    ssl_proxying_enabled: bool,
    storage_enabled: bool,
    policy: proxy::ProxyPolicyConfig,
}

fn convert_rewrite_action(action: &RewriteAction) -> proxy::RewriteAction {
    match action {
        RewriteAction::SetHeader { name, value } => proxy::RewriteAction::SetHeader {
            name: name.clone(),
            value: value.clone(),
        },
        RewriteAction::RemoveHeader { name } => {
            proxy::RewriteAction::RemoveHeader { name: name.clone() }
        }
        RewriteAction::SetUrl { url } => proxy::RewriteAction::SetUrl { url: url.clone() },
        RewriteAction::SetBody { body } => proxy::RewriteAction::SetBody { body: body.clone() },
        RewriteAction::SetStatus { code } => proxy::RewriteAction::SetStatus { code: *code },
        RewriteAction::SetQuery { key, value } => proxy::RewriteAction::SetQuery {
            key: key.clone(),
            value: value.clone(),
        },
        RewriteAction::RemoveQuery { key } => {
            proxy::RewriteAction::RemoveQuery { key: key.clone() }
        }
    }
}

impl TryFrom<&DaoSettings> for ProxyLaunchConfig {
    type Error = anyhow::Error;

    fn try_from(settings: &DaoSettings) -> Result<Self> {
        let http_port = settings.http_port.unwrap_or(8080);
        let https_port = settings.https_port.unwrap_or(8443);
        if http_port == 0 || https_port == 0 {
            anyhow::bail!("Proxy ports must be greater than zero");
        }
        if http_port == https_port {
            anyhow::bail!("HTTP and HTTPS proxy ports must be different");
        }
        if settings.max_clients == 0 {
            anyhow::bail!("max_clients must be greater than zero");
        }
        if settings.max_concurrent_streams == 0 {
            anyhow::bail!("max_concurrent_streams must be greater than zero");
        }
        if settings.proxy_idle_timeout_secs == 0 || settings.upstream_idle_timeout_secs == 0 {
            anyhow::bail!("Proxy idle timeouts must be greater than zero");
        }
        if settings.max_body_capture_size == 0 {
            anyhow::bail!("max_body_capture_size must be greater than zero");
        }
        let storage_enabled = settings.storage_enabled && settings.full_persistence;
        if storage_enabled
            && (settings.storage_retention_days == 0 || settings.storage_max_records == 0)
        {
            anyhow::bail!("Storage retention and max records must be greater than zero");
        }

        let storage_config = proxy::StorageConfig::builder()
            .enabled(storage_enabled)
            .storage_path(DaoSettings::config_dir())
            .retention_days(settings.storage_retention_days)
            .max_records(settings.storage_max_records)
            .build();
        let engine = ProxyConfig::builder()
            .http_port(http_port)
            .https_port(https_port)
            .proxy_idle_timeout(Duration::from_secs(settings.proxy_idle_timeout_secs))
            .upstream_idle_timeout(Duration::from_secs(settings.upstream_idle_timeout_secs))
            .keepalive(settings.keepalive)
            .sni_consistency(settings.sni_consistency)
            .max_clients(settings.max_clients)
            .max_concurrent_streams(settings.max_concurrent_streams)
            .capture_body(settings.capture_body)
            .max_body_capture_size(settings.max_body_capture_size)
            .storage_config(storage_config)
            .build();

        const THROTTLE_PROFILES: &[&str] =
            &["56K Modem", "ISDN", "3G", "4G/LTE", "WiFi", "No Limit"];
        if settings.throttle_enabled
            && !THROTTLE_PROFILES.contains(&settings.throttle_profile.as_str())
        {
            anyhow::bail!("Unknown throttle profile: {}", settings.throttle_profile);
        }

        let policy = proxy::ProxyPolicyConfig {
            rewrite_rules: settings
                .rewrite_rules
                .iter()
                .map(|rule| proxy::RewriteRule {
                    id: rule.id.clone(),
                    name: rule.name.clone(),
                    url_pattern: rule.url_pattern.clone(),
                    method: rule.method.clone(),
                    actions: rule.actions.iter().map(convert_rewrite_action).collect(),
                    enabled: rule.enabled,
                })
                .collect(),
            breakpoint_rules: settings
                .breakpoint_rules
                .iter()
                .map(|rule| proxy::breakpoint::BreakpointRule {
                    id: rule.id.clone(),
                    name: rule.name.clone(),
                    url_pattern: rule.url_pattern.clone(),
                    method: rule.method.clone(),
                    phase: match rule.phase {
                        BreakpointPhase::Request => proxy::breakpoint::BreakpointPhase::Request,
                        BreakpointPhase::Response => proxy::breakpoint::BreakpointPhase::Response,
                    },
                    enabled: settings.breakpoints_enabled && rule.enabled,
                })
                .collect(),
            map_local_rules: settings
                .map_rules
                .iter()
                .filter(|rule| rule.map_type == MapType::Local)
                .map(|rule| proxy::MapLocalRule {
                    id: rule.id.clone(),
                    name: rule.name.clone(),
                    url_pattern: rule.url_pattern.clone(),
                    local_path: rule.target.clone(),
                    enabled: rule.enabled,
                })
                .collect(),
            map_remote_rules: settings
                .map_rules
                .iter()
                .filter(|rule| rule.map_type == MapType::Remote)
                .map(|rule| proxy::MapRemoteRule {
                    id: rule.id.clone(),
                    name: rule.name.clone(),
                    url_pattern: rule.url_pattern.clone(),
                    target_url: rule.target.clone(),
                    enabled: rule.enabled,
                })
                .collect(),
            throttle_enabled: settings.throttle_enabled,
            throttle_profile: settings.throttle_profile.clone(),
            no_cache_enabled: settings.no_cache_enabled,
        };

        Ok(Self {
            engine,
            ssl_proxying_enabled: settings.ssl_proxying_enabled,
            storage_enabled,
            policy,
        })
    }
}

pub(crate) struct ProxyService {
    proxy_runtime: Arc<Mutex<Option<ProxyRuntime>>>,
    relay_thread: Option<thread::JoinHandle<()>>,
    relay_stop: Option<oneshot::Sender<()>>,
    config: ProxyConfig,
    ssl_proxying_enabled: bool,
    storage_enabled: bool,
    policy: proxy::ProxyPolicyConfig,
    running: bool,
    traffic_tx: broadcast::Sender<TrafficRecord>,
    breakpoint_tx: broadcast::Sender<proxy::breakpoint::BreakpointHit>,
}

impl ProxyService {
    pub fn new(
        config: ProxyLaunchConfig,
        breakpoint_tx: broadcast::Sender<proxy::breakpoint::BreakpointHit>,
    ) -> Self {
        let (traffic_tx, _) = broadcast::channel(1024);
        Self {
            proxy_runtime: Arc::new(Mutex::new(None)),
            relay_thread: None,
            relay_stop: None,
            config: config.engine,
            ssl_proxying_enabled: config.ssl_proxying_enabled,
            storage_enabled: config.storage_enabled,
            policy: config.policy,
            running: false,
            traffic_tx,
            breakpoint_tx,
        }
    }

    fn convert_record(record: proxy::TrafficRecord) -> TrafficRecord {
        TrafficRecord::Proxy(Box::new(record))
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
        let storage_enabled = self.storage_enabled;
        let policy = self.policy.clone();
        let traffic_tx = self.traffic_tx.clone();
        let breakpoint_tx = self.breakpoint_tx.clone();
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
                    let options = ProxyOptions::new(config.clone())
                        .with_storage(storage_enabled)
                        .with_policy(policy);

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
                    let mut breakpoint_rx = proxy_rt.subscribe_breakpoints();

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
                            hit = breakpoint_rx.recv() => {
                                match hit {
                                    Ok(hit) => { let _ = breakpoint_tx.send(hit); }
                                    Err(broadcast::error::RecvError::Lagged(count)) => debug!("Breakpoint relay lagged by {} hits", count),
                                    Err(broadcast::error::RecvError::Closed) => break,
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

    fn subscribe(&self) -> broadcast::Receiver<TrafficRecord> {
        self.traffic_tx.subscribe()
    }

    fn name(&self) -> &'static str {
        "Proxy"
    }

    fn traffic_storage(&self) -> Option<Arc<proxy::TrafficStorage>> {
        self.proxy_runtime
            .lock()
            .ok()
            .and_then(|runtime| runtime.as_ref().map(|runtime| runtime.storage().clone()))
    }

    fn respond_breakpoint(
        &self,
        id: &str,
        decision: proxy::breakpoint::BreakpointDecision,
    ) -> Result<()> {
        if let Ok(guard) = self.proxy_runtime.lock() {
            if let Some(ref rt) = *guard {
                return rt.respond_breakpoint(id, decision);
            }
        }
        anyhow::bail!("Proxy runtime is not active")
    }
}

pub(crate) fn factory_proxy(
    config: ProxyLaunchConfig,
    breakpoint_tx: broadcast::Sender<proxy::breakpoint::BreakpointHit>,
) -> Box<dyn NetAgent> {
    Box::new(ProxyService::new(config, breakpoint_tx))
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
        let mut settings = DaoSettings::default();
        settings.http_port = Some(http_port);
        settings.https_port = Some(https_port);
        settings.ssl_proxying_enabled = false;
        settings.storage_enabled = false;
        let config = ProxyLaunchConfig::try_from(&settings).expect("valid launch config");
        let (breakpoint_tx, _) = broadcast::channel(4);
        let mut service = ProxyService::new(config, breakpoint_tx);

        service.start().expect("proxy should start");
        assert!(service.running);

        service.stop();
        assert!(!service.running);
    }

    #[test]
    fn launch_config_maps_supported_runtime_settings() {
        let mut settings = DaoSettings::default();
        settings.http_port = Some(18080);
        settings.https_port = Some(18443);
        settings.keepalive = false;
        settings.max_clients = 77;
        settings.max_concurrent_streams = 13;
        settings.proxy_idle_timeout_secs = 31;
        settings.upstream_idle_timeout_secs = 47;
        settings.capture_body = false;
        settings.max_body_capture_size = 4096;
        settings.storage_enabled = true;
        settings.full_persistence = true;
        settings.storage_retention_days = 9;
        settings.storage_max_records = 1234;

        let config = ProxyLaunchConfig::try_from(&settings).expect("valid launch config");

        assert_eq!(config.engine.http_port, Some(18080));
        assert_eq!(config.engine.https_port, Some(18443));
        assert!(!config.engine.keepalive);
        assert_eq!(config.engine.max_clients, 77);
        assert_eq!(config.engine.max_concurrent_streams, 13);
        assert_eq!(config.engine.proxy_idle_timeout, Duration::from_secs(31));
        assert_eq!(config.engine.upstream_idle_timeout, Duration::from_secs(47));
        assert!(!config.engine.capture_body);
        assert_eq!(config.engine.max_body_capture_size, 4096);
        assert!(config.storage_enabled);
        assert_eq!(config.engine.storage_config.retention_days, 9);
        assert_eq!(config.engine.storage_config.max_records, 1234);
        assert_eq!(
            config.engine.storage_config.storage_path,
            DaoSettings::config_dir()
        );
    }

    #[test]
    fn launch_config_rejects_invalid_runtime_settings() {
        let mut settings = DaoSettings::default();
        settings.https_port = settings.http_port;
        assert!(ProxyLaunchConfig::try_from(&settings).is_err());

        settings.https_port = Some(8443);
        settings.max_clients = 0;
        assert!(ProxyLaunchConfig::try_from(&settings).is_err());
    }

    #[test]
    fn launch_config_keeps_storage_in_memory_without_full_persistence() {
        let settings = DaoSettings::default();
        let config = ProxyLaunchConfig::try_from(&settings).expect("valid launch config");
        assert!(!config.storage_enabled);
        assert!(!config.engine.storage_config.enabled);
    }
}
