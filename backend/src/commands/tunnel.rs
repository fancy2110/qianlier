use serde::{Deserialize, Serialize};
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tracing::{debug, info, warn};
use tunnel_core::types::DeviceId;
use tunnel_gateway::SessionManager;
pub use tunnel_gateway::session_manager::RegistryError;

/// Best-effort primary LAN IPv4 address for this machine.
///
/// Opening a UDP socket and `connect`ing to a remote address does not send any
/// traffic; it only makes the OS pick the local interface that would route to
/// it, which we read back. Returns `None` when no suitable interface exists
/// (offline, loopback-only, unusual routing). No new dependency is required.
pub fn detect_lan_ipv4() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("8.8.8.8:80").ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(v4) if !v4.is_loopback() && !v4.is_link_local() => Some(v4),
        _ => None,
    }
}

/// Addresses other devices on the local network can reach. Loopback, link-local,
/// unspecified, multicast, broadcast, and virtual/tunnel interfaces are excluded.
fn usable_lan_ipv4(ip: Ipv4Addr) -> bool {
    !ip.is_loopback()
        && !ip.is_link_local()
        && !ip.is_unspecified()
        && !ip.is_multicast()
        && !ip.is_broadcast()
}

/// Interface prefixes that are virtual, point-to-point, or tunnel-backed and
/// therefore not reachable from other devices on the LAN.
const VIRTUAL_INTERFACE_PREFIXES: &[&str] = &[
    "lo",
    "utun",
    "ipsec",
    "ppp",
    "gif",
    "stf",
    "awdl",
    "llw",
    "nan",
    "ap",
    "anpi",
    "bridge",
    "vmnet",
    "vmenet",
    "vnic",
    "tun",
    "tap",
    "wg",
    "zt",
    "tailscale",
    "feth",
    "pktap",
];

fn is_virtual_interface(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    VIRTUAL_INTERFACE_PREFIXES
        .iter()
        .any(|prefix| lower.starts_with(prefix))
}

fn interface_rank(name: &str) -> u8 {
    let lower = name.to_ascii_lowercase();
    if lower == "en0" {
        0
    } else if lower == "en1" {
        1
    } else if lower.starts_with("en")
        || lower.starts_with("eth")
        || lower.starts_with("wl")
        || lower.starts_with("wlp")
        || lower.starts_with("enp")
    {
        2
    } else {
        3
    }
}

struct Interface {
    excluded: bool,
    rank: u8,
    addresses: Vec<Ipv4Addr>,
}

fn parse_interface_header(line: &str) -> Option<Interface> {
    let tokens: Vec<&str> = line.split_whitespace().collect();
    let mut name = *tokens.first()?;
    // Linux `ifconfig` prefixes an index: `2: eth0: <...>`.
    if name.ends_with(':')
        && name
            .trim_end_matches(':')
            .chars()
            .all(|c| c.is_ascii_digit())
    {
        name = *tokens.get(1)?;
    }
    let name = name.trim_end_matches(':');
    if name.is_empty() {
        return None;
    }
    let flags = line
        .split_once('<')
        .and_then(|(_, rest)| rest.split_once('>'))
        .map(|(flags, _)| flags)
        .unwrap_or("");
    let excluded = flags
        .split(',')
        .any(|flag| matches!(flag, "LOOPBACK" | "POINTOPOINT"))
        || is_virtual_interface(name);
    Some(Interface {
        excluded,
        rank: interface_rank(name),
        addresses: Vec::new(),
    })
}

fn parse_inet_line(line: &str) -> Option<Ipv4Addr> {
    let mut tokens = line.trim_start().split_whitespace();
    if tokens.next()? != "inet" {
        return None;
    }
    let address = tokens.next()?;
    let address = address.strip_prefix("addr:").unwrap_or(address);
    // macOS point-to-point lines read `inet 10.0.0.1 --> 10.0.0.2`.
    if tokens.next() == Some("-->") {
        return None;
    }
    address.parse::<Ipv4Addr>().ok()
}

