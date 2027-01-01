use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

use tracing::{info, warn};

use super::RECOVERY_FILE;
use super::backend::{EnableSystemProxyRequest, SystemProxyBackend};
use super::model::{
    AppliedProxyEndpoint, NetworkServiceProxyState, ProxyEndpointState, SystemProxyDiagnostics,
    SystemProxyStatus,
};
use super::networksetup::NetworkSetupBackend;
use super::recovery::{self, RecoverySnapshot};

pub struct SystemProxyManager {
    backend: Box<dyn SystemProxyBackend>,
    native_read_available: bool,
    recovery_path: PathBuf,
    recovery: Option<RecoverySnapshot>,
    startup_recovery: bool,
    allow_endpoint_probe: bool,
    ui_test_isolation: bool,
    #[cfg(feature = "test-support")]
    fixture_context: Option<crate::ui_test_guard::UiFixtureContext>,
}

impl SystemProxyManager {
    #[cfg(test)]
    pub(crate) fn for_clear_command_test() -> Self {
        Self::with_backend(Box::new(NetworkSetupBackend::new()), false, PathBuf::new())
    }

    pub fn new() -> Self {
        Self::with_backend(
            Box::new(NetworkSetupBackend::new()),
            native_read_available(),
            crate::settings::DaoSettings::config_dir().join(RECOVERY_FILE),
        )
    }

    fn with_backend(
        backend: Box<dyn SystemProxyBackend>,
        native_read_available: bool,
        recovery_path: PathBuf,
    ) -> Self {
        let recovery = recovery::load(&recovery_path);
        Self {
            backend,
            native_read_available,
            recovery_path,
            startup_recovery: recovery.is_some(),
            recovery,
            allow_endpoint_probe: true,
            ui_test_isolation: false,
            #[cfg(feature = "test-support")]
            fixture_context: None,
        }
    }

    /// Construct the system-proxy seam used by the explicit desktop UI fixture.
    /// It neither probes host availability nor reads a persisted recovery file.
    #[cfg(feature = "test-support")]
    pub fn for_ui_tests(context: crate::ui_test_guard::UiFixtureContext) -> Self {
        Self {
            backend: Box::new(UiTestSystemProxyBackend),
            native_read_available: false,
            recovery_path: PathBuf::new(),
            recovery: None,
            startup_recovery: false,
            allow_endpoint_probe: false,
            ui_test_isolation: true,
            fixture_context: Some(context),
        }
    }

    /// Reports the no-host-access configuration of this manager instance.
    #[cfg(feature = "test-support")]
    pub fn is_ui_test_isolated(&self) -> bool {
        self.ui_test_isolation
            && !self.native_read_available
            && !self.allow_endpoint_probe
            && self.recovery.is_none()
            && !self.startup_recovery
    }

    pub fn recover_after_unclean_exit(&mut self) -> anyhow::Result<()> {
        // A delayed startup job must never undo a new takeover, even if
        // manual restoration and re-enable raced ahead of this worker.
        if std::mem::take(&mut self.startup_recovery) {
            info!(
                target: "qianlier_system_proxy",
                "system_proxy.recovery.start"
            );
            self.restore()?;
            info!(
                target: "qianlier_system_proxy",
                "system_proxy.recovery.complete"
            );
        }
        Ok(())
    }

    pub fn status_for(
        &self,
        endpoint: Option<&AppliedProxyEndpoint>,
    ) -> anyhow::Result<SystemProxyStatus> {
        self.status_for_service(None, endpoint)
    }

