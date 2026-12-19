use std::process::Command;

use tracing::debug;

use super::backend::SystemProxyBackend;
use super::model::{
    NetworkServiceProxyState, ProxyEndpointState, ProxyEnvironmentState, SystemProxyBackendKind,
};

pub trait CommandRunner: Send + Sync {
    fn run(&self, args: &[String]) -> anyhow::Result<String>;
}

pub struct NetworkSetupRunner;

impl CommandRunner for NetworkSetupRunner {
    fn run(&self, args: &[String]) -> anyhow::Result<String> {
        let output = Command::new("/usr/sbin/networksetup").args(args).output()?;
        if !output.status.success() {
            let error = String::from_utf8_lossy(&output.stderr).trim().to_string();
            debug!(
                target: "qianlier_system_proxy",
                args = ?args,
                exit = ?output.status.code(),
                stderr = %error,
                "system_proxy.networksetup_failed"
            );
            anyhow::bail!(if error.is_empty() {
                "networksetup failed; check macOS permissions or managed network policy".to_string()
            } else {
                error
            });
        }
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        if stdout.contains("AuthorizationCreate() failed") || stdout.contains("You must be root") {
            debug!(
                target: "qianlier_system_proxy",
                args = ?args,
                "system_proxy.networksetup_denied"
            );
            anyhow::bail!(
                "macOS denied access to network settings; check application permissions or managed network policy"
            );
        }
        Ok(stdout)
    }
}

pub struct NetworkSetupBackend {
    runner: Box<dyn CommandRunner>,
}

impl NetworkSetupBackend {
    pub fn new() -> Self {
        Self {
            runner: Box::new(NetworkSetupRunner),
        }
    }

    fn query_endpoint(&self, operation: &str, service: &str) -> anyhow::Result<ProxyEndpointState> {
        let output = self
            .runner
            .run(&[operation.to_string(), service.to_string()])?;
        Ok(parse_endpoint(&output))
    }

    fn query_environment(&self, service: &str) -> anyhow::Result<ProxyEnvironmentState> {
        let socks = parse_endpoint(
            &self
                .runner
                .run(&["-getsocksfirewallproxy".to_string(), service.to_string()])?,
        );
        let pac_output = self
            .runner
            .run(&["-getautoproxyurl".to_string(), service.to_string()])?;
        let auto_discovery_output = self
            .runner
            .run(&["-getproxyautodiscovery".to_string(), service.to_string()])?;
        let bypass_output = self
            .runner
            .run(&["-getproxybypassdomains".to_string(), service.to_string()])?;

        Ok(ProxyEnvironmentState {
            socks_enabled: socks.enabled,
            pac_enabled: parse_enabled(&pac_output),
            auto_discovery_enabled: parse_enabled(&auto_discovery_output),
            bypass_domains: parse_bypass_domains(&bypass_output),
        })
    }

    fn apply_endpoint(
        &self,
        kind: &str,
        service: &str,
        state: &ProxyEndpointState,
        verify: bool,
    ) -> anyhow::Result<()> {
        if !state.server.is_empty() && state.port > 0 {
            self.runner.run(&[
                format!("-set{kind}proxy"),
                service.to_string(),
                state.server.clone(),
                state.port.to_string(),
                "off".to_string(),
            ])?;
            // Setting an address can also enable the slot. Avoid toggling it
            // twice or toggling a different address installed in between.
            if verify {
                let current = self.query_endpoint(&format!("-get{kind}proxy"), service)?;
                anyhow::ensure!(
                    current.server == state.server
                        && current.port == state.port
                        && !current.authenticated,
                    "System proxy address changed during write"
                );
                if current.enabled == state.enabled {
                    return Ok(());
                }
            }
        }
        self.runner.run(&[
            format!("-set{kind}proxystate"),
            service.to_string(),
            if state.enabled { "on" } else { "off" }.to_string(),
        ])?;
        Ok(())
    }