/// Parse `ifconfig` output into LAN IPv4 addresses reachable by other devices.
///
/// Real interfaces are ranked before others (`en0`, `en1`, then other
/// Ethernet/Wi-Fi names). When `primary` is among the usable addresses it is
/// promoted to the front; a primary that only exists on a tunnel interface is
/// never added.
pub(crate) fn lan_ipv4s_from_ifconfig(output: &str, primary: Option<Ipv4Addr>) -> Vec<Ipv4Addr> {
    let mut interfaces: Vec<Interface> = Vec::new();
    let mut current: Option<Interface> = None;
    for line in output.lines() {
        if line.starts_with(char::is_whitespace) {
            if let Some(interface) = current.as_mut()
                && !interface.excluded
                && let Some(ip) = parse_inet_line(line)
            {
                interface.addresses.push(ip);
            }
            continue;
        }
        if let Some(done) = current.take() {
            interfaces.push(done);
        }
        current = parse_interface_header(line);
    }
    if let Some(done) = current {
        interfaces.push(done);
    }
    interfaces.sort_by_key(|interface| interface.rank);
    let mut addresses: Vec<Ipv4Addr> = Vec::new();
    for interface in interfaces {
        for ip in interface.addresses {
            if usable_lan_ipv4(ip) && !addresses.contains(&ip) {
                addresses.push(ip);
            }
        }
    }
    if let Some(primary) = primary
        && let Some(index) = addresses.iter().position(|ip| *ip == primary)
    {
        addresses.remove(index);
        addresses.insert(0, primary);
    }
    addresses
}

const LAN_CACHE_TTL: Duration = Duration::from_secs(5);
static LAN_CACHE: Mutex<Option<(Instant, Vec<Ipv4Addr>)>> = Mutex::new(None);

fn cached_lan_ipv4s(now: Instant) -> Option<Vec<Ipv4Addr>> {
    let cache = LAN_CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    cache
        .as_ref()
        .filter(|(at, _)| {
            now.checked_duration_since(*at)
                .is_some_and(|age| age < LAN_CACHE_TTL)
        })
        .map(|(_, ips)| ips.clone())
}

async fn run_ifconfig() -> Option<String> {
    for path in ["/sbin/ifconfig", "ifconfig"] {
        let command = tokio::process::Command::new(path)
            .kill_on_drop(true)
            .output();
        let Ok(Ok(output)) = tokio::time::timeout(Duration::from_secs(4), command).await else {
            continue;
        };
        if !output.status.success() {
            continue;
        }
        let Ok(text) = String::from_utf8(output.stdout) else {
            continue;
        };
        if !text.trim().is_empty() {
            return Some(text);
        }
    }
    None
}

/// All LAN IPv4 addresses other devices can use to reach this machine, best
/// candidate first. Cached briefly because the Devices view refreshes every
/// second; falls back to the UDP route probe when `ifconfig` is unavailable.
pub async fn detect_lan_ipv4s() -> Vec<Ipv4Addr> {
    let now = Instant::now();
    if let Some(cached) = cached_lan_ipv4s(now) {
        return cached;
    }
    let primary = detect_lan_ipv4();
    let mut addresses = match run_ifconfig().await {
        Some(output) => lan_ipv4s_from_ifconfig(&output, primary),
        None => Vec::new(),
    };
    if addresses.is_empty()
        && let Some(primary) = primary.filter(|ip| usable_lan_ipv4(*ip))
    {
        addresses.push(primary);
    }
    let mut cache = LAN_CACHE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    *cache = Some((now, addresses.clone()));
    addresses
}

use crate::service::tunnel::{BindPolicy, TunnelGatewayState, TunnelService};

