use std::{
    sync::mpsc,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

use anyhow::{Result, anyhow};
use proxy::{ProxyConfig, ProxyOptions, ProxyRuntime};
use tokio::sync::{broadcast, oneshot};
use tracing::{debug, error, info, warn};

use crate::model::traffic::TrafficRecord;
use crate::service::agent::NetAgent;
use crate::settings::{BreakpointPhase, DaoSettings, MapType, RewriteAction};

#[derive(Clone)]
pub(crate) struct ProxyLaunchConfig {
    engine: ProxyConfig,
    ssl_proxying_enabled: bool,
    ssl_hosts: Vec<String>,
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
        let engine_builder = ProxyConfig::builder()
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
            // Manual device setup points a phone's HTTP proxy at this port and
            // then opens /cert to install the root CA. The path is read per
            // request, so a CA generated after startup is served immediately
            // and nothing is created behind the user's back.
            .local_cert_page(proxy::LocalCertPage::new(
                proxy::ca::RootCa::default_cert_path(),
            ));
        // An unlisted port makes ProxyServer bind all interfaces. Restrict
        // *both* listeners, including when desktop tests use the backend
        // as a dependency (cfg(test) does not propagate to dependencies).
        #[cfg(any(test, feature = "test-support"))]
        let engine_builder = engine_builder.listen_sockets(
            [http_port, https_port]
                .map(|port| ([127, 0, 0, 1], port).into())
                .to_vec(),
        );
        let engine = engine_builder.build();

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
                        BreakpointPhase::Both => proxy::breakpoint::BreakpointPhase::Both,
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
            dns_spoof_rules: settings
                .dns_spoof_rules
                .iter()
                .map(|rule| proxy::dns_spoof::DnsSpoofRule {
                    id: rule.id.clone(),
                    name: rule.name.clone(),
                    host_pattern: rule.host_pattern.clone(),
                    target_ip: rule.target_ip.clone(),
                    enabled: rule.enabled,
                })
                .collect(),
            throttle_enabled: settings.throttle_enabled,
            throttle_profile: settings.throttle_profile.clone(),
            no_cache_enabled: settings.no_cache_enabled,
        };

        info!(
            target: "qianlier_proxy",
            http_port = http_port,
            https_port = https_port,
            ssl_proxying_enabled = settings.ssl_proxying_enabled,
            capture_body = settings.capture_body,
            max_body_capture_size = settings.max_body_capture_size,
            storage_enabled = storage_enabled,
            rewrite_rules = policy.rewrite_rules.len(),
            breakpoint_rules = policy.breakpoint_rules.len(),
            map_local_rules = policy.map_local_rules.len(),
            map_remote_rules = policy.map_remote_rules.len(),
            dns_spoof_rules = policy.dns_spoof_rules.len(),
            throttle_enabled = policy.throttle_enabled,
            no_cache_enabled = policy.no_cache_enabled,
            "proxy.launch_config.ready"
        );

        Ok(Self {
            engine,
            ssl_proxying_enabled: settings.ssl_proxying_enabled,
            ssl_hosts: settings.ssl_proxying_hosts.clone(),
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
    ssl_hosts: Vec<String>,
    mitm_policy: Option<proxy::mitm_policy::SharedMitmPolicy>,
    storage_enabled: bool,
    policy: proxy::ProxyPolicyConfig,
    running: bool,
    traffic_tx: broadcast::Sender<TrafficRecord>,
    breakpoint_tx: super::BreakpointBus,
    notice_tx: broadcast::Sender<proxy::ProxyNotice>,
}

impl ProxyService {
    pub fn new(
        config: ProxyLaunchConfig,
        breakpoint_tx: super::BreakpointBus,
        notice_tx: broadcast::Sender<proxy::ProxyNotice>,
    ) -> Self {
        let (traffic_tx, _) = broadcast::channel(1024);
        Self {
            proxy_runtime: Arc::new(Mutex::new(None)),
            relay_thread: None,
            relay_stop: None,
            config: config.engine,
            ssl_proxying_enabled: config.ssl_proxying_enabled,
            ssl_hosts: config.ssl_hosts,
            mitm_policy: None,
            storage_enabled: config.storage_enabled,
            policy: config.policy,
            running: false,
            traffic_tx,
            breakpoint_tx,
            notice_tx,
        }
    }

    fn convert_record(record: proxy::TrafficRecord) -> TrafficRecord {
        TrafficRecord::Proxy(Box::new(record))
    }

    /// Flip per-host HTTPS interception, updating the live policy without a
    /// restart. Returns the resulting decryption state for the host. Also
    /// tracks the host set so a later start rebuilds the same policy.
    pub(crate) fn set_host_decryption(&mut self, host: &str, enabled: bool) -> Result<bool> {
        if enabled {
            let normalized = host.trim().to_lowercase();
            if !self.ssl_hosts.iter().any(|entry| entry == &normalized) {
                self.ssl_hosts.push(normalized);
            }
        } else {
            let target = host.trim().to_lowercase();
            self.ssl_hosts.retain(|entry| entry != &target);
        }
        let state = match &self.mitm_policy {
            Some(policy) => policy.set_host(host, enabled),
            None => self.ssl_proxying_enabled || enabled,
        };
        Ok(state)
    }
}

impl NetAgent for ProxyService {
    fn running_http_port(&self) -> Option<u16> {
        if !self.running || self.relay_thread.as_ref()?.is_finished() {
            return None;
        }
        // The runtime is installed only after run() has bound its listeners.
        self.proxy_runtime.lock().ok()?.as_ref()?;
        self.config.http_port
    }

    fn set_host_decryption(&mut self, host: &str, enabled: bool) -> Result<bool> {
        ProxyService::set_host_decryption(self, host, enabled)
    }

    fn start(&mut self) -> Result<()> {
        if self.running {
            info!(target: "qianlier_proxy", "proxy.service.restart_requested");
            self.stop();
        }

        let started_at = std::time::Instant::now();
        info!(
            target: "qianlier_proxy",
            http_port = ?self.config.http_port,
            https_port = ?self.config.https_port,
            ssl_proxying_enabled = self.ssl_proxying_enabled,
            storage_enabled = self.storage_enabled,
            "proxy.service.start"
        );

        // Provision a CA when interception is on globally OR for an explicit
        // per-host allow-list, so right-click "decrypt this host" works with
        // the master switch off.
        let ssl_hosts = self.ssl_hosts.clone();
        let mitm_policy =
            proxy::mitm_policy::SharedMitmPolicy::new(self.ssl_proxying_enabled, ssl_hosts.clone());
        let cert_cache = if self.ssl_proxying_enabled || !ssl_hosts.is_empty() {
            let ca = proxy::ca::RootCa::load_or_create(proxy::ca::CaAlgorithm::EcdsaP256)
                .map_err(|e| anyhow!("Failed to load/create Root CA: {}", e))?;
            let cert_cache = Arc::new(proxy::ca::CertCache::new(ca, 256));
            info!(
                target: "qianlier_proxy",
                cert_path = %cert_cache.ca().cert_path().display(),
                host_allowlist = ssl_hosts.len(),
                "proxy.ca.ready"
            );
            Some(cert_cache)
        } else {
            info!(
                target: "qianlier_proxy",
                "proxy.ssl_proxying.disabled_passthrough"
            );
            None
        };

        let config = self.config.clone();
        let storage_enabled = self.storage_enabled;
        let policy = self.policy.clone();
        let traffic_tx = self.traffic_tx.clone();
        let breakpoint_tx = self.breakpoint_tx.clone();
        let notice_tx = self.notice_tx.clone();
        let proxy_rt_ref = self.proxy_runtime.clone();
        let policy_for_runtime = mitm_policy.clone();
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
                        error!(target: "qianlier_proxy", "{}", msg);
                        if startup_tx.send(Err(msg)).is_err() {
                            debug!(target: "qianlier_proxy", "Proxy startup receiver dropped");
                        }
                        return;
                    }
                };

                runtime.block_on(async move {
                    let options = ProxyOptions::new(config.clone())
                        .with_storage(storage_enabled)
                        .with_policy(policy)
                        .with_mitm_policy(policy_for_runtime)
                        .with_client_app_resolver(
                            crate::service::source_app::default_resolver(),
                        );
                    info!(
                        target: "qianlier_proxy",
                        http_port = ?config.http_port,
                        https_port = ?config.https_port,
                        storage_enabled = storage_enabled,
                        "proxy.runtime.create"
                    );

                    let proxy_rt = match ProxyRuntime::new(options, cert_cache).await {
                        Ok(rt) => rt,
                        Err(e) => {
                            let msg = format!("Failed to create proxy runtime: {}", e);
                            error!(target: "qianlier_proxy", "{}", msg);
                            if startup_tx.send(Err(msg)).is_err() {
                                debug!(target: "qianlier_proxy", "Proxy startup receiver dropped");
                            }
                            return;
                        }
                    };

                    let (receiver, mut notice_rx) = match proxy_rt.run().await {
                        Ok(channels) => channels,
                        Err(e) => {
                            let msg = format!("Failed to start proxy server: {}", e);
                            error!(target: "qianlier_proxy", "{}", msg);
                            proxy_rt.shutdown();
                            if startup_tx.send(Err(msg)).is_err() {
                                debug!(target: "qianlier_proxy", "Proxy startup receiver dropped");
                            }
                            return;
                        }
                    };
                    let mut breakpoint_rx = proxy_rt.subscribe_breakpoints();
                    let relay_lifetime = Arc::new(());

                    match proxy_rt_ref.lock() {
                        Ok(mut guard) => {
                            *guard = Some(proxy_rt);
                        }
                        Err(err) => {
                            let msg = format!("Failed to store proxy runtime: {}", err);
                            error!(target: "qianlier_proxy", "{}", msg);
                            if startup_tx.send(Err(msg)).is_err() {
                                debug!(target: "qianlier_proxy", "Proxy startup receiver dropped");
                            }
                            return;
                        }
                    }

                    info!(
                        target: "qianlier_proxy",
                        http_port = ?config.http_port,
                        https_port = ?config.https_port,
                        "proxy.runtime.started"
                    );
                    if startup_tx.send(Ok(())).is_err() {
                        debug!(target: "qianlier_proxy", "Proxy startup receiver dropped");
                    }

                    let mut rx = receiver;
                    loop {
                        tokio::select! {
                            _ = &mut relay_stop_rx => break,
                            record = rx.recv() => {
                                let Some(proxy_record) = record else {
                                    break;
                                };
                                debug!(
                                    target: "qianlier_proxy",
                                    record_id = %proxy_record.id,
                                    method = %proxy_record.request.method,
                                    host = ?proxy_record.request.host,
                                    status = ?proxy_record.response.as_ref().map(|response| response.status_code),
                                    source = ?proxy_record.metadata.source,
                                    "proxy.record.emit"
                                );
                                let record = Self::convert_record(proxy_record);
                                if let Err(err) = traffic_tx.send(record) {
                                    debug!(target: "qianlier_proxy", "Proxy traffic relay has no receivers: {}", err);
                                }
                            }
                            notice = notice_rx.recv() => {
                                match notice {
                                    Some(proxy_notice) => {
                                        debug!(
                                            target: "qianlier_proxy",
                                            "proxy.notice.emit"
                                        );
                                        if notice_tx.send(proxy_notice).is_err() {
                                            debug!(target: "qianlier_proxy", "Proxy notice relay has no subscribers");
                                        }
                                    }
                                    // The mpsc notice channel closed when the server
                                    // shut down; stop the relay instead of busy-looping.
                                    None => break,
                                }
                            }
                            hit = breakpoint_rx.recv() => {
                                match hit {
                                    Ok(hit) => {
                                        debug!(
                                            target: "qianlier_proxy",
                                            hit_id = %hit.id,
                                            rule_id = %hit.rule_id,
                                            phase = ?hit.phase,
                                            "proxy.breakpoint.emit"
                                        );
                                        breakpoint_tx.publish(hit,&relay_lifetime);
                                    }
                                    Err(broadcast::error::RecvError::Lagged(count)) => warn!(
                                        target: "qianlier_proxy",
                                        dropped = count,
                                        "proxy.breakpoint.relay_lagged"
                                    ),
                                    Err(broadcast::error::RecvError::Closed) => break,
                                }
                            }
                        }
                    }

                    info!(target: "qianlier_proxy", "proxy.runtime.relay_stopped");
                    if let Ok(mut guard) = proxy_rt_ref.lock() {
                        if let Some(rt) = guard.take() {
                            rt.shutdown();
                        }
                    } else {
                        error!(target: "qianlier_proxy", "Failed to lock proxy runtime during cleanup");
                    }
                });
            })
            .map_err(|err| anyhow!("Failed to spawn proxy runtime thread: {}", err))?;

        match startup_rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Ok(())) => {}
            Ok(Err(msg)) => {
                if relay_stop_tx.send(()).is_err() {
                    debug!(target: "qianlier_proxy", "Proxy relay already stopped after startup failure");
                }
                if handle.join().is_err() {
                    error!(target: "qianlier_proxy", "Proxy runtime thread panicked after startup failure");
                }
                return Err(anyhow!(msg));
            }
            Err(err) => {
                if relay_stop_tx.send(()).is_err() {
                    debug!(target: "qianlier_proxy", "Proxy relay already stopped after startup timeout");
                }
                if handle.join().is_err() {
                    error!(target: "qianlier_proxy", "Proxy runtime thread panicked after startup timeout");
                }
                return Err(anyhow!("Timed out waiting for proxy startup: {}", err));
            }
        }

        self.relay_thread = Some(handle);
        self.relay_stop = Some(relay_stop_tx);
        self.mitm_policy = Some(mitm_policy);
        self.running = true;
        info!(
            target: "qianlier_proxy",
            elapsed_ms = started_at.elapsed().as_millis(),
            "proxy.service.started"
        );

        Ok(())
    }

    fn stop(&mut self) {
        if !self.running {
            return;
        }

        let started_at = std::time::Instant::now();
        info!(target: "qianlier_proxy", "proxy.service.stop");

        if let Some(stop) = self.relay_stop.take() {
            if stop.send(()).is_err() {
                debug!(target: "qianlier_proxy", "Proxy relay was already stopped");
            }
        }

        if let Ok(mut guard) = self.proxy_runtime.lock() {
            if let Some(rt) = guard.take() {
                rt.shutdown();
            }
        }

        if let Some(handle) = self.relay_thread.take() {
            if handle.join().is_err() {
                error!(target: "qianlier_proxy", "Proxy runtime thread panicked during shutdown");
            }
        }

        self.running = false;
        self.mitm_policy = None;

        info!(
            target: "qianlier_proxy",
            elapsed_ms = started_at.elapsed().as_millis(),
            "proxy.service.stopped"
        );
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
                debug!(
                    target: "qianlier_proxy",
                    hit_id = %id,
                    "proxy.breakpoint.respond"
                );
                return rt.respond_breakpoint(id, decision);
            }
        }
        anyhow::bail!("Proxy runtime is not active")
    }
}