    fn apply_bypass(&self, service: &str, domains: &[String]) -> anyhow::Result<()> {
        let mut args = vec!["-setproxybypassdomains".to_string(), service.to_string()];
        if domains.is_empty() {
            // networksetup treats "Empty" as the literal empty list.
            args.push("Empty".to_string());
        } else {
            args.extend(domains.iter().cloned());
        }
        self.runner.run(&args)?;
        Ok(())
    }
}

impl SystemProxyBackend for NetworkSetupBackend {
    fn kind(&self) -> SystemProxyBackendKind {
        SystemProxyBackendKind::NetworkSetup
    }

    #[cfg(target_os = "macos")]
    fn primary_service(&self) -> Option<String> {
        super::system_configuration_macos::SystemConfigurationBackend::primary_service()
    }

    fn list_services(&self) -> anyhow::Result<Vec<String>> {
        let output = self.runner.run(&["-listallnetworkservices".to_string()])?;
        Ok(parse_services(&output))
    }

    fn query_service(&self, service: &str) -> anyhow::Result<NetworkServiceProxyState> {
        Ok(NetworkServiceProxyState {
            service: service.to_string(),
            web: self.query_endpoint("-getwebproxy", service)?,
            secure_web: self.query_endpoint("-getsecurewebproxy", service)?,
            environment: self.query_environment(service)?,
        })
    }

    fn apply_state(&self, state: &NetworkServiceProxyState) -> anyhow::Result<()> {
        self.apply_endpoint("web", &state.service, &state.web, false)?;
        self.apply_endpoint("secureweb", &state.service, &state.secure_web, false)?;
        self.apply_bypass(&state.service, &state.environment.bypass_domains)?;
        Ok(())
    }

    fn apply_checked(
        &self,
        expected: &NetworkServiceProxyState,
        state: &NetworkServiceProxyState,
    ) -> anyhow::Result<()> {
        let service = &state.service;
        for (kind, before, after) in [
            ("web", &expected.web, &state.web),
            ("secureweb", &expected.secure_web, &state.secure_web),
        ] {
            if before == after {
                continue;
            }
            anyhow::ensure!(
                self.query_endpoint(&format!("-get{kind}proxy"), service)? == *before,
                "System proxy changed outside Qianlier"
            );
            self.apply_endpoint(kind, service, after, true)?;
        }
        if state.environment.bypass_domains != expected.environment.bypass_domains {
            anyhow::ensure!(
                self.query_environment(service)? == expected.environment,
                "System proxy environment changed outside Qianlier"
            );
            self.apply_bypass(service, &state.environment.bypass_domains)?;
        }
        Ok(())
    }
}

pub fn parse_services(output: &str) -> Vec<String> {
    output
        .lines()
        .map(str::trim)
        .filter(|line| {
            !line.is_empty() && !line.starts_with("An asterisk") && !line.starts_with('*')
        })
        .map(str::to_string)
        .collect()
}

pub fn parse_endpoint(output: &str) -> ProxyEndpointState {
    let value = |label: &str| {
        output
            .lines()
            .find_map(|line| line.trim().strip_prefix(label))
            .map(str::trim)
    };
    let enabled = value("Enabled:").is_some_and(parse_bool);
    let server = value("Server:").unwrap_or_default().to_string();
    let port = value("Port:")
        .and_then(|value| value.parse::<u16>().ok())
        .unwrap_or(0);
    let authenticated = value("Authenticated Proxy Enabled:").is_some_and(parse_bool);
    ProxyEndpointState {
        enabled,
        server,
        port,
        authenticated,
    }
}

fn parse_enabled(output: &str) -> bool {
    output.lines().find_map(|line| {
        let trimmed = line.trim();
        trimmed
            .strip_prefix("Enabled:")
            .or_else(|| trimmed.strip_prefix("Proxy Auto Discovery:"))
            .map(str::trim)
            .map(parse_bool)
    }) == Some(true)
}