    pub fn status_for_service(
        &self,
        requested: Option<&str>,
        endpoint: Option<&AppliedProxyEndpoint>,
    ) -> anyhow::Result<SystemProxyStatus> {
        let services = self.backend.list_services()?;
        let selected = requested
            .or_else(|| {
                self.recovery
                    .as_ref()
                    .map(|snapshot| snapshot.applied.service.as_str())
            })
            .or_else(|| {
                let primary = self.backend.primary_service()?;
                services.iter().find(|s| **s == primary).map(String::as_str)
            })
            .or_else(|| {
                ["Wi-Fi", "Wi Fi", "WLAN", "Ethernet"]
                    .into_iter()
                    .find_map(|name| {
                        services
                            .iter()
                            .find(|s| s.eq_ignore_ascii_case(name))
                            .map(String::as_str)
                    })
            })
            .or_else(|| services.first().map(String::as_str));
        let selected_service = selected.map(str::to_owned);
        let current = match selected {
            Some(service) if services.iter().any(|s| s == service) => {
                Some(self.backend.query_service(service)?)
            }
            Some(service) if requested.is_some() => {
                anyhow::bail!("Network service is unavailable or disabled: {service}")
            }
            _ => None,
        };
        let snapshot = self
            .recovery
            .as_ref()
            .filter(|r| Some(r.applied.service.as_str()) == selected);
        let managed = current
            .as_ref()
            .filter(|s| snapshot.is_some_and(|r| matches_applied_snapshot(s, r)))
            .cloned();
        let recovery_stale = (snapshot.is_some() && managed.is_none())
            || (self.recovery.is_none() && self.recovery_path.try_exists()?);
        let competing_proxy = current
            .as_ref()
            .is_some_and(|s| s.environment.has_competing_proxy());
        let external_conflict = managed.is_none() && current.as_ref().is_some_and(unmanaged_proxy);
        let endpoint_ready = if let Some(managed) = &managed {
            self.allow_endpoint_probe
                && check_port_ready(&managed.web.server, managed.web.port).is_ok()
        } else {
            self.allow_endpoint_probe && endpoint.is_some_and(is_endpoint_ready)
        };
        Ok(SystemProxyStatus {
            services,
            managed,
            diagnostics: SystemProxyDiagnostics {
                backend: self.backend.kind(),
                native_read_available: self.native_read_available,
                selected_service,
                competing_proxy,
                external_conflict,
                recovery_stale,
                endpoint_ready,
            },
        })
    }

    pub fn enable(
        &mut self,
        service: &str,
        host: &str,
        http_port: u16,
    ) -> anyhow::Result<SystemProxyStatus> {
        if self.ui_test_isolation {
            #[cfg(feature = "test-support")]
            if let Some(context) = &self.fixture_context {
                context.block(crate::ui_test_guard::Boundary::SystemProvider);
            }
            anyhow::bail!("System proxy access is unavailable in UI tests");
        }
        let request = EnableSystemProxyRequest {
            service: service.to_string(),
            endpoint: AppliedProxyEndpoint {
                host: host.to_string(),
                http_port,
            },
        };
        info!(
            target: "qianlier_system_proxy",
            %service,
            %host,
            http_port,
            "system_proxy.enable.start"
        );
        self.validate_local_endpoint(&request.endpoint)?;
        let status = self.enable_validated(request)?;
        info!(
            target: "qianlier_system_proxy",
            %service,
            "system_proxy.enable.complete"
        );
        Ok(status)
    }

    pub fn restore(&mut self) -> anyhow::Result<()> {
        if self.ui_test_isolation && self.recovery.is_none() {
            self.startup_recovery = false;
            return Ok(());
        }
        anyhow::ensure!(
            !self.ui_test_isolation,
            "System proxy access is unavailable in UI tests"
        );
        self.startup_recovery = false;
        let Some(snapshot) = self.recovery.clone() else {
            anyhow::ensure!(
                !self.recovery_path.try_exists()?,
                "Cannot read the recovery snapshot. Check system settings before retrying."
            );
            return Ok(());
        };
        info!(
            target: "qianlier_system_proxy",
            service = %snapshot.applied.service,
            "system_proxy.restore.start"
        );
        let current = self.backend.query_service(&snapshot.applied.service)?;
        // A crash after preparing the journal but before the first OS write
        // needs no restoration. Also handle a failed unlink after a restore.
        if restored(&current, &snapshot) {
            return self.clear_snapshot();
        }
        if !matches_applied_snapshot(&current, &snapshot) {
            warn!(
                target: "qianlier_system_proxy",
                service = %snapshot.applied.service,
                "system_proxy.restore.external_change_detected"
            );
            anyhow::bail!(
                "System proxy changed outside Qianlier; refusing to overwrite the newer configuration"
            );
        }
        self.restore_snapshot(&snapshot, &current)?;
        info!(
            target: "qianlier_system_proxy",
            service = %snapshot.applied.service,
            "system_proxy.restore.complete"
        );
        Ok(())
    }

    fn clear_snapshot(&mut self) -> anyhow::Result<()> {
        recovery::clear(&self.recovery_path)?;
        self.recovery = None;
        Ok(())
    }