pub(crate) fn factory_proxy(
    config: ProxyLaunchConfig,
    breakpoint_tx: super::BreakpointBus,
    notice_tx: broadcast::Sender<proxy::ProxyNotice>,
) -> Box<dyn NetAgent> {
    Box::new(ProxyService::new(config, breakpoint_tx, notice_tx))
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(crate) fn assert_listeners(ports: [u16; 2], running: bool) {
        for port in ports {
            let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
            let pid = std::process::id();
            if running {
                // A loopback client could also reach a wildcard listener.
                // Inspect the kernel endpoints of this test process on macOS.
                #[cfg(target_os = "macos")]
                {
                    let output = std::process::Command::new("/usr/sbin/lsof")
                        .args([
                            "-nP",
                            "-a",
                            "-p",
                            &pid.to_string(),
                            &format!("-iTCP:{port}"),
                            "-sTCP:LISTEN",
                            "-Fn",
                        ])
                        .output()
                        .unwrap();
                    let names = String::from_utf8(output.stdout).unwrap();
                    assert!(output.status.success(), "{names} {:?}", output.stderr);
                    assert_eq!(
                        names
                            .lines()
                            .filter_map(|line| line.strip_prefix('n'))
                            .collect::<Vec<_>>(),
                        [addr.to_string()]
                    );
                }
                #[cfg(not(target_os = "macos"))]
                assert_eq!(
                    std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(1))
                        .unwrap()
                        .peer_addr()
                        .unwrap(),
                    addr
                );
            } else {
                let rebound = std::net::TcpListener::bind(addr).unwrap();
                assert_eq!(rebound.local_addr().unwrap(), addr);
            }
            eprintln!("pid={pid} {addr} running={running}");
        }
    }

    pub(crate) fn available_ports() -> (u16, u16) {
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
        let breakpoint_tx = super::super::BreakpointBus::new();
        let (notice_tx, _) = broadcast::channel(4);
        let mut service = ProxyService::new(config, breakpoint_tx, notice_tx);

        service.start().expect("proxy should start");
        assert!(service.running);
        assert_listeners([http_port, https_port], true);

        service.stop();
        assert_listeners([http_port, https_port], false);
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

        assert_eq!(
            config.engine.listen_sockets,
            [18080, 18443].map(|port| std::net::SocketAddr::from(([127, 0, 0, 1], port)))
        );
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