fn parse_bool(value: &str) -> bool {
    matches!(
        value.trim().to_ascii_lowercase().as_str(),
        "yes" | "on" | "1" | "enabled"
    )
}

fn parse_bypass_domains(output: &str) -> Vec<String> {
    output
        .lines()
        .map(str::trim)
        .filter(|line| {
            !line.is_empty()
                && !line.eq_ignore_ascii_case("There aren't any bypass domains set.")
                && !line.starts_with("There aren't any bypass domains set on ")
                && !line.ends_with(':')
        })
        .map(str::to_string)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    #[test]
    fn parses_networksetup_proxy_output() {
        let state = parse_endpoint(
            "Enabled: Yes\nServer: 127.0.0.1\nPort: 8080\nAuthenticated Proxy Enabled: 0\n",
        );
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
        assert_eq!(
            parse_services(
                "An asterisk (*) denotes that a network service is disabled.\nWi-Fi\n*Thunderbolt Bridge\nUSB LAN\n"
            ),
            vec!["Wi-Fi", "USB LAN"]
        );
    }

    #[test]
    fn parses_competing_proxy_environment() {
        assert!(parse_endpoint("Enabled: Yes\nServer: socks\nPort: 1080\n").enabled);
        assert!(parse_enabled(
            "URL: http://proxy.local/proxy.pac\nEnabled: Yes\n"
        ));
        assert!(parse_enabled("Proxy Auto Discovery: On\n"));
        assert_eq!(
            parse_bypass_domains("Exceptions List:\n*.local\n127.0.0.1\n"),
            vec!["*.local".to_string(), "127.0.0.1".to_string()]
        );
    }

    #[test]
    fn parses_empty_bypass_list() {
        assert!(parse_bypass_domains("There aren't any bypass domains set.\n").is_empty());
    }

    struct RecordingRunner {
        calls: Arc<std::sync::Mutex<Vec<Vec<String>>>>,
    }

    impl CommandRunner for RecordingRunner {
        fn run(&self, args: &[String]) -> anyhow::Result<String> {
            self.calls.lock().unwrap().push(args.to_vec());
            Ok(String::new())
        }
    }

    #[test]
    fn apply_state_writes_web_secure_and_bypass_in_order() {
        let calls = Arc::new(std::sync::Mutex::new(Vec::new()));
        let backend = NetworkSetupBackend {
            runner: Box::new(RecordingRunner {
                calls: Arc::clone(&calls),
            }),
        };
        let state = NetworkServiceProxyState {
            service: "Wi-Fi".to_string(),
            web: ProxyEndpointState {
                enabled: true,
                server: "127.0.0.1".to_string(),
                port: 8080,
                authenticated: false,
            },
            secure_web: ProxyEndpointState {
                enabled: true,
                server: "127.0.0.1".to_string(),
                port: 8080,
                authenticated: false,
            },
            environment: ProxyEnvironmentState {
                socks_enabled: false,
                pac_enabled: false,
                auto_discovery_enabled: false,
                bypass_domains: vec![
                    "127.0.0.1".to_string(),
                    "localhost".to_string(),
                    "*.local".to_string(),
                ],
            },
        };

        backend.apply_state(&state).expect("apply_state");

        let joined: Vec<String> = calls
            .lock()
            .unwrap()
            .iter()
            .map(|args| args.join(" "))
            .collect();
        assert_eq!(
            joined,
            vec![
                "-setwebproxy Wi-Fi 127.0.0.1 8080 off".to_string(),
                "-setwebproxystate Wi-Fi on".to_string(),
                "-setsecurewebproxy Wi-Fi 127.0.0.1 8080 off".to_string(),
                "-setsecurewebproxystate Wi-Fi on".to_string(),
                "-setproxybypassdomains Wi-Fi 127.0.0.1 localhost *.local".to_string(),
            ]
        );
    }
}