    fn restore_snapshot(
        &mut self,
        snapshot: &RecoverySnapshot,
        current: &NetworkServiceProxyState,
    ) -> anyhow::Result<()> {
        let mut original = snapshot.original.clone();
        if !snapshot.environment_known {
            original.environment = current.environment.clone();
        }
        self.backend.apply_checked(current, &original)?;
        let after = self.backend.query_service(&snapshot.original.service)?;
        anyhow::ensure!(
            restored(&after, snapshot),
            "Restore verification failed. Recovery snapshot retained"
        );
        self.clear_snapshot()
    }

    fn rollback(&mut self, snapshot: &RecoverySnapshot) -> anyhow::Result<()> {
        let current = self.backend.query_service(&snapshot.original.service)?;
        if restored(&current, snapshot) {
            return self.clear_snapshot();
        }
        // networksetup writes the slots and bypass list separately. A foreign
        // change at any step wins over our rollback.
        anyhow::ensure!(
            current.service == snapshot.original.service
                && (current.web == snapshot.original.web || current.web == snapshot.applied.web)
                && (current.secure_web == snapshot.original.secure_web
                    || current.secure_web == snapshot.applied.secure_web)
                && (current.environment == snapshot.original.environment
                    || current.environment == snapshot.applied.environment),
            "System proxy changed outside Qianlier. Recovery snapshot retained"
        );
        self.restore_snapshot(snapshot, &current)
    }

    fn enable_validated(
        &mut self,
        request: EnableSystemProxyRequest,
    ) -> anyhow::Result<SystemProxyStatus> {
        let managed_endpoint = request.endpoint.clone();
        if self.recovery.is_some() {
            anyhow::bail!(
                "Restore the currently managed system proxy before selecting another service"
            );
        }
        if !self
            .backend
            .list_services()?
            .iter()
            .any(|candidate| candidate == &request.service)
        {
            anyhow::bail!(
                "Network service is unavailable or disabled: {}",
                request.service
            );
        }
        let original = self.backend.query_service(&request.service)?;
        if original.web.authenticated || original.secure_web.authenticated {
            anyhow::bail!(
                "Authenticated system proxies cannot be safely replaced because credentials are not readable"
            );
        }
        if original.environment.has_competing_proxy() {
            anyhow::bail!(
                "This network service already has PAC, SOCKS or automatic proxy discovery enabled; disable it manually before Qianlier manages HTTP/HTTPS proxy"
            );
        }
        anyhow::ensure!(
            original.service == request.service,
            "Unexpected network service"
        );
        anyhow::ensure!(
            !unmanaged_proxy(&original),
            "An external HTTP or HTTPS proxy is already enabled on this service"
        );
        let applied = NetworkServiceProxyState {
            service: request.service,
            web: ProxyEndpointState {
                enabled: true,
                server: request.endpoint.host.clone(),
                port: request.endpoint.http_port,
                authenticated: false,
            },
            // Both the Web (HTTP) and Secure Web (HTTPS) system-proxy slots
            // point at Qianlier's *plaintext* proxy listener: clients send an
            // explicit `CONNECT host:443` to the proxy port for HTTPS, so the
            // proxy port itself is never TLS. Pointing secure_web at the
            // internal direct-HTTPS listener (`https_port`) made browsers
            // probe/connect to a port that never speaks CONNECT, so no HTTPS
            // session was ever intercepted or recorded.
            secure_web: ProxyEndpointState {
                enabled: true,
                server: request.endpoint.host,
                port: request.endpoint.http_port,
                authenticated: false,
            },
            // Merge loopback bypass now so the persisted snapshot matches what
            // the backend actually writes; otherwise restore's consistency
            // check would reject the externally-visible state.
            environment: original.environment.with_managed_bypass(),
        };
        let snapshot = RecoverySnapshot {
            original,
            applied,
            environment_known: true,
        };
        recovery::persist(&self.recovery_path, &snapshot)?;
        self.recovery = Some(snapshot.clone());
        let service = &snapshot.applied.service;
        // Recheck the requested service after disk I/O, before any OS writes.
        let verified = self.backend.query_service(service);
        if verified.as_ref().ok() != Some(&snapshot.original) {
            self.clear_snapshot()?;
            verified?;
            anyhow::bail!("System proxy changed outside Qianlier before enable");
        }
        let result = self
            .backend
            .apply_checked(&snapshot.original, &snapshot.applied)
            .and_then(|()| {
                let status = self.status_for_service(Some(service), Some(&managed_endpoint))?;
                anyhow::ensure!(
                    status.managed.is_some(),
                    "System proxy write could not be verified"
                );
                Ok(status)
            });
        if let Err(error) = &result {
            warn!(
                target: "qianlier_system_proxy",
                service = %service,
                %error,
                "system_proxy.apply_failed_rolling_back"
            );
            if let Err(rollback) = self.rollback(&snapshot) {
                warn!(
                    target: "qianlier_system_proxy",
                    service = %service,
                    %rollback,
                    "system_proxy.rollback_failed"
                );
                anyhow::bail!("{error}. Rollback failed: {rollback}. Recovery snapshot retained");
            }
        }
        result
    }

