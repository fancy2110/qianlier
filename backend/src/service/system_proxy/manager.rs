use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

use tracing::{debug, info, warn};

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
}

impl SystemProxyManager {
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
            recovery,
        }
    }

    pub fn recover_after_unclean_exit(&mut self) -> anyhow::Result<()> {
        if self.recovery.is_some() {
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
        let services = self.backend.list_services()?;
        let managed = endpoint
            .as_ref()
            .zip(services.iter().next())
            .and_then(|(endpoint, _)| {
                services.iter().find_map(|service| {
                    self.backend
                        .query_service(service)
                        .inspect_err(|error| {
                            debug!(
                                target: "qianlier_system_proxy",
                                %service,
                                %error,
                                "system_proxy.status_query_failed"
                            );
                        })
                        .ok()
                        .filter(|state| service_points_to_endpoint(state, endpoint))
                })
            });
        let recovery_stale = self.recovery.is_some() && managed.is_none();
        let selected_service = managed
            .as_ref()
            .map(|state| state.service.clone())
            .or_else(|| {
                self.recovery
                    .as_ref()
                    .map(|snapshot| snapshot.applied.service.clone())
            })
            .or_else(|| services.first().cloned());

        let mut queried_services: Vec<NetworkServiceProxyState> = Vec::new();
        if endpoint.is_some() || self.recovery.is_some() {
            queried_services = services
                .iter()
                .map(|service| self.backend.query_service(service))
                .collect::<anyhow::Result<Vec<_>>>()?;
        }
        let competing_proxy = queried_services
            .iter()
            .any(|state| state.environment.has_competing_proxy());
        let external_conflict = endpoint.as_ref().is_some_and(|endpoint| {
            queried_services
                .iter()
                .any(|state| has_external_endpoint(state, endpoint))
        });
        let endpoint_ready = endpoint.map(is_endpoint_ready).unwrap_or(false);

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
        let Some(snapshot) = self.recovery.clone() else {
            return Ok(());
        };
        info!(
            target: "qianlier_system_proxy",
            service = %snapshot.applied.service,
            "system_proxy.restore.start"
        );
        let current = self.backend.query_service(&snapshot.applied.service)?;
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
        self.backend.apply_state(&snapshot.original)?;
        recovery::clear(&self.recovery_path)?;
        self.recovery = None;
        info!(
            target: "qianlier_system_proxy",
            service = %snapshot.applied.service,
            "system_proxy.restore.complete"
        );
        Ok(())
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
                "This network service already has PAC or SOCKS proxy enabled; disable it manually before Qianlier manages HTTP/HTTPS proxy"
            );
        }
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
        self.backend.apply_state(&applied).inspect_err(|error| {
            warn!(
                target: "qianlier_system_proxy",
                service = %applied.service,
                %error,
                "system_proxy.apply_failed_rolling_back"
            );
            if let Err(rollback_error) = self.backend.apply_state(&original) {
                warn!(
                    target: "qianlier_system_proxy",
                    service = %applied.service,
                    %rollback_error,
                    "system_proxy.rollback_failed"
                );
            }
        })?;
        let snapshot = RecoverySnapshot {
            original,
            applied,
            environment_known: true,
        };
        if let Err(error) = recovery::persist(&self.recovery_path, &snapshot) {
            warn!(
                target: "qianlier_system_proxy",
                path = %self.recovery_path.display(),
                %error,
                "system_proxy.persist_failed_rolling_back"
            );
            if let Err(rollback_error) = self.backend.apply_state(&snapshot.original) {
                warn!(
                    target: "qianlier_system_proxy",
                    service = %snapshot.applied.service,
                    %rollback_error,
                    "system_proxy.rollback_failed"
                );
            }
            return Err(error);
        }
        self.recovery = Some(snapshot);
        self.status_for(Some(&managed_endpoint))
    }

    fn validate_local_endpoint(&self, endpoint: &AppliedProxyEndpoint) -> anyhow::Result<()> {
        // Both the Web and Secure Web slots bind to the single plaintext proxy
        // listener, so only that port must be reachable.
        check_port_ready(&endpoint.host, endpoint.http_port)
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

fn service_points_to_endpoint(
    state: &NetworkServiceProxyState,
    endpoint: &AppliedProxyEndpoint,
) -> bool {
    endpoint_state_matches(&state.web, &endpoint.host, endpoint.http_port)
        && endpoint_state_matches(&state.secure_web, &endpoint.host, endpoint.http_port)
}

fn endpoint_state_matches(state: &ProxyEndpointState, host: &str, port: u16) -> bool {
    state.enabled && state.server == host && state.port == port
}

fn has_external_endpoint(
    state: &NetworkServiceProxyState,
    endpoint: &AppliedProxyEndpoint,
) -> bool {
    is_external_endpoint(&state.web, endpoint) || is_external_endpoint(&state.secure_web, endpoint)
}

fn is_external_endpoint(
    state: &ProxyEndpointState,
    managed_endpoint: &AppliedProxyEndpoint,
) -> bool {
    if !state.enabled {
        return false;
    }
    // Both managed slots use the single plaintext proxy port.
    let points_to_managed =
        state.server == managed_endpoint.host && state.port == managed_endpoint.http_port;
    !points_to_managed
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
                enabled: true,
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
        let mut original = original_state();
        original.environment.pac_enabled = true;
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
            .expect_err("PAC should be preserved instead of replaced");

        assert!(error.to_string().contains("PAC or SOCKS"));
        let _ = std::fs::remove_file(path);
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
        let state = Arc::new(Mutex::new(original_state()));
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
}
