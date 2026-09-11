use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::time::Duration;

use crate::settings::DaoSettings;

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
            DaoSettings::config_dir().join(RECOVERY_FILE),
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
            self.restore()?;
        }
        Ok(())
    }

    pub fn status(&self) -> anyhow::Result<SystemProxyStatus> {
        let services = self.backend.list_services()?;
        let managed = self
            .recovery
            .as_ref()
            .map(|snapshot| self.backend.query_service(&snapshot.applied.service))
            .transpose()?;
        let selected_service = managed
            .as_ref()
            .map(|state| state.service.clone())
            .or_else(|| services.first().cloned());
        let competing_proxy = managed
            .as_ref()
            .is_some_and(|state| state.environment.has_competing_proxy());
        Ok(SystemProxyStatus {
            services,
            managed,
            diagnostics: SystemProxyDiagnostics {
                backend: self.backend.kind(),
                native_read_available: self.native_read_available,
                selected_service,
                competing_proxy,
                endpoint_ready: true,
            },
        })
    }

    pub fn enable(
        &mut self,
        service: &str,
        host: &str,
        http_port: u16,
        https_port: u16,
    ) -> anyhow::Result<SystemProxyStatus> {
        let request = EnableSystemProxyRequest {
            service: service.to_string(),
            endpoint: AppliedProxyEndpoint {
                host: host.to_string(),
                http_port,
                https_port,
            },
        };
        self.validate_local_endpoint(&request.endpoint)?;
        self.enable_validated(request)
    }

    /// Best-effort automatic enable used when the proxy starts and the user has
    /// opted in. Picks the preferred network service (Wi-Fi first, then the
    /// first enabled one) and is a no-op when already managing or off macOS.
    pub fn auto_enable(
        &mut self,
        host: &str,
        http_port: u16,
        https_port: u16,
    ) -> anyhow::Result<Option<String>> {
        if self.recovery.is_some() {
            return Ok(None);
        }
        if !cfg!(target_os = "macos") {
            return Ok(None);
        }
        let services = self.backend.list_services()?;
        let Some(service) = preferred_service(&services) else {
            return Ok(None);
        };
        let status = self.enable(&service, host, http_port, https_port)?;
        Ok(status.managed.map(|managed| managed.service))
    }

    pub fn restore(&mut self) -> anyhow::Result<()> {
        let Some(snapshot) = self.recovery.clone() else {
            return Ok(());
        };
        let current = self.backend.query_service(&snapshot.applied.service)?;
        if !matches_applied_snapshot(&current, &snapshot) {
            anyhow::bail!(
                "System proxy changed outside Qianlier; refusing to overwrite the newer configuration"
            );
        }
        self.backend.apply_state(&snapshot.original)?;
        recovery::clear(&self.recovery_path)?;
        self.recovery = None;
        Ok(())
    }

    fn enable_validated(
        &mut self,
        request: EnableSystemProxyRequest,
    ) -> anyhow::Result<SystemProxyStatus> {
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
            secure_web: ProxyEndpointState {
                enabled: true,
                server: request.endpoint.host,
                port: request.endpoint.https_port,
                authenticated: false,
            },
            // Merge loopback bypass now so the persisted snapshot matches what
            // the backend actually writes; otherwise restore's consistency
            // check would reject the externally-visible state.
            environment: original.environment.with_managed_bypass(),
        };
        self.backend.apply_state(&applied).inspect_err(|_| {
            let _ = self.backend.apply_state(&original);
        })?;
        let snapshot = RecoverySnapshot {
            original,
            applied,
            environment_known: true,
        };
        if let Err(error) = recovery::persist(&self.recovery_path, &snapshot) {
            let _ = self.backend.apply_state(&snapshot.original);
            return Err(error);
        }
        self.recovery = Some(snapshot);
        self.status()
    }

    fn validate_local_endpoint(&self, endpoint: &AppliedProxyEndpoint) -> anyhow::Result<()> {
        check_port_ready(&endpoint.host, endpoint.http_port)?;
        check_port_ready(&endpoint.host, endpoint.https_port)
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

/// Choose the network service Qianlier should manage automatically: prefer
/// Wi-Fi/Ethernet by name, otherwise fall back to the first enabled service.
fn preferred_service(services: &[String]) -> Option<String> {
    const PREFERRED: &[&str] = &["Wi-Fi", "Wi Fi", "WLAN", "Ethernet"];
    for wanted in PREFERRED {
        if let Some(found) = services
            .iter()
            .find(|service| service.eq_ignore_ascii_case(wanted))
        {
            return Some(found.clone());
        }
    }
    services.first().cloned()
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
                    https_port: 8443,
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
                    https_port: 8443,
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
                    https_port: 8443,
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
    fn prefers_wifi_then_ethernet_then_first() {
        assert_eq!(
            preferred_service(&["Thunderbolt Bridge".to_string(), "Wi-Fi".to_string()]),
            Some("Wi-Fi".to_string())
        );
        assert_eq!(
            preferred_service(&["Ethernet".to_string(), "USB LAN".to_string()]),
            Some("Ethernet".to_string())
        );
        assert_eq!(
            preferred_service(&["USB LAN".to_string()]),
            Some("USB LAN".to_string())
        );
        assert_eq!(preferred_service(&[]), None);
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
                    https_port: 8443,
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