    fn validate_local_endpoint(&self, endpoint: &AppliedProxyEndpoint) -> anyhow::Result<()> {
        // Both the Web and Secure Web slots bind to the single plaintext proxy
        // listener, so only that port must be reachable.
        check_port_ready(&endpoint.host, endpoint.http_port)
    }
}

#[cfg(feature = "test-support")]
struct UiTestSystemProxyBackend;

#[cfg(feature = "test-support")]
impl SystemProxyBackend for UiTestSystemProxyBackend {
    fn kind(&self) -> super::model::SystemProxyBackendKind {
        super::model::SystemProxyBackendKind::NetworkSetup
    }

    fn list_services(&self) -> anyhow::Result<Vec<String>> {
        Ok(Vec::new())
    }

    fn query_service(&self, service: &str) -> anyhow::Result<NetworkServiceProxyState> {
        anyhow::bail!("System proxy access is unavailable in UI tests: {service}")
    }

    fn apply_state(&self, _state: &NetworkServiceProxyState) -> anyhow::Result<()> {
        anyhow::bail!("System proxy writes are unavailable in UI tests")
    }
}

fn check_port_ready(host: &str, port: u16) -> anyhow::Result<()> {
    let address = format!("{host}:{port}");
    let socket = address
        .parse::<SocketAddr>()
        .map_err(|_| anyhow::anyhow!("System proxy endpoint must be an IP address: {address}"))?;
    TcpStream::connect_timeout(&socket, Duration::from_millis(250))
        .map(|_| ())
        .map_err(|error| {
            anyhow::anyhow!(
                "Qianlier proxy endpoint {address} is not reachable; start the proxy before enabling system proxy ({error})"
            )
        })
}

fn is_endpoint_ready(endpoint: &AppliedProxyEndpoint) -> bool {
    // Secure web shares the plaintext proxy listener (CONNECT for HTTPS).
    check_port_ready(&endpoint.host, endpoint.http_port).is_ok()
}

fn unmanaged_proxy(state: &NetworkServiceProxyState) -> bool {
    state.web.enabled
        || state.secure_web.enabled
        || state.web.authenticated
        || state.secure_web.authenticated
}

fn restored(current: &NetworkServiceProxyState, snapshot: &RecoverySnapshot) -> bool {
    // With no original server, networksetup turns the slot off but leaves the
    // most recent (inactive) host and port in its fields.
    let slot = |actual: &ProxyEndpointState,
                original: &ProxyEndpointState,
                applied: &ProxyEndpointState| {
        actual == original
            || (!actual.enabled
                && !actual.authenticated
                && !original.enabled
                && original.server.is_empty()
                && actual.server == applied.server
                && actual.port == applied.port)
    };
    current.service == snapshot.original.service
        && slot(&current.web, &snapshot.original.web, &snapshot.applied.web)
        && slot(
            &current.secure_web,
            &snapshot.original.secure_web,
            &snapshot.applied.secure_web,
        )
        && (!snapshot.environment_known || current.environment == snapshot.original.environment)
}

