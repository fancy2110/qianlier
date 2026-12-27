use std::process::Command;

use tracing::warn;

use super::backend::SystemProxyBackend;
use super::model::{
    NetworkServiceProxyState, ProxyEndpointState, ProxyEnvironmentState, SystemProxyBackendKind,
};

pub(super) const DENIED_MESSAGE: &str = "macOS denied access to network settings; check application permissions or managed network policy";
pub(super) const FAILED_MESSAGE: &str =
    "networksetup failed; check macOS permissions or managed network policy";
pub(super) const SANDBOX_MESSAGE: &str = "System proxy changes are unavailable in the sandboxed App Store build; use the Developer ID build or configure the macOS network proxy manually";

pub trait CommandRunner: Send + Sync {
    fn run(&self, args: &[String]) -> anyhow::Result<String>;
}

pub struct NetworkSetupRunner;

impl CommandRunner for NetworkSetupRunner {
    fn run(&self, args: &[String]) -> anyhow::Result<String> {
        let output = match Command::new("/usr/sbin/networksetup").args(args).output() {
            Ok(output) => output,
            Err(error) => {
                warn!(
                    target: "qianlier_system_proxy",
                    args = ?args,
                    %error,
                    "system_proxy.networksetup_failed"
                );
                anyhow::bail!(FAILED_MESSAGE);
            }
        };
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        match interpret_output(output.status.success(), &stdout, &stderr) {
            Ok(stdout) => Ok(stdout),
            Err(message) => {
                if message == DENIED_MESSAGE {
                    warn!(
                        target: "qianlier_system_proxy",
                        args = ?args,
                        exit = ?output.status.code(),
                        %stdout,
                        %stderr,
                        "system_proxy.networksetup_denied"
                    );
                } else {
                    warn!(
                        target: "qianlier_system_proxy",
                        args = ?args,
                        exit = ?output.status.code(),
                        %stdout,
                        %stderr,
                        "system_proxy.networksetup_failed"
                    );
                }
                Err(anyhow::anyhow!(message))
            }
        }
    }
}

fn interpret_output(success: bool, stdout: &str, stderr: &str) -> Result<String, &'static str> {
    let combined = format!("{stdout}\n{stderr}");
    // networksetup reports its own failures on stdout, including authorization
    // denials. Treat either stream and the exit status as authoritative.
    if [
        "AuthorizationCreate() failed",
        "SCPreferencesCreateWithAuthorization() failed",
        "Command requires admin privileges",
        "You must be root",
    ]
    .iter()
    .any(|marker| combined.contains(marker))
    {
        return Err(DENIED_MESSAGE);
    }
    if !success || combined.contains("** Error:") {
        return Err(FAILED_MESSAGE);
    }
    Ok(stdout.to_string())
}

pub struct NetworkSetupBackend {
    runner: Box<dyn CommandRunner>,
    sandboxed: bool,
}

impl NetworkSetupBackend {
    pub fn new() -> Self {
        Self {
            runner: Box::new(NetworkSetupRunner),
            sandboxed: running_in_app_sandbox(),
        }
    }

    #[cfg(test)]
    pub(super) fn with_runner(runner: Box<dyn CommandRunner>, sandboxed: bool) -> Self {
        Self { runner, sandboxed }
    }

