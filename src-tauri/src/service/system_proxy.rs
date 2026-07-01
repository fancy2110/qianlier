use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::process::Command;

use crate::settings::DaoSettings;

const RECOVERY_FILE: &str = "system_proxy_recovery.json";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProxyEndpointState {
    pub enabled: bool,
    pub server: String,
    pub port: u16,
    pub authenticated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkServiceProxyState {
    pub service: String,
    pub web: ProxyEndpointState,
    pub secure_web: ProxyEndpointState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SystemProxyStatus {
    pub services: Vec<String>,
    pub managed: Option<NetworkServiceProxyState>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct RecoverySnapshot {
    original: NetworkServiceProxyState,
    applied: NetworkServiceProxyState,
}

trait CommandRunner: Send + Sync {
    fn run(&self, args: &[String]) -> anyhow::Result<String>;
}

struct NetworkSetupRunner;

impl CommandRunner for NetworkSetupRunner {
    fn run(&self, args: &[String]) -> anyhow::Result<String> {
        let output = Command::new("/usr/sbin/networksetup").args(args).output()?;
        if !output.status.success() {
            let error = String::from_utf8_lossy(&output.stderr).trim().to_string();
            anyhow::bail!(if error.is_empty() {
                "networksetup failed; check macOS permissions or managed network policy".to_string()
            } else {
                error
            });
        }
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        if stdout.contains("AuthorizationCreate() failed") || stdout.contains("You must be root") {
            anyhow::bail!(
                "macOS denied access to network settings; check application permissions or managed network policy"
            );
        }
        Ok(stdout)
    }
}

pub struct SystemProxyManager {
    runner: Box<dyn CommandRunner>,
    recovery_path: PathBuf,
    recovery: Option<RecoverySnapshot>,
}

impl SystemProxyManager {
    pub fn new() -> Self {
        Self::with_runner(
            Box::new(NetworkSetupRunner),
            DaoSettings::config_dir().join(RECOVERY_FILE),
        )
    }

    fn with_runner(runner: Box<dyn CommandRunner>, recovery_path: PathBuf) -> Self {
        let recovery = std::fs::read_to_string(&recovery_path)
            .ok()
            .and_then(|json| serde_json::from_str(&json).ok());
        Self {
            runner,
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
        let services = self.list_services()?;
        let managed = self
            .recovery
            .as_ref()
            .map(|snapshot| self.query_service(&snapshot.applied.service))
            .transpose()?;
        Ok(SystemProxyStatus { services, managed })
    }

    pub fn enable(
        &mut self,
        service: &str,
        host: &str,
        http_port: u16,
        https_port: u16,
    ) -> anyhow::Result<SystemProxyStatus> {
        if self.recovery.is_some() {
            anyhow::bail!(
                "Restore the currently managed system proxy before selecting another service"
            );
        }
        if !self
            .list_services()?
            .iter()
            .any(|candidate| candidate == service)
        {
            anyhow::bail!("Network service is unavailable or disabled: {service}");
        }
        let original = self.query_service(service)?;
        if original.web.authenticated || original.secure_web.authenticated {
            anyhow::bail!(
                "Authenticated system proxies cannot be safely replaced because credentials are not readable"
            );
        }
        let applied = NetworkServiceProxyState {
            service: service.to_string(),
            web: ProxyEndpointState {
                enabled: true,
                server: host.to_string(),
                port: http_port,
                authenticated: false,
            },
            secure_web: ProxyEndpointState {
                enabled: true,
                server: host.to_string(),
                port: https_port,
                authenticated: false,
            },
        };
        self.apply_state(&applied).inspect_err(|_| {
            let _ = self.apply_state(&original);
        })?;
        let snapshot = RecoverySnapshot { original, applied };
        if let Err(error) = self.persist_recovery(&snapshot) {
            let _ = self.apply_state(&snapshot.original);
            return Err(error);
        }
        self.recovery = Some(snapshot);
        self.status()
    }

    pub fn restore(&mut self) -> anyhow::Result<()> {
        let Some(snapshot) = self.recovery.clone() else {
            return Ok(());
        };
        let current = self.query_service(&snapshot.applied.service)?;
        if current != snapshot.applied {
            anyhow::bail!(
                "System proxy changed outside Qianlier; refusing to overwrite the newer configuration"
            );
        }
        self.apply_state(&snapshot.original)?;
        match std::fs::remove_file(&self.recovery_path) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        self.recovery = None;
        Ok(())
    }

    fn list_services(&self) -> anyhow::Result<Vec<String>> {
        let output = self.runner.run(&["-listallnetworkservices".to_string()])?;
        Ok(output
            .lines()
            .map(str::trim)
            .filter(|line| {
                !line.is_empty() && !line.starts_with("An asterisk") && !line.starts_with('*')
            })
            .map(str::to_string)
            .collect())
    }

    fn query_service(&self, service: &str) -> anyhow::Result<NetworkServiceProxyState> {
        Ok(NetworkServiceProxyState {
            service: service.to_string(),
            web: self.query_endpoint("-getwebproxy", service)?,
            secure_web: self.query_endpoint("-getsecurewebproxy", service)?,
        })
    }

    fn query_endpoint(&self, operation: &str, service: &str) -> anyhow::Result<ProxyEndpointState> {
        let output = self
            .runner
            .run(&[operation.to_string(), service.to_string()])?;
        parse_endpoint(&output)
    }

    fn apply_state(&self, state: &NetworkServiceProxyState) -> anyhow::Result<()> {
        self.apply_endpoint("web", &state.service, &state.web)?;
        self.apply_endpoint("secureweb", &state.service, &state.secure_web)
    }

    fn apply_endpoint(
        &self,
        kind: &str,
        service: &str,
        state: &ProxyEndpointState,
    ) -> anyhow::Result<()> {
        if !state.server.is_empty() && state.port > 0 {
            self.runner.run(&[
                format!("-set{kind}proxy"),
                service.to_string(),
                state.server.clone(),
                state.port.to_string(),
                "off".to_string(),
            ])?;
        }
        self.runner.run(&[
            format!("-set{kind}proxystate"),
            service.to_string(),
            if state.enabled { "on" } else { "off" }.to_string(),
        ])?;
        Ok(())
    }

    fn persist_recovery(&self, snapshot: &RecoverySnapshot) -> anyhow::Result<()> {
        if let Some(parent) = self.recovery_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let temporary = self.recovery_path.with_extension("json.tmp");
        std::fs::write(&temporary, serde_json::to_vec_pretty(snapshot)?)?;
        std::fs::rename(temporary, &self.recovery_path)?;
        Ok(())
    }
}

fn parse_endpoint(output: &str) -> anyhow::Result<ProxyEndpointState> {
    let value = |label: &str| {
        output
            .lines()
            .find_map(|line| line.trim().strip_prefix(label))
            .map(str::trim)
    };
    let enabled = value("Enabled:").is_some_and(|value| value.eq_ignore_ascii_case("yes"));
    let server = value("Server:").unwrap_or_default().to_string();
    let port = value("Port:").unwrap_or("0").parse().unwrap_or(0);
    let authenticated = value("Authenticated Proxy Enabled:")
        .is_some_and(|value| value.eq_ignore_ascii_case("yes"));
    Ok(ProxyEndpointState {
        enabled,
        server,
        port,
        authenticated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn parses_networksetup_proxy_output() {
        let state = parse_endpoint(
            "Enabled: Yes\nServer: 127.0.0.1\nPort: 8080\nAuthenticated Proxy Enabled: 0\n",
        )
        .expect("parse");
        assert_eq!(
            state,
            ProxyEndpointState {
                enabled: true,
                server: "127.0.0.1".to_string(),
                port: 8080,
                authenticated: false
            }
        );
    }

    #[test]
    fn ignores_disabled_network_services() {
        struct ListRunner;
        impl CommandRunner for ListRunner {
            fn run(&self, _: &[String]) -> anyhow::Result<String> {
                Ok("An asterisk (*) denotes that a network service is disabled.\nWi-Fi\n*Thunderbolt Bridge\nUSB LAN\n".to_string())
            }
        }
        let manager =
            SystemProxyManager::with_runner(Box::new(ListRunner), PathBuf::from("unused"));
        assert_eq!(
            manager.list_services().expect("services"),
            vec!["Wi-Fi", "USB LAN"]
        );
    }

    #[derive(Clone)]
    struct FakeRunner {
        state: Arc<Mutex<NetworkServiceProxyState>>,
    }

    impl CommandRunner for FakeRunner {
        fn run(&self, args: &[String]) -> anyhow::Result<String> {
            let mut state = self
                .state
                .lock()
                .map_err(|error| anyhow::anyhow!(error.to_string()))?;
            match args.first().map(String::as_str) {
                Some("-listallnetworkservices") => Ok("Wi-Fi\n".to_string()),
                Some("-getwebproxy") => Ok(format_endpoint(&state.web)),
                Some("-getsecurewebproxy") => Ok(format_endpoint(&state.secure_web)),
                Some("-setwebproxy") => {
                    state.web.server = args[2].clone();
                    state.web.port = args[3].parse()?;
                    state.web.authenticated = false;
                    Ok(String::new())
                }
                Some("-setsecurewebproxy") => {
                    state.secure_web.server = args[2].clone();
                    state.secure_web.port = args[3].parse()?;
                    state.secure_web.authenticated = false;
                    Ok(String::new())
                }
                Some("-setwebproxystate") => {
                    state.web.enabled = args[2] == "on";
                    Ok(String::new())
                }
                Some("-setsecurewebproxystate") => {
                    state.secure_web.enabled = args[2] == "on";
                    Ok(String::new())
                }
                operation => anyhow::bail!("Unexpected operation: {operation:?}"),
            }
        }
    }

    fn format_endpoint(state: &ProxyEndpointState) -> String {
        format!(
            "Enabled: {}\nServer: {}\nPort: {}\nAuthenticated Proxy Enabled: {}\n",
            if state.enabled { "Yes" } else { "No" },
            state.server,
            state.port,
            if state.authenticated { "Yes" } else { "No" }
        )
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
        }
    }

    fn recovery_path(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("qianlier-{name}-{}.json", std::process::id()))
    }

    #[test]
    fn restores_the_original_proxy_instead_of_disabling_everything() {
        let state = Arc::new(Mutex::new(original_state()));
        let path = recovery_path("restore");
        let mut manager = SystemProxyManager::with_runner(
            Box::new(FakeRunner {
                state: state.clone(),
            }),
            path.clone(),
        );

        manager
            .enable("Wi-Fi", "127.0.0.1", 8080, 8443)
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
        let mut manager = SystemProxyManager::with_runner(
            Box::new(FakeRunner {
                state: state.clone(),
            }),
            path.clone(),
        );
        manager
            .enable("Wi-Fi", "127.0.0.1", 8080, 8443)
            .expect("enable");
        state.lock().expect("state").web.server = "managed.company".to_string();

        let error = manager.restore().expect_err("external change must win");

        assert!(error.to_string().contains("changed outside"));
        assert_eq!(state.lock().expect("state").web.server, "managed.company");
        let _ = std::fs::remove_file(path);
    }
}