// ---------------------------------------------------------------------------
// DTOs
// ---------------------------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TunnelDeviceDto {
    #[serde(skip)]
    pub paired_at: String,
    #[serde(skip)]
    pub session_count: usize,
    pub device_id: String,
    pub device_name: String,
    pub connected: bool,
    // IPC serializes integers as JSON numbers (safe for byte/stream counts
    // well below 2^53); match the handwritten mirror's `number` type.
    pub bytes_received: u64,
    pub bytes_sent: u64,
    pub active_streams: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TunnelGatewayStatusDto {
    #[serde(skip)]
    pub unsaved_devices: bool,
    pub state: String,
    pub host: String,
    pub port: u16,
    pub devices: Vec<TunnelDeviceDto>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingSessionDto {
    /// Native views use the precise deadline for countdown and scoped cancellation.
    #[serde(skip)]
    pub expires_at: std::time::Instant,
    pub code: String,
    pub expires_in_secs: u64,
    pub device_name: Option<String>,
}

#[derive(Deserialize)]
pub struct StartTunnelGatewayInput {
    pub host: String,
    pub port: u16,
}

#[derive(Deserialize)]
pub struct ConfirmPairingInput {
    pub code: String,
    #[serde(rename = "deviceId")]
    pub device_id: String,
    #[serde(rename = "deviceName")]
    pub device_name: String,
    #[serde(rename = "publicKeyHex")]
    pub public_key_hex: Option<String>,
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn build_status_dto(service: &TunnelService, sessions: &SessionManager) -> TunnelGatewayStatusDto {
    let mut status = bound_gateway_status(service, sessions);
    status.host = display_host(status.host);
    status
}

/// Native views need the actual bind policy, independently of LAN discovery.
pub fn bound_gateway_status(
    service: &TunnelService,
    sessions: &SessionManager,
) -> TunnelGatewayStatusDto {
    let state = service.state();
    let active = sessions.active_sessions();
    let pairings = sessions.active_pairings();
    let display_state = match state {
        TunnelGatewayState::Listening
        | TunnelGatewayState::Pairing
        | TunnelGatewayState::Connected
            if !active.is_empty() =>
        {
            TunnelGatewayState::Connected
        }
        TunnelGatewayState::Listening | TunnelGatewayState::Pairing if !pairings.is_empty() => {
            TunnelGatewayState::Pairing
        }
        _ => state,
    };
    let bind_policy = service.bind_policy();
    let devices = sessions
        .authorized_devices()
        .into_iter()
        .map(|device| {
            let sessions = active
                .iter()
                .filter(|s| s.device_id == device.device_id.0)
                .collect::<Vec<_>>();
            let connected = !sessions.is_empty();
            let (bytes_received, bytes_sent, active_streams) =
                sessions
                    .iter()
                    .fold((0u64, 0u64, 0u64), |(recv, sent, streams), s| {
                        (
                            recv.saturating_add(s.bytes_recv),
                            sent.saturating_add(s.bytes_sent),
                            streams.saturating_add(s.active_streams),
                        )
                    });
            TunnelDeviceDto {
                paired_at: device.paired_at_rfc3339(),
                session_count: sessions.len(),
                device_id: device.device_id.0,
                device_name: device.device_name,
                connected,
                bytes_received,
                bytes_sent,
                active_streams,
            }
        })
        .collect();

    TunnelGatewayStatusDto {
        unsaved_devices: sessions.has_unsaved_devices(),
        state: display_state.as_str().to_string(),
        host: bind_policy.host,
        port: bind_policy.port,
        devices,
        error: (state == TunnelGatewayState::Failed)
            .then(|| "Gateway encountered an error".to_string()),
    }
}

fn display_host(host: String) -> String {
    if host != "0.0.0.0" {
        return host;
    }

    std::net::UdpSocket::bind("0.0.0.0:0")
        .and_then(|socket| {
            socket.connect("1.1.1.1:80")?;
            socket.local_addr()
        })
        .map(|address| address.ip().to_string())
        .unwrap_or_else(|_| "127.0.0.1".to_string())
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

pub async fn get_tunnel_gateway_status(
    service: &TunnelService,
    sessions: &SessionManager,
) -> Result<TunnelGatewayStatusDto, String> {
    debug!(target: "qianlier_tunnel", "ipc.tunnel_gateway.status");
    Ok(build_status_dto(service, sessions))
}

pub async fn get_local_lan_ip() -> Option<String> {
    debug!(target: "qianlier_tunnel", "ipc.local_lan_ip");
    detect_lan_ipv4s()
        .await
        .into_iter()
        .next()
        .map(|ip| ip.to_string())
}

/// Live regular-proxy listeners from the active launch snapshot. The HTTPS
/// port is a separate listener that the system proxy does not select.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RegularProxyEndpoint {
    pub http_port: u16,
    pub https_port: u16,
}

pub async fn regular_proxy_endpoint(
    state: &crate::state::AppState,
) -> Option<RegularProxyEndpoint> {
    let (http_port, https_port) = state.service.lock().await.running_proxy_ports()?;
    Some(RegularProxyEndpoint {
        http_port,
        https_port,
    })
}

pub async fn start_tunnel_gateway(
    input: StartTunnelGatewayInput,
    service: &TunnelService,
    sessions: &SessionManager,
) -> Result<TunnelGatewayStatusDto, String> {
    info!(
        target: "qianlier_tunnel",
        host = %input.host,
        port = input.port,
        "ipc.tunnel_gateway.start"
    );
    let bind_policy = BindPolicy {
        host: input.host.trim().to_string(),
        port: input.port,
    };
    service.start_with_policy(bind_policy).await.map_err(|e| {
        warn!(target: "qianlier_ipc", command = "start_tunnel_gateway", error = %e, "ipc.command.failed");
        format!("Failed to start gateway: {}", e)
    })?;
    Ok(build_status_dto(service, sessions))
}

pub async fn stop_tunnel_gateway(
    service: &TunnelService,
    sessions: &SessionManager,
) -> Result<TunnelGatewayStatusDto, String> {
    info!(target: "qianlier_tunnel", "ipc.tunnel_gateway.stop");
    service.stop().await;
    Ok(build_status_dto(service, sessions))
}

pub async fn start_tunnel_pairing(
    service: &TunnelService,
    sessions: &SessionManager,
) -> Result<PairingSessionDto, String> {
    info!(target: "qianlier_tunnel", "ipc.tunnel_pairing.start");
    let session = service.begin_pairing(sessions)?;
    let elapsed = session
        .expires_at
        .checked_duration_since(std::time::Instant::now())
        .unwrap_or_default();
    info!(
        target: "qianlier_tunnel",
        expires_in_secs = elapsed.as_secs(),
        "ipc.tunnel_pairing.created"
    );
    Ok(PairingSessionDto {
        code: session.code,
        expires_at: session.expires_at,
        expires_in_secs: elapsed.as_secs(),
        device_name: session.device_name,
    })
}

pub async fn confirm_tunnel_pairing(
    input: ConfirmPairingInput,
    sessions: &SessionManager,
) -> Result<TunnelDeviceDto, String> {
    info!(
        target: "qianlier_tunnel",
        device_id = %input.device_id,
        device_name = %input.device_name,
        has_public_key = input.public_key_hex.as_ref().is_some_and(|value| !value.is_empty()),
        "ipc.tunnel_pairing.confirm"
    );
    let device_id = DeviceId(input.device_id.clone());
    let info = sessions
        .confirm_pairing(
            &input.code,
            device_id.clone(),
            input.device_name.clone(),
            input.public_key_hex.clone(),
        )
        .map_err(|e| {
            warn!(target: "qianlier_ipc", command = "confirm_tunnel_pairing", device_id = %input.device_id, error = %e, "ipc.command.failed");
            format!("Pairing failed: {}", e)
        })?;

    Ok(TunnelDeviceDto {
        paired_at: info.paired_at_rfc3339(),
        session_count: 0,
        device_id: info.device_id.0,
        device_name: info.device_name,
        connected: false,
        bytes_received: 0,
        bytes_sent: 0,
        active_streams: 0,
    })
}

pub async fn revoke_tunnel_device(
    device_id: String,
    sessions: &SessionManager,
) -> Result<(), String> {
    if device_id.trim().is_empty() {
        return Err("Device ID is required".into());
    }
    sessions
        .revoke_device(&DeviceId(device_id.trim().to_owned()))
        .map_err(|error| error.to_string())
}

/// A delayed confirmation must not revoke a newer pairing of the same device.
pub fn revoke_current_device(
    device_id: String,
    paired_at: Option<&str>,
    sessions: &SessionManager,
) -> Result<(), RegistryError> {
    if device_id.trim().is_empty() {
        return Err(RegistryError::Changed);
    }
    sessions.revoke_if_current(&DeviceId(device_id), paired_at)
}

/// Retrying a failed write must never revoke by ID a second time.
pub fn retry_device_save(sessions: &SessionManager) -> Result<(), RegistryError> {
    sessions.retry_device_save()
}

/// Native-only snapshot. A valid file says nothing about trust or a matching key.
#[derive(Clone, PartialEq, Eq)]
pub enum Certificate {
    Missing,
    Unavailable,
    Ready {
        pem: std::sync::Arc<[u8]>,
        url: Option<String>,
    },
}

pub async fn device_certificate(
    state: &crate::state::AppState,
    lan: Option<std::net::Ipv4Addr>,
) -> Certificate {
    #[cfg(feature = "test-support")]
    if let Some(context) = state.fixture_context() {
        return match context.device_certificate_source() {
            Some(pem) => Certificate::Ready { pem, url: None },
            None => Certificate::Missing,
        };
    }
    #[cfg(feature = "test-support")]
    if let Some(context) = state.fixture_context() {
        context.record_device_certificate_default_path_resolution();
    }
    use proxy::ca::{RootCa, read_public_cert};
    let port = state.service.lock().await.running_http_port();
    let path = RootCa::default_cert_path();
    #[cfg(feature = "test-support")]
    if let Some(context) = state.fixture_context() {
        context.record_device_certificate_real_io();
    }
    let pem = match read_public_cert(&path) {
        Ok(pem) => pem,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Certificate::Missing,
        Err(_) => return Certificate::Unavailable,
    };
    let url = lan
        .filter(|ip| usable_lan_ipv4(*ip))
        .zip(port)
        .map(|(ip, port)| format!("http://{ip}:{port}/cert"));
    Certificate::Ready {
        pem: pem.into(),
        url,
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ExportError {
    Blocked,
    Changed,
    Exists,
    Write,
}

/// Validate after path selection. Never truncate a pre-existing destination.
pub fn export_device_certificate(
    state: &crate::state::AppState,
    displayed: &[u8],
    path: &std::path::Path,
) -> Result<(), ExportError> {
    #[cfg(feature = "test-support")]
    if let Some(context) = state.fixture_context() {
        context.record_device_certificate_export_blocked();
        return Err(ExportError::Blocked);
    }
    use std::io::Write;
    #[cfg(feature = "test-support")]
    if let Some(context) = state.fixture_context() {
        context.record_certificate_export_path_resolution();
    }
    #[cfg(feature = "test-support")]
    if let Some(context) = state.fixture_context() {
        context.record_certificate_export_read();
    }
    let current = proxy::ca::read_public_cert(&proxy::ca::RootCa::default_cert_path())
        .map_err(|_| ExportError::Changed)?;
    if current != displayed {
        return Err(ExportError::Changed);
    }
    #[cfg(feature = "test-support")]
    if let Some(context) = state.fixture_context() {
        context.record_certificate_export_write();
    }
    let mut file = std::fs::File::create_new(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => ExportError::Exists,
        _ => ExportError::Write,
    })?;
    if file
        .write_all(&current)
        .and_then(|()| file.sync_all())
        .is_err()
    {
        if let Err(e) = std::fs::remove_file(path) {
            warn!(kind=?e.kind(),"Failed to clean incomplete public certificate export");
        }
        return Err(ExportError::Write);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::traffic::TrafficStore;
    use crate::service::{Service, system_proxy::SystemProxyManager};
    use crate::settings::{DaoSettings, NetworkMode};
    use crate::state::AppState;
    use tokio::sync::broadcast;

    const MACOS_IFCONFIG: &str = "\
lo0: flags=8049<UP,LOOPBACK,RUNNING,MULTICAST> mtu 16384
\tinet 127.0.0.1 netmask 0xff000000
\tinet6 ::1 prefixlen 128
en1: flags=8863<UP,BROADCAST,SMART,RUNNING,SIMPLEX,MULTICAST> mtu 1500
\tinet 192.168.3.209 netmask 0xffffff00 broadcast 192.168.3.255
en0: flags=8863<UP,BROADCAST,SMART,RUNNING,SIMPLEX,MULTICAST> mtu 1500
\tinet 10.0.0.5 netmask 0xffffff00 broadcast 10.0.0.255
\tinet 169.254.1.2 netmask 0xffff0000 broadcast 169.254.255.255
\tinet 10.0.0.5 netmask 0xffffff00 broadcast 10.0.0.255
utun8: flags=8051<UP,POINTOPOINT,RUNNING,MULTICAST> mtu 1380
\tinet 198.18.2.74 --> 198.18.2.74 netmask 0xfffff000
bridge0: flags=8863<UP,BROADCAST,SMART,RUNNING,SIMPLEX,MULTICAST> mtu 1500
\tinet 172.16.0.1 netmask 0xffffff00
awdl0: flags=8843<UP,BROADCAST,RUNNING,SIMPLEX,MULTICAST> mtu 1500
\tinet 192.168.3.55 netmask 0xffffff00
";

    #[test]
    fn ifconfig_keeps_only_usable_real_lan_addresses() {
        assert_eq!(
            lan_ipv4s_from_ifconfig(MACOS_IFCONFIG, None),
            vec![
                "10.0.0.5".parse::<Ipv4Addr>().unwrap(),
                "192.168.3.209".parse::<Ipv4Addr>().unwrap(),
            ]
        );
        // A UDP-probed primary on a real interface is promoted first.
        assert_eq!(
            lan_ipv4s_from_ifconfig(MACOS_IFCONFIG, Some("192.168.3.209".parse().unwrap())),
            vec![
                "192.168.3.209".parse::<Ipv4Addr>().unwrap(),
                "10.0.0.5".parse::<Ipv4Addr>().unwrap(),
            ]
        );
        // A primary that only lives on a VPN tunnel is never added or promoted.
        assert_eq!(
            lan_ipv4s_from_ifconfig(MACOS_IFCONFIG, Some("198.18.2.74".parse().unwrap())),
            vec![
                "10.0.0.5".parse::<Ipv4Addr>().unwrap(),
                "192.168.3.209".parse::<Ipv4Addr>().unwrap(),
            ]
        );
    }

    #[test]
    fn ifconfig_parses_linux_and_legacy_addr_syntax() {
        let output = "\
lo: <LOOPBACK,UP,LOWER_UP> mtu 65536
    inet 127.0.0.1 netmask 255.0.0.0
    inet6 ::1 prefixlen 128
2: eth0: <BROADCAST,MULTICAST,UP,LOWER_UP> mtu 1500
    inet addr:10.1.2.3 netmask 255.255.255.0 broadcast 10.1.2.255
3: wlan0: <BROADCAST,MULTICAST,UP,LOWER_UP> mtu 1500
    inet 192.168.50.7 netmask 255.255.255.0 broadcast 192.168.50.255
    inet 224.0.0.1 netmask 240.0.0.0
";
        assert_eq!(
            lan_ipv4s_from_ifconfig(output, None),
            vec![
                "10.1.2.3".parse::<Ipv4Addr>().unwrap(),
                "192.168.50.7".parse::<Ipv4Addr>().unwrap(),
            ]
        );
        assert!(lan_ipv4s_from_ifconfig("", Some("198.18.2.74".parse().unwrap())).is_empty());
    }

    #[tokio::test]
    async fn regular_proxy_endpoint_tracks_running_listeners() {
        let (tx, _keep) = broadcast::channel(8);
        let (status, _) = broadcast::channel(4);
        let service = Service::new(NetworkMode::Proxy, tx.clone(), status);
        let port = || {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.local_addr().unwrap().port()
        };
        let (http, https) = (port(), port());
        let settings = DaoSettings {
            http_port: Some(http),
            https_port: Some(https),
            ssl_proxying_enabled: false,
            storage_enabled: false,
            ..Default::default()
        };
        let state = AppState::new(
            TrafficStore::new_in(&std::env::temp_dir(), false, false),
            service,
            settings.clone(),
            tx,
            SystemProxyManager::new(),
        );
        assert_eq!(regular_proxy_endpoint(&state).await, None);
        state.service.lock().await.connect(&settings).await.unwrap();
        assert_eq!(
            regular_proxy_endpoint(&state).await,
            Some(RegularProxyEndpoint {
                http_port: http,
                https_port: https,
            })
        );
        state.service.lock().await.disconnect().await;
        assert_eq!(regular_proxy_endpoint(&state).await, None);
    }
}