    fn ensure_writable(&self) -> anyhow::Result<()> {
        anyhow::ensure!(!self.sandboxed, SANDBOX_MESSAGE);
        Ok(())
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
        self.ensure_writable()?;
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
        self.ensure_writable()?;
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

fn running_in_app_sandbox() -> bool {
    std::env::var_os("APP_SANDBOX_CONTAINER_ID").is_some()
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
            .or_else(|| trimmed.strip_prefix("Auto Proxy Discovery:"))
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
        assert!(parse_enabled("Auto Proxy Discovery: On\n"));
        assert!(!parse_enabled("Auto Proxy Discovery: Off\n"));
        assert!(
            ProxyEnvironmentState {
                auto_discovery_enabled: true,
                ..ProxyEnvironmentState::clean()
            }
            .has_competing_proxy()
        );
        assert_eq!(
            parse_bypass_domains("Exceptions List:\n*.local\n127.0.0.1\n"),
            vec!["*.local".to_string(), "127.0.0.1".to_string()]
        );
    }

    #[test]
    fn parses_empty_bypass_list() {
        assert!(parse_bypass_domains("There aren't any bypass domains set.\n").is_empty());
    }

    #[test]
    fn interprets_stdout_errors_and_authorization_denials() {
        assert_eq!(
            interpret_output(true, "Enabled: Yes\nServer: 127.0.0.1\n", "").unwrap(),
            "Enabled: Yes\nServer: 127.0.0.1\n"
        );
        assert_eq!(
            interpret_output(false, "** Error: The parameters were not valid.\n", "").unwrap_err(),
            FAILED_MESSAGE
        );
        assert_eq!(
            interpret_output(false, "Command requires admin privileges.\n", "").unwrap_err(),
            DENIED_MESSAGE
        );
        assert_eq!(
            interpret_output(true, "AuthorizationCreate() failed: -60008\n", "").unwrap_err(),
            DENIED_MESSAGE
        );
        assert_eq!(
            interpret_output(
                false,
                "",
                "SCPreferencesCreateWithAuthorization() failed: denied\n"
            )
            .unwrap_err(),
            DENIED_MESSAGE
        );
        assert_eq!(
            interpret_output(false, "", "networksetup: operation failed\n").unwrap_err(),
            FAILED_MESSAGE
        );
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
        let backend = NetworkSetupBackend::with_runner(
            Box::new(RecordingRunner {
                calls: Arc::clone(&calls),
            }),
            false,
        );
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

    #[test]
    fn sandboxed_backend_refuses_writes_before_calling_networksetup() {
        let calls = Arc::new(std::sync::Mutex::new(Vec::new()));
        let backend = NetworkSetupBackend::with_runner(
            Box::new(RecordingRunner {
                calls: Arc::clone(&calls),
            }),
            true,
        );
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
            environment: ProxyEnvironmentState::clean(),
        };

        let error = backend.apply_state(&state).expect_err("sandbox must deny");

        assert!(error.to_string().contains("sandboxed App Store build"));
        assert!(calls.lock().unwrap().is_empty());
    }

    struct MockState {
        web: ProxyEndpointState,
        secure_web: ProxyEndpointState,
        socks: ProxyEndpointState,
        pac_enabled: bool,
        auto_discovery: bool,
        bypass: Vec<String>,
        calls: Vec<Vec<String>>,
    }

    impl MockState {
        fn owner_machine() -> Self {
            Self {
                web: ProxyEndpointState {
                    enabled: false,
                    server: "127.0.0.1".to_string(),
                    port: 18099,
                    authenticated: false,
                },
                secure_web: ProxyEndpointState {
                    enabled: false,
                    server: "127.0.0.1".to_string(),
                    port: 18443,
                    authenticated: false,
                },
                socks: ProxyEndpointState {
                    enabled: false,
                    server: String::new(),
                    port: 0,
                    authenticated: false,
                },
                pac_enabled: false,
                auto_discovery: false,
                bypass: vec!["*.local".to_string(), "169.254/16".to_string()],
                calls: Vec::new(),
            }
        }
    }

    struct MockNetworkSetup {
        state: Arc<std::sync::Mutex<MockState>>,
    }

    fn endpoint_output(state: &ProxyEndpointState) -> String {
        format!(
            "Enabled: {}\nServer: {}\nPort: {}\nAuthenticated Proxy Enabled: {}\n",
            if state.enabled { "Yes" } else { "No" },
            state.server,
            state.port,
            if state.authenticated { "1" } else { "0" }
        )
    }

    impl CommandRunner for MockNetworkSetup {
        fn run(&self, args: &[String]) -> anyhow::Result<String> {
            let mut state = self
                .state
                .lock()
                .map_err(|error| anyhow::anyhow!(error.to_string()))?;
            state.calls.push(args.to_vec());
            let service = args.get(1).map(String::as_str).unwrap_or_default();
            match args.first().map(String::as_str) {
                Some("-listallnetworkservices") => Ok(
                    "An asterisk (*) denotes that a network service is disabled.\nWi-Fi\n".into(),
                ),
                Some("-getwebproxy") => Ok(endpoint_output(&state.web)),
                Some("-getsecurewebproxy") => Ok(endpoint_output(&state.secure_web)),
                Some("-getsocksfirewallproxy") => Ok(endpoint_output(&state.socks)),
                Some("-getautoproxyurl") => Ok(format!(
                    "URL: (null)\nEnabled: {}\n",
                    if state.pac_enabled { "Yes" } else { "No" }
                )),
                Some("-getproxyautodiscovery") => Ok(format!(
                    "Auto Proxy Discovery: {}\n",
                    if state.auto_discovery { "On" } else { "Off" }
                )),
                Some("-getproxybypassdomains") => Ok(if state.bypass.is_empty() {
                    "There aren't any bypass domains set.\n".into()
                } else {
                    format!("{}\n", state.bypass.join("\n"))
                }),
                Some("-setwebproxy") | Some("-setsecurewebproxy") => {
                    let target = if args[0] == "-setwebproxy" {
                        &mut state.web
                    } else {
                        &mut state.secure_web
                    };
                    target.enabled = true;
                    target.server = args.get(2).cloned().unwrap_or_default();
                    target.port = args.get(3).and_then(|port| port.parse().ok()).unwrap_or(0);
                    target.authenticated = args.get(4).is_some_and(|value| value == "on");
                    Ok(String::new())
                }
                Some("-setwebproxystate") | Some("-setsecurewebproxystate") => {
                    let target = if args[0] == "-setwebproxystate" {
                        &mut state.web
                    } else {
                        &mut state.secure_web
                    };
                    target.enabled = args.get(2).is_some_and(|value| value == "on");
                    Ok(String::new())
                }
                Some("-setproxybypassdomains") => {
                    state.bypass = if args.get(2).is_some_and(|value| value == "Empty") {
                        Vec::new()
                    } else {
                        args[2..].to_vec()
                    };
                    Ok(String::new())
                }
                other => {
                    anyhow::bail!("unsupported mock networksetup call: {other:?} for {service}")
                }
            }
        }
    }

    #[test]
    fn mock_networksetup_enables_and_restores_residual_slots_and_bypass() {
        let state = Arc::new(std::sync::Mutex::new(MockState::owner_machine()));
        let backend = NetworkSetupBackend::with_runner(
            Box::new(MockNetworkSetup {
                state: Arc::clone(&state),
            }),
            false,
        );
        let original = backend.query_service("Wi-Fi").expect("query original");
        assert_eq!(
            (original.web.port, original.secure_web.port),
            (18099, 18443)
        );
        assert!(!original.environment.auto_discovery_enabled);
        let applied = NetworkServiceProxyState {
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
            environment: original.environment.with_managed_bypass(),
        };

        backend
            .apply_checked(&original, &applied)
            .expect("enable against mock networksetup");
        assert_eq!(
            backend.query_service("Wi-Fi").expect("query enabled state"),
            applied
        );
        backend
            .apply_checked(&applied, &original)
            .expect("restore against mock networksetup");
        assert_eq!(
            backend
                .query_service("Wi-Fi")
                .expect("query restored state"),
            original
        );

        let calls: Vec<String> = state
            .lock()
            .unwrap()
            .calls
            .iter()
            .map(|args| args.join(" "))
            .collect();
        assert!(calls.contains(&"-setwebproxy Wi-Fi 127.0.0.1 8080 off".to_string()));
        assert!(calls.contains(&"-setsecurewebproxy Wi-Fi 127.0.0.1 8080 off".to_string()));
        assert!(calls.contains(
            &"-setproxybypassdomains Wi-Fi *.local 169.254/16 127.0.0.1 localhost ::1".to_string()
        ));
        assert!(calls.contains(&"-setwebproxy Wi-Fi 127.0.0.1 18099 off".to_string()));
        assert!(calls.contains(&"-setwebproxystate Wi-Fi off".to_string()));
        assert!(calls.contains(&"-setsecurewebproxy Wi-Fi 127.0.0.1 18443 off".to_string()));
        assert!(calls.contains(&"-setsecurewebproxystate Wi-Fi off".to_string()));
    }

    #[test]
    fn mock_networksetup_auto_discovery_on_is_a_competing_proxy() {
        let mut state = MockState::owner_machine();
        state.auto_discovery = true;
        let state = Arc::new(std::sync::Mutex::new(state));
        let backend = NetworkSetupBackend::with_runner(Box::new(MockNetworkSetup { state }), false);

        let service = backend.query_service("Wi-Fi").expect("query service");

        assert!(service.environment.auto_discovery_enabled);
        assert!(service.environment.has_competing_proxy());
    }
}