fn native_read_available() -> bool {
    #[cfg(target_os = "macos")]
    {
        super::system_configuration_macos::SystemConfigurationBackend::read_available()
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

fn matches_applied_snapshot(
    current: &NetworkServiceProxyState,
    snapshot: &RecoverySnapshot,
) -> bool {
    current.service == snapshot.applied.service
        && current.web == snapshot.applied.web
        && current.secure_web == snapshot.applied.secure_web
        && (!snapshot.environment_known || current.environment == snapshot.applied.environment)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::system_proxy::model::{ProxyEnvironmentState, SystemProxyBackendKind};
    use std::sync::{Arc, Mutex};

    #[derive(Clone)]
    struct FakeBackend {
        state: Arc<Mutex<NetworkServiceProxyState>>,
        services: Vec<String>,
    }

    impl SystemProxyBackend for FakeBackend {
        fn kind(&self) -> SystemProxyBackendKind {
            SystemProxyBackendKind::NetworkSetup
        }

        fn list_services(&self) -> anyhow::Result<Vec<String>> {
            Ok(self.services.clone())
        }

        fn query_service(&self, _: &str) -> anyhow::Result<NetworkServiceProxyState> {
            self.state
                .lock()
                .map(|state| state.clone())
                .map_err(|error| anyhow::anyhow!(error.to_string()))
        }

        fn apply_state(&self, state: &NetworkServiceProxyState) -> anyhow::Result<()> {
            *self
                .state
                .lock()
                .map_err(|error| anyhow::anyhow!(error.to_string()))? = state.clone();
            Ok(())
        }
    }

    fn original_state() -> NetworkServiceProxyState {
        NetworkServiceProxyState {
            service: "Wi-Fi".to_string(),
            web: ProxyEndpointState {
                enabled: false,
                server: "old.proxy".to_string(),
                port: 3128,
                authenticated: false,
            },
            secure_web: ProxyEndpointState {
                enabled: false,
                server: "secure.proxy".to_string(),
                port: 4443,
                authenticated: false,
            },
            environment: ProxyEnvironmentState::clean(),
        }
    }

    fn recovery_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("qianlier-{name}-{}.json", std::process::id()))
    }

    fn manager_with_state(
        state: Arc<Mutex<NetworkServiceProxyState>>,
        path: PathBuf,
    ) -> SystemProxyManager {
        SystemProxyManager::with_backend(
            Box::new(FakeBackend {
                state,
                services: vec!["Wi-Fi".to_string()],
            }),
            true,
            path,
        )
    }

    #[test]
    fn restores_the_original_proxy_instead_of_disabling_everything() {
        let state = Arc::new(Mutex::new(original_state()));
        let path = recovery_path("restore");
        let mut manager = manager_with_state(state.clone(), path.clone());

        manager
            .enable_validated(EnableSystemProxyRequest {
                service: "Wi-Fi".to_string(),
                endpoint: AppliedProxyEndpoint {
                    host: "127.0.0.1".to_string(),
                    http_port: 8080,
                },
            })
            .expect("enable");
        assert_eq!(state.lock().expect("state").web.server, "127.0.0.1");
        manager.restore().expect("restore");

        assert_eq!(*state.lock().expect("state"), original_state());
        assert!(!path.exists());
    }

    #[test]
    fn refuses_to_overwrite_an_external_proxy_change() {
        let state = Arc::new(Mutex::new(original_state()));
        let path = recovery_path("conflict");
        let mut manager = manager_with_state(state.clone(), path.clone());
        manager
            .enable_validated(EnableSystemProxyRequest {
                service: "Wi-Fi".to_string(),
                endpoint: AppliedProxyEndpoint {
                    host: "127.0.0.1".to_string(),
                    http_port: 8080,
                },
            })
            .expect("enable");
        state.lock().expect("state").web.server = "managed.company".to_string();

        let error = manager.restore().expect_err("external change must win");

        assert!(error.to_string().contains("changed outside"));
        assert_eq!(state.lock().expect("state").web.server, "managed.company");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn refuses_competing_proxy_modes() {
        for competing in 0..3 {
            let mut original = original_state();
            match competing {
                0 => original.environment.pac_enabled = true,
                1 => original.environment.socks_enabled = true,
                _ => original.environment.auto_discovery_enabled = true,
            }
            let state = Arc::new(Mutex::new(original));
            let path = recovery_path("competing");
            let mut manager = manager_with_state(state, path.clone());

            let error = manager
                .enable_validated(EnableSystemProxyRequest {
                    service: "Wi-Fi".to_string(),
                    endpoint: AppliedProxyEndpoint {
                        host: "127.0.0.1".to_string(),
                        http_port: 8080,
                    },
                })
                .expect_err("competing proxy mode should be preserved instead of replaced");

            assert!(error.to_string().contains("automatic proxy discovery"));
            let _ = std::fs::remove_file(path);
        }
    }

    #[test]
    fn legacy_recovery_snapshots_ignore_unknown_environment() {
        let mut current = original_state();
        current.environment.pac_enabled = true;
        let mut applied = current.clone();
        applied.environment = ProxyEnvironmentState::clean();
        let snapshot = RecoverySnapshot {
            original: original_state(),
            applied,
            environment_known: false,
        };

        assert!(matches_applied_snapshot(&current, &snapshot));
    }

    #[test]
    fn rejects_unreachable_local_endpoint() {
        let error = check_port_ready("127.0.0.1", 9).expect_err("discard port should be closed");
        assert!(error.to_string().contains("not reachable"));
    }

    #[test]
    fn status_reports_existing_http_proxy_as_external_conflict() {
        let mut original = original_state();
        original.web.enabled = true;
        let state = Arc::new(Mutex::new(original));
        let path = recovery_path("status-external");
        let manager = manager_with_state(state.clone(), path.clone());
        let http_listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind HTTP");
        let endpoint = AppliedProxyEndpoint {
            host: "127.0.0.1".to_string(),
            http_port: http_listener.local_addr().expect("HTTP addr").port(),
        };

        let status = manager.status_for(Some(&endpoint)).expect("status");

        assert!(status.diagnostics.endpoint_ready);
        assert!(status.diagnostics.external_conflict);
        assert!(!status.diagnostics.competing_proxy);
        assert!(status.managed.is_none());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn status_reports_stale_recovery_snapshot() {
        let state = Arc::new(Mutex::new(original_state()));
        let path = recovery_path("status-stale");
        let mut manager = manager_with_state(state.clone(), path.clone());
        let endpoint = AppliedProxyEndpoint {
            host: "127.0.0.1".to_string(),
            http_port: 8080,
        };
        manager
            .enable_validated(EnableSystemProxyRequest {
                service: "Wi-Fi".to_string(),
                endpoint: endpoint.clone(),
            })
            .expect("enable");

        // Simulate Qianlier disappearing and the original proxy being restored
        // externally without deleting Qianlier's recovery snapshot.
        *state.lock().expect("state") = original_state();
        let status = manager.status_for(Some(&endpoint)).expect("status");

        assert!(status.diagnostics.recovery_stale);
        assert!(status.managed.is_none());
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn enabling_adds_loopback_bypass_and_still_restores() {
        let mut original = original_state();
        original.environment.bypass_domains = vec!["*.local".to_string()];
        let state = Arc::new(Mutex::new(original));
        let path = recovery_path("bypass");
        let mut manager = manager_with_state(state.clone(), path.clone());

        // Port readiness check would fail against a fake backend; exercise the
        // validated path directly.
        manager
            .enable_validated(EnableSystemProxyRequest {
                service: "Wi-Fi".to_string(),
                endpoint: AppliedProxyEndpoint {
                    host: "127.0.0.1".to_string(),
                    http_port: 8080,
                },
            })
            .expect("enable");

        let applied = state.lock().expect("state").clone();
        assert!(
            applied
                .environment
                .bypass_domains
                .iter()
                .any(|entry| entry == "127.0.0.1")
        );
        assert!(
            applied
                .environment
                .bypass_domains
                .iter()
                .any(|entry| entry == "localhost")
        );
        // User's pre-existing entry is retained.
        assert!(
            applied
                .environment
                .bypass_domains
                .iter()
                .any(|entry| entry == "*.local")
        );

        manager
            .restore()
            .expect("snapshot still matches and restores");
        let restored = state.lock().expect("state").clone();
        assert_eq!(
            restored.environment.bypass_domains,
            vec!["*.local".to_string()]
        );
        let _ = std::fs::remove_file(path);
    }

    #[derive(Clone, Copy, PartialEq, Eq)]
    enum Fault {
        None,
        Race,
        Partial,
        Foreign,
        Rollback,
    }
    struct Recorder {
        state: NetworkServiceProxyState,
        writes: usize,
        reads: usize,
        fault: Fault,
        path: PathBuf,
    }
    struct JournalBackend(Arc<Mutex<Recorder>>);
    impl SystemProxyBackend for JournalBackend {
        fn kind(&self) -> SystemProxyBackendKind {
            SystemProxyBackendKind::NetworkSetup
        }
        fn list_services(&self) -> anyhow::Result<Vec<String>> {
            Ok(vec!["Ethernet".into(), "Wi-Fi".into()])
        }
        fn query_service(&self, name: &str) -> anyhow::Result<NetworkServiceProxyState> {
            if name == "Ethernet" {
                let mut other = original_state();
                other.service = name.into();
                other.environment.socks_enabled = true;
                other.web.enabled = true;
                return Ok(other);
            }
            let mut r = self.0.lock().unwrap();
            r.reads += 1;
            if r.fault == Fault::Race && r.reads == 2 {
                r.state.web.enabled = true;
            }
            Ok(r.state.clone())
        }
        fn apply_state(&self, next: &NetworkServiceProxyState) -> anyhow::Result<()> {
            let mut r = self.0.lock().unwrap();
            let journal =
                recovery::load(&r.path).expect("every OS write must have a readable journal");
            assert_eq!(journal.original.service, next.service);
            r.writes += 1;
            if r.writes == 1 && matches!(r.fault, Fault::Partial | Fault::Rollback | Fault::Foreign)
            {
                r.state.web = next.web.clone();
                if r.fault == Fault::Foreign {
                    r.state.environment.pac_enabled = true;
                }
                anyhow::bail!("second slot failed");
            }
            if r.writes > 1 && r.fault == Fault::Rollback {
                anyhow::bail!("rollback denied")
            }
            r.state = next.clone();
            Ok(())
        }
    }
    fn scenario(path: PathBuf, fault: Fault) -> (SystemProxyManager, Arc<Mutex<Recorder>>) {
        let log = Arc::new(Mutex::new(Recorder {
            state: original_state(),
            writes: 0,
            reads: 0,
            fault,
            path: path.clone(),
        }));
        let manager =
            SystemProxyManager::with_backend(Box::new(JournalBackend(log.clone())), false, path);
        (manager, log)
    }
    fn request() -> EnableSystemProxyRequest {
        EnableSystemProxyRequest {
            service: "Wi-Fi".into(),
            endpoint: AppliedProxyEndpoint {
                host: "127.0.0.1".into(),
                http_port: 8080,
            },
        }
    }
    #[test]
    fn unreadable_or_unwritable_recovery_never_touches_system() {
        let dir = tempfile::tempdir().unwrap();
        let bad = dir.path().join("existing");
        std::fs::write(&bad, b"broken").unwrap();
        for path in [bad.join("journal"), bad.clone()] {
            let (mut manager, log) = scenario(path, Fault::None);
            assert!(manager.enable_validated(request()).is_err());
            assert_eq!(log.lock().unwrap().writes, 0);
        }
        assert_eq!(std::fs::read(bad).unwrap(), b"broken");
    }
    #[tokio::test]
    async fn system_proxy_commands_require_our_running_listener_and_restore_once() {
        use crate::commands::system_proxy as api;
        use crate::{
            service::Service,
            settings::{DaoSettings, NetworkMode},
        };
        let dir = tempfile::tempdir().unwrap();
        let journal = dir.path().join("journal");
        let (manager, log) = scenario(journal.clone(), Fault::None);
        let (http, https) = crate::service::proxy::tests::available_ports();
        let settings = DaoSettings {
            http_port: Some(http),
            https_port: Some(https),
            storage_enabled: false,
            body_spill_enabled: false,
            ..Default::default()
        };
        let backend = crate::Backend::start(settings.clone(), false);
        let state = &backend.state;
        *state.system_proxy.lock().unwrap() = manager;
        // Deliberately detach the production gateway before starting anything.
        let (tx, _keep) = tokio::sync::broadcast::channel(4);
        let (status, _) = tokio::sync::broadcast::channel(4);
        *state.service.lock().await = Service::new(NetworkMode::Proxy, tx, status);
        let name = "Wi-Fi";
        assert!(api::enable_system_proxy(name.into(), state).await.is_err());
        state.service.lock().await.connect(&settings).await.unwrap();
        let other = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let draft = other.local_addr().unwrap().port();
        state.settings.lock().await.http_port = Some(draft);
        let (status, port) = api::system_proxy_snapshot(Some(name.into()), state)
            .await
            .unwrap();
        assert!(status.diagnostics.endpoint_ready && port == Some(http));
        assert!(
            api::enable_for_listener(name.into(), Some(draft), state)
                .await
                .is_err()
        );
        assert!(
            api::enable_system_proxy("Ethernet".into(), state)
                .await
                .is_err()
        );
        assert_eq!(log.lock().unwrap().writes, 0);
        let active = api::enable_for_listener(name.into(), port, state)
            .await
            .unwrap()
            .managed
            .unwrap();
        assert_eq!((active.web.port, active.secure_web.port), (http, http));
        state.service.lock().await.disconnect().await;
        assert!(api::enable_system_proxy(name.into(), state).await.is_err());
        state
            .service
            .lock()
            .await
            .set_mode(NetworkMode::Capture)
            .unwrap();
        assert!(api::enable_system_proxy(name.into(), state).await.is_err());
        assert_eq!(log.lock().unwrap().writes, 1);
        backend.shutdown().await.unwrap();
        assert_eq!(log.lock().unwrap().writes, 2);
        assert_eq!(log.lock().unwrap().state, original_state());
        assert!(!journal.exists());
        api::disable_system_proxy(state).await.unwrap();
        assert_eq!(log.lock().unwrap().writes, 2);
    }

    #[test]
    fn selected_service_diagnostics_and_connect_share_one_port() {
        let dir = tempfile::tempdir().unwrap();
        let (mut manager, log) = scenario(dir.path().join("journal"), Fault::None);
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let endpoint = AppliedProxyEndpoint {
            host: "127.0.0.1".into(),
            http_port: port,
        };
        let status = manager.status_for(Some(&endpoint)).unwrap();
        assert_eq!(
            status.diagnostics.selected_service.as_deref(),
            Some("Wi-Fi")
        );
        assert!(!status.diagnostics.external_conflict && !status.diagnostics.competing_proxy);
        let other = manager
            .status_for_service(Some("Ethernet"), Some(&endpoint))
            .unwrap();
        assert!(other.diagnostics.external_conflict && other.diagnostics.competing_proxy);
        assert!(
            manager
                .status_for_service(Some("missing"), Some(&endpoint))
                .is_err()
        );
        assert!(manager.enable("Wi-Fi", "127.0.0.1", 0).is_err());
        assert_eq!(log.lock().unwrap().writes, 0);
        let state = manager
            .enable("Wi-Fi", "127.0.0.1", port)
            .unwrap()
            .managed
            .unwrap();
        assert_eq!((state.web.port, state.secure_web.port), (port, port));
        assert!(
            manager
                .status_for_service(Some("Ethernet"), Some(&endpoint))
                .unwrap()
                .managed
                .is_none()
        );
        manager.restore().unwrap();
        assert_eq!(log.lock().unwrap().state, original_state());
    }
    #[test]
    fn conflict_before_or_during_prepare_blocks_all_writes() {
        let dir = tempfile::tempdir().unwrap();
        for fault in [Fault::Race, Fault::None] {
            let path = dir.path().join("journal");
            let (mut manager, log) = scenario(path.clone(), fault);
            if fault == Fault::None {
                log.lock().unwrap().state.web.enabled = true;
            }
            assert!(manager.enable_validated(request()).is_err());
            assert_eq!(log.lock().unwrap().writes, 0);
            assert!(!path.exists());
        }
    }
    #[test]
    fn partial_apply_rolls_back_only_known_values_and_keeps_failed_recovery() {
        for fault in [Fault::Partial, Fault::Rollback, Fault::Foreign] {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("journal");
            let (mut manager, log) = scenario(path.clone(), fault);
            assert!(manager.enable_validated(request()).is_err());
            let r = log.lock().unwrap();
            assert_eq!(r.writes, if fault == Fault::Foreign { 1 } else { 2 });
            if fault == Fault::Partial {
                assert_eq!(r.state, original_state());
                assert!(!path.exists() && manager.recovery.is_none());
            } else {
                assert_eq!(recovery::load(&path).unwrap().original, original_state());
                assert!(manager.recovery.is_some());
                if fault == Fault::Foreign {
                    assert!(r.state.environment.pac_enabled);
                }
            }
        }
    }
    #[test]
    fn prepared_only_crash_clears_without_rewriting_and_legacy_active_proxy_restores() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("journal");
        let mut old = original_state();
        old.web.enabled = true;
        let mut applied = old.clone();
        applied.web.server = "127.0.0.1".into();
        let journal = RecoverySnapshot {
            original: old.clone(),
            applied: applied.clone(),
            environment_known: true,
        };
        for (current, writes) in [(old.clone(), 0), (applied, 1)] {
            recovery::persist(&path, &journal).unwrap();
            let (mut manager, log) = scenario(path.clone(), Fault::None);
            log.lock().unwrap().state = current;
            manager.recover_after_unclean_exit().unwrap();
            assert_eq!(log.lock().unwrap().writes, writes);
            assert_eq!(log.lock().unwrap().state, old);
            assert!(!path.exists());
        }
    }
}
