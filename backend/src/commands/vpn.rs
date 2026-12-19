use crate::state::AppState;
use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
pub struct VpnMetrics {
    pub upload_speed: f64,   // MB/s
    pub download_speed: f64, // MB/s
    pub active_connections: u32,
    pub total_data: f64, // GB
}

#[derive(Debug, Clone, Serialize)]
pub struct VpnInterface {
    pub name: String,
    pub protocol: String,
    pub status: String,
    pub endpoint: String,
    pub encryption: String,
    pub handshake: String,
    pub transfer: String,
    pub warning: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct VpnConnection {
    pub source: String,
    pub destination: String,
    pub protocol: String,
    pub transferred: String,
    pub tunnel: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DnsEntry {
    pub domain: String,
    pub resolved: String,
    pub via: String,
    pub leaked: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct VpnStatus {
    pub interfaces: Vec<VpnInterface>,
    pub connections: Vec<VpnConnection>,
    pub dns: Vec<DnsEntry>,
    pub metrics: VpnMetrics,
}

pub async fn start_vpn(_state: &AppState) -> Result<(), String> {
    Err("VPN is a read-only system tunnel monitor; packet capture is not implemented".to_string())
}

pub async fn stop_vpn(_state: &AppState) -> Result<(), String> {
    Err("VPN monitor has no capture service to stop".to_string())
}

pub async fn get_vpn_status(_state: &AppState) -> Result<VpnStatus, String> {
    if !cfg!(target_os = "macos") {
        return Err("System tunnel diagnostics require macOS".into());
    }
    scan(execute).await
}

const IFCONFIG: &str = "/sbin/ifconfig";
const SCUTIL: &str = "/usr/sbin/scutil";

async fn execute(path: &str, args: &[&str]) -> Result<String, String> {
    let command = tokio::process::Command::new(path)
        .args(args)
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(std::time::Duration::from_secs(4), command)
        .await
        .map_err(|_| format!("{path} timed out"))?
        .map_err(|e| format!("{path}: {e}"))?;
    // Avoid surfacing arbitrary command output, including account or endpoint details.
    if !output.status.success() {
        return Err(format!("{path}: {}", output.status));
    }
    String::from_utf8(output.stdout).map_err(|_| format!("{path}: invalid text"))
}

async fn scan(
    run: impl AsyncFn(&str, &[&str]) -> Result<String, String>,
) -> Result<VpnStatus, String> {
    let mut interfaces = Vec::new();
    let list = run(IFCONFIG, &["-l"]).await?;
    for iface in list.split_whitespace().filter(|name| {
        name.strip_prefix("utun")
            .is_some_and(|suffix| !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit()))
    }) {
        let detail = run(IFCONFIG, &[iface]).await?;
        if detail
            .lines()
            .any(|line| matches!(line.split_whitespace().next(), Some("inet" | "inet6")))
        {
            interfaces.push(interface(iface, false));
        }
    }
    let services = run(SCUTIL, &["--nc", "list"]).await?;
    for line in services.lines() {
        let Some(rest) = line
            .trim_start()
            .trim_start_matches('*')
            .trim_start()
            .strip_prefix("(Connected)")
        else {
            continue;
        };
        let name = rest
            .split('"')
            .nth(1)
            .filter(|name| !name.is_empty())
            .or_else(|| rest.split_whitespace().next())
            .unwrap_or("VPN");
        interfaces.push(interface(name, true));
    }
    Ok(VpnStatus {
        interfaces,
        connections: vec![],
        dns: vec![],
        metrics: VpnMetrics {
            upload_speed: 0.,
            download_speed: 0.,
            active_connections: 0,
            total_data: 0.,
        },
    })
}

fn interface(name: &str, service: bool) -> VpnInterface {
    VpnInterface {
        name: name.into(),
        protocol: if service {
            "System VPN"
        } else {
            "System Tunnel"
        }
        .into(),
        status: if service { "Connected" } else { "Detected" }.into(),
        endpoint: if service { "system" } else { "local interface" }.into(),
        encryption: "Managed by macOS".into(),
        handshake: "—".into(),
        transfer: "—".into(),
        warning: None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn empty_is_distinct_from_scan_failure() {
        let ok = scan(async |_, _| Ok(String::new())).await.unwrap();
        assert!(ok.interfaces.is_empty());
        for failure in ["-l", "utun0", "--nc"] {
            let result = scan(async |_, args| {
                if args[0] == failure {
                    return Err("permission denied".into());
                }
                Ok("lo0 utun0".into())
            })
            .await;
            assert_eq!(result.unwrap_err(), "permission denied");
        }
    }

    #[tokio::test]
    async fn read_only_scan_reports_detected_interfaces_and_connected_services() {
        let status = scan(async |path, args| {
            Ok(match (path, args) {
                (IFCONFIG, ["-l"]) => "lo0 utun0 utun1 utun2",
                (IFCONFIG, ["utun0"]) => "  inet 192.0.2.5",
                (IFCONFIG, ["utun1"]) => "  inet6 fe80::1",
                (IFCONFIG, ["utun2"]) => "  flags",
                (SCUTIL, ["--nc", "list"]) => {
                    "* (Connected) ID VPN \"Lab VPN\"\n* (Disconnected) Other"
                }
                _ => panic!("unexpected system command"),
            }
            .into())
        })
        .await
        .unwrap();
        assert_eq!(
            status
                .interfaces
                .iter()
                .map(|i| i.name.as_str())
                .collect::<Vec<_>>(),
            ["utun0", "utun1", "Lab VPN"]
        );
        assert!(status.connections.is_empty() && status.dns.is_empty());
    }
}
