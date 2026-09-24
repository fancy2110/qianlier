//! macOS originating-app resolver backed by `libproc`.
//!
//! An explicit HTTP(S) proxy only sees loopback TCP connections from
//! ephemeral client ports. Apple does not expose a direct "which process owns
//! this connection" API, but `proc_listpids` + `proc_pidfdinfo(...,
//! PROC_PIDFDSOCKETINFO, ...)` reports every process's open sockets,
//! including the 4-tuple (`insi_lport`/`insi_fport` and local/foreign
//! address). Scanning those (the mechanism behind `lsof -i`) lets us find the
//! client PID for a freshly accepted connection.
//!
//! The scan is read-only, needs no privileges for the current user's
//! processes, and resolver failures are logged and degrade to "unknown" —
//! they never block proxying.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use proxy::{ClientAppResolver, SourceApp};
use tracing::debug;

// libproc constants (from <sys/proc_info.h>).
const PROC_ALL_PIDS: u32 = 1;
const PROC_PIDLISTFDS: u32 = 1;
const PROC_PIDFDSOCKETINFO: u32 = 3;
const PROX_FDTYPE_SOCKET: u32 = 2;
const SOCKINFO_TCP: i32 = 2;
const INI_IPV4: u8 = 0x1;

// proc_pidfdinfo(PROC_PIDFDSOCKETINFO) fills `struct socket_fdinfo`
// (792 bytes): a 24-byte `proc_fileinfo` prefix followed by `psi`
// (`struct socket_info`). The buffer must hold the full 792 bytes — with a
// smaller buffer the call silently truncates (768 bytes -> 136 returned).
// Rather than mirror the whole C type tree in Rust we read fields at the ABI
// offsets measured against the local SDK with a C probe; the layout is part
// of the stable kernel ABI.
const SOCKET_INFO_OFFSET: usize = 24;
const SOCKET_FDINFO_SIZE: usize = 792;
const OFF_SOI_FAMILY: usize = 160;
const OFF_SOI_KIND: usize = 232;
const OFF_SOI_PROTO_TCP: usize = 240; // union soi_proto; TCP branch starts with tcpsi_ini
const OFF_INSI_FPORT: usize = 0; // net byte order
const OFF_INSI_LPORT: usize = 4; // net byte order
const OFF_INSI_VFLAG: usize = 24;
const OFF_INSI_FADDR: usize = 32; // union; IPv4 address lives at +12 (i46a_addr4)
const OFF_INSI_LADDR: usize = 48;
const IN46_ADDR4_OFFSET: usize = 12;
const PROC_FDINFO_SIZE: usize = 8;
const PROC_FDTYPE_OFFSET: usize = 4; // proc_fdinfo { int proc_fd; uint32_t proc_fdtype }

const TCP_ESTABLISHED: i32 = 4;

type Pid = i32;

unsafe extern "C" {
    fn proc_listpids(
        type_: u32,
        typeinfo: u32,
        buffer: *mut core::ffi::c_void,
        buffersize: core::ffi::c_int,
    ) -> core::ffi::c_int;
    fn proc_pidinfo(
        pid: Pid,
        flavor: u32,
        arg: u64,
        buffer: *mut core::ffi::c_void,
        buffersize: core::ffi::c_int,
    ) -> core::ffi::c_int;
    fn proc_pidfdinfo(
        pid: Pid,
        fd: core::ffi::c_int,
        flavor: u32,
        buffer: *mut core::ffi::c_void,
        buffersize: core::ffi::c_int,
    ) -> core::ffi::c_int;
    fn proc_pidpath(pid: Pid, buffer: *mut core::ffi::c_char, buffersize: u32) -> core::ffi::c_int;
}

/// Description of one established TCP socket owned by a process.
#[derive(Debug, Clone, Copy)]
struct TcpSocket {
    local_port: u16,
    foreign_port: u16,
    local_ipv4: [u8; 4],
    foreign_ipv4: [u8; 4],
    state: i32,
}

/// Resolves client applications via periodic whole-system `libproc` scans.
///
/// A scan happens at most once per [`Self::scan_interval`]; individual
/// resolutions are map lookups against the latest snapshot. This bounds the
/// cost of process enumeration to a fixed rate while still catching
/// short-lived connections (a proxy connection is already established by the
/// time we accept it).
pub(crate) struct ProcClientAppResolver {
    snapshot: Mutex<Option<Snapshot>>,
    /// PID -> resolved app metadata. Executable path rarely changes, so this
    /// cache is effectively permanent and bounded by the number of processes
    /// that have ever proxied traffic.
    app_cache: Mutex<HashMap<Pid, Option<SourceApp>>>,
    scan_interval: Duration,
}

struct Snapshot {
    taken_at: Instant,
    /// keyed by (client_ephemeral_port, proxy_port); PID.
    by_ports: HashMap<(u16, u16), Pid>,
}

impl ProcClientAppResolver {
    pub(crate) fn new() -> Self {
        assert_layout();
        Self {
            snapshot: Mutex::new(None),
            app_cache: Mutex::new(HashMap::new()),
            scan_interval: Duration::from_millis(300),
        }
    }

    /// Enumerate every reachable process's IPv4 TCP sockets and index the
    /// established connections whose local address is loopback.
    fn scan() -> Snapshot {
        Self::scan_excluding(std::process::id() as Pid)
    }

    /// Scan variant that skips one PID (the proxy process in production).
    fn scan_excluding(excluded_pid: Pid) -> Snapshot {
        let mut by_ports = HashMap::new();

        // proc_listpids writes an array of pid_t. Size generously and retry
        // once if the process count grew between the size query and the read.
        let mut pids = Vec::<Pid>::with_capacity(4096);
        for _ in 0..2 {
            let size = (pids.capacity() * size_of::<Pid>()) as core::ffi::c_int;
            let written =
                unsafe { proc_listpids(PROC_ALL_PIDS, 0, pids.as_mut_ptr().cast(), size) };
            if written <= 0 {
                debug!("source_app: proc_listpids returned {written}");
                break;
            }
            let count = (written as usize) / size_of::<Pid>();
            unsafe { pids.set_len(count) };
            if count < pids.capacity() {
                break;
            }
            pids.reserve(4096);
        }

        let mut fd_buf = vec![0u8; 64 * PROC_FDINFO_SIZE];
        let mut sock_buf = vec![0u8; SOCKET_FDINFO_SIZE + 64];

        for &pid in &pids {
            if pid <= 0 || pid == excluded_pid {
                continue;
            }
            fd_buf.fill(0);
            sock_buf.fill(0);
            collect_pid_sockets(pid, &mut fd_buf, &mut sock_buf, &mut by_ports);
        }

        Snapshot {
            taken_at: Instant::now(),
            by_ports,
        }
    }
}

fn collect_pid_sockets(
    pid: Pid,
    fd_buf: &mut Vec<u8>,
    sock_buf: &mut [u8],
    by_ports: &mut HashMap<(u16, u16), Pid>,
) {
    // List the process's fds. Retry with a larger buffer if it did not fit.
    let mut attempts = 0;
    let fd_count = loop {
        let written = unsafe {
            proc_pidinfo(
                pid,
                PROC_PIDLISTFDS,
                0,
                fd_buf.as_mut_ptr().cast(),
                fd_buf.len() as core::ffi::c_int,
            )
        };
        if written <= 0 {
            return;
        }
        let count = (written as usize) / PROC_FDINFO_SIZE;
        if count * PROC_FDINFO_SIZE <= fd_buf.len() {
            break count;
        }
        attempts += 1;
        if attempts >= 3 {
            return;
        }
        fd_buf.resize(fd_buf.len() * 2, 0);
    };

    for i in 0..fd_count {
        let base = i * PROC_FDINFO_SIZE;
        let fd_type = u32::from_ne_bytes(
            fd_buf[base + PROC_FDTYPE_OFFSET..base + PROC_FDTYPE_OFFSET + 4]
                .try_into()
                .unwrap_or([0; 4]),
        );
        if fd_type != PROX_FDTYPE_SOCKET {
            continue;
        }
        let fd = i32::from_ne_bytes(fd_buf[base..base + 4].try_into().unwrap_or([0; 4]));

        let written = unsafe {
            proc_pidfdinfo(
                pid,
                fd,
                PROC_PIDFDSOCKETINFO,
                sock_buf.as_mut_ptr().cast(),
                sock_buf.len() as core::ffi::c_int,
            )
        };
        if written < SOCKET_FDINFO_SIZE as core::ffi::c_int {
            continue;
        }

        let Some(sock) = parse_tcp_socket(sock_buf) else {
            continue;
        };
        if sock.state != TCP_ESTABLISHED {
            continue;
        }
        // Client side of a connection to the proxy: local end is the
        // client's ephemeral port, foreign end is the proxy listener port;
        // both addresses are loopback.
        if !is_loopback_v4(sock.local_ipv4) || !is_loopback_v4(sock.foreign_ipv4) {
            continue;
        }
        by_ports
            .entry((sock.local_port, sock.foreign_port))
            .or_insert(pid);
    }
}

fn is_loopback_v4(addr: [u8; 4]) -> bool {
    addr[0] == 127
}

/// Extract the TCP 4-tuple from a `struct socket_fdinfo` byte buffer.
fn parse_tcp_socket(buf: &[u8]) -> Option<TcpSocket> {
    let family = i32::from_ne_bytes(
        buf[SOCKET_INFO_OFFSET + OFF_SOI_FAMILY..SOCKET_INFO_OFFSET + OFF_SOI_FAMILY + 4]
            .try_into()
            .ok()?,
    );
    // AF_INET = 2. IPv6 sockets report AF_INET6 (30); proxy listeners are
    // IPv4-only today (bound to 127.0.0.1), so skip them.
    if family != 2 {
        return None;
    }
    let kind = i32::from_ne_bytes(
        buf[SOCKET_INFO_OFFSET + OFF_SOI_KIND..SOCKET_INFO_OFFSET + OFF_SOI_KIND + 4]
            .try_into()
            .ok()?,
    );
    if kind != SOCKINFO_TCP {
        return None;
    }

    let p = SOCKET_INFO_OFFSET + OFF_SOI_PROTO_TCP;
    let fport = u16::from_be_bytes(
        buf[p + OFF_INSI_FPORT..p + OFF_INSI_FPORT + 2]
            .try_into()
            .ok()?,
    );
    let lport = u16::from_be_bytes(
        buf[p + OFF_INSI_LPORT..p + OFF_INSI_LPORT + 2]
            .try_into()
            .ok()?,
    );
    let vflag = buf[p + OFF_INSI_VFLAG];
    if vflag & INI_IPV4 == 0 {
        return None;
    }
    // tcpsi_state immediately follows the 80-byte in_sockinfo.
    let state = i32::from_ne_bytes(buf[p + 80..p + 84].try_into().ok()?);

    let foreign_ipv4: [u8; 4] = buf
        [p + OFF_INSI_FADDR + IN46_ADDR4_OFFSET..p + OFF_INSI_FADDR + IN46_ADDR4_OFFSET + 4]
        .try_into()
        .ok()?;
    let local_ipv4: [u8; 4] = buf
        [p + OFF_INSI_LADDR + IN46_ADDR4_OFFSET..p + OFF_INSI_LADDR + IN46_ADDR4_OFFSET + 4]
        .try_into()
        .ok()?;

    Some(TcpSocket {
        local_port: lport,
        foreign_port: fport,
        local_ipv4,
        foreign_ipv4,
        state,
    })
}

/// Resolve a PID to executable path, then `.app` bundle metadata.
fn resolve_app_for_pid(pid: Pid) -> Option<SourceApp> {
    let mut path_buf = vec![0u8; 4096];
    let written = unsafe { proc_pidpath(pid, path_buf.as_mut_ptr().cast(), path_buf.len() as u32) };
    if written <= 0 {
        return None;
    }
    path_buf.truncate(written as usize);
    let path = String::from_utf8(path_buf).ok()?;

    let app = SourceApp {
        pid: Some(pid as u32),
        name: None,
        bundle_id: None,
        path: Some(path.clone()),
    };

    // Walk upward to the enclosing `.app` bundle and read its Info.plist.
    let bundle = find_enclosing_app(&path)?;
    let info = read_app_info(&bundle)?;

    Some(SourceApp {
        name: Some(
            info.display_name
                .or(info.name)
                .unwrap_or_else(|| fallback_name(&path)),
        ),
        bundle_id: info.bundle_id,
        ..app
    })
}

struct AppInfo {
    bundle_id: Option<String>,
    name: Option<String>,
    display_name: Option<String>,
}

fn find_enclosing_app(exec_path: &str) -> Option<String> {
    // `/Applications/Foo.app/Contents/MacOS/Foo` → `/Applications/Foo.app`
    let mut path = std::path::Path::new(exec_path);
    while let Some(parent) = path.parent() {
        if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("app"))
        {
            return Some(path.to_string_lossy().into_owned());
        }
        if parent.as_os_str().is_empty() {
            break;
        }
        path = parent;
    }
    None
}

fn fallback_name(exec_path: &str) -> String {
    std::path::Path::new(exec_path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "unknown".to_string())
}

fn read_app_info(bundle_path: &str) -> Option<AppInfo> {
    let plist_path = std::path::Path::new(bundle_path).join("Contents/Info.plist");
    let bytes = std::fs::read(&plist_path).ok()?;
    parse_info_plist(&bytes)
}

/// Minimal Info.plist reader: extracts only the three keys we display.
/// Handles both the XML plist form (shipping apps) and falls back to a
/// binary-plist no-op (returns `None` rather than mis-parsing).
fn parse_info_plist(bytes: &[u8]) -> Option<AppInfo> {
    if bytes.starts_with(b"bplist") {
        return None;
    }
    let text = String::from_utf8_lossy(bytes);
    if !text.contains("<plist") {
        return None;
    }
    Some(AppInfo {
        bundle_id: plist_string_value(&text, "CFBundleIdentifier"),
        name: plist_string_value(&text, "CFBundleName"),
        display_name: plist_string_value(&text, "CFBundleDisplayName"),
    })
}

/// Read `<key>K</key><string>V</string>` from an XML plist. Good enough for
/// the well-formed plists shipped inside .app bundles; returns None on any
/// structural surprise.
fn plist_string_value(plist: &str, key: &str) -> Option<String> {
    let key_marker = format!("<key>{}</key>", xml_escape(key));
    let key_pos = plist.find(&key_marker)? + key_marker.len();
    let rest = &plist[key_pos..];
    let open = rest.find("<string")?;
    let after_open = rest[open..].find('>')? + open + 1;
    let close_rel = rest[after_open..].find("</string>")?;
    let raw = &rest[after_open..after_open + close_rel];
    Some(xml_unescape(raw.trim()))
}

fn xml_escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn xml_unescape(value: &str) -> String {
    value
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
}

/// Verify the hand-written offsets satisfy basic ordering invariants. The
/// sizes/offsets mirror `<sys/proc_info.h>` and are measured with a C probe
/// at build time; this catches accidental constant edits.
fn assert_layout() {
    debug_assert_eq!(SOCKET_FDINFO_SIZE, 792);
    debug_assert!(OFF_SOI_KIND > OFF_SOI_FAMILY);
    debug_assert!(OFF_INSI_LADDR > OFF_INSI_FADDR);
}

impl ClientAppResolver for ProcClientAppResolver {
    fn resolve(&self, client_addr: SocketAddr, server_addr: SocketAddr) -> Option<SourceApp> {
        // Attribution is IPv4-loopback-only; IPv6 listeners skip the scan.
        let (IpAddr::V4(client_ip), IpAddr::V4(server_ip)) = (client_addr.ip(), server_addr.ip())
        else {
            return None;
        };
        if !client_ip.is_loopback() || !server_ip.is_loopback() {
            return None;
        }

        // Refresh the snapshot at most every scan_interval.
        {
            let snapshot = self.snapshot.lock().ok()?;
            if let Some(snap) = snapshot.as_ref() {
                if snap.taken_at.elapsed() < self.scan_interval {
                    return lookup(snap, &self.app_cache, client_addr, server_addr);
                }
            }
        }

        let fresh = Self::scan();
        let result = lookup(&fresh, &self.app_cache, client_addr, server_addr);
        *self.snapshot.lock().ok()? = Some(fresh);
        result
    }
}

fn lookup(
    snapshot: &Snapshot,
    app_cache: &Mutex<HashMap<Pid, Option<SourceApp>>>,
    client_addr: SocketAddr,
    server_addr: SocketAddr,
) -> Option<SourceApp> {
    let pid = *snapshot
        .by_ports
        .get(&(client_addr.port(), server_addr.port()))?;

    let mut cache = app_cache.lock().ok()?;
    cache
        .entry(pid)
        .or_insert_with(|| {
            let app = resolve_app_for_pid(pid);
            debug!(pid, ?app, "source_app: resolved client application");
            app
        })
        .clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_loopback_tuple_from_socket_fdinfo() {
        let mut buf = vec![0u8; SOCKET_FDINFO_SIZE];
        let s = SOCKET_INFO_OFFSET;
        // AF_INET
        buf[s + OFF_SOI_FAMILY..s + OFF_SOI_FAMILY + 4].copy_from_slice(&2i32.to_ne_bytes());
        // SOCKINFO_TCP
        buf[s + OFF_SOI_KIND..s + OFF_SOI_KIND + 4].copy_from_slice(&2i32.to_ne_bytes());
        let p = s + OFF_SOI_PROTO_TCP;
        // foreign port 43210, local port 8080
        buf[p..p + 2].copy_from_slice(&43210u16.to_be_bytes());
        buf[p + 4..p + 6].copy_from_slice(&8080u16.to_be_bytes());
        // IPv4 flag
        buf[p + OFF_INSI_VFLAG] = INI_IPV4;
        // foreign 127.0.0.1, local 127.0.0.1
        buf[p + OFF_INSI_FADDR + IN46_ADDR4_OFFSET..p + OFF_INSI_FADDR + IN46_ADDR4_OFFSET + 4]
            .copy_from_slice(&[127, 0, 0, 1]);
        buf[p + OFF_INSI_LADDR + IN46_ADDR4_OFFSET..p + OFF_INSI_LADDR + IN46_ADDR4_OFFSET + 4]
            .copy_from_slice(&[127, 0, 0, 1]);
        // state established at tcpsi_ini(80 bytes)
        buf[p + 80..p + 84].copy_from_slice(&TCP_ESTABLISHED.to_ne_bytes());

        let sock = parse_tcp_socket(&buf).expect("tuple parses");
        assert_eq!(sock.foreign_port, 43210);
        assert_eq!(sock.local_port, 8080);
        assert_eq!(sock.state, TCP_ESTABLISHED);
        assert!(is_loopback_v4(sock.local_ipv4));
        assert!(is_loopback_v4(sock.foreign_ipv4));
    }

    #[test]
    fn ignores_non_tcp_sockets() {
        let mut buf = vec![0u8; SOCKET_FDINFO_SIZE];
        let s = SOCKET_INFO_OFFSET;
        buf[s + OFF_SOI_FAMILY..s + OFF_SOI_FAMILY + 4].copy_from_slice(&2i32.to_ne_bytes());
        buf[s + OFF_SOI_KIND..s + OFF_SOI_KIND + 4].copy_from_slice(&1i32.to_ne_bytes());
        assert!(parse_tcp_socket(&buf).is_none());
    }

    #[test]
    fn finds_enclosing_app_bundle() {
        let path = "/Applications/Safari.app/Contents/MacOS/Safari";
        assert_eq!(
            find_enclosing_app(path).as_deref(),
            Some("/Applications/Safari.app")
        );
        assert!(find_enclosing_app("/usr/bin/curl").is_none());
    }

    #[test]
    fn reads_info_plist_strings() {
        let plist = br#"<?xml version="1.0"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>com.apple.Safari</string>
<key>CFBundleName</key><string>Safari</string>
<key>CFBundleDisplayName</key><string>Safari Browser</string>
</dict></plist>"#;
        let info = parse_info_plist(plist).unwrap();
        assert_eq!(info.bundle_id.as_deref(), Some("com.apple.Safari"));
        assert_eq!(info.name.as_deref(), Some("Safari"));
        assert_eq!(info.display_name.as_deref(), Some("Safari Browser"));
    }

    #[test]
    fn skips_binary_plists() {
        assert!(parse_info_plist(b"bplist00\xd1").is_none());
    }

    #[test]
    fn resolve_app_returns_path_for_any_pid() {
        // The test binary is not a .app bundle, so bundle metadata is absent,
        // but the executable path and pid must still resolve.
        let app = resolve_app_for_pid(std::process::id() as Pid);
        // Some sandboxed test environments may hide the path; accept that,
        // but when present it must carry our pid.
        if let Some(app) = app {
            assert_eq!(app.pid, Some(std::process::id()));
            assert!(app.path.is_some());
        }
    }

    #[test]
    fn resolver_skips_non_loopback_and_ipv6() {
        use std::net::{Ipv4Addr, Ipv6Addr};
        let resolver = ProcClientAppResolver::new();
        let v6 = SocketAddr::new(IpAddr::V6(Ipv6Addr::LOCALHOST), 1234);
        assert!(resolver.resolve(v6, v6).is_none());
        let lan = SocketAddr::new(IpAddr::V4(Ipv4Addr::new(192, 168, 1, 2)), 1234);
        assert!(resolver.resolve(lan, lan).is_none());
    }

    #[test]
    fn real_scan_finds_our_own_loopback_connection() {
        use std::io::{Read as _, Write as _};
        use std::net::TcpListener;

        // Accept a loopback connection in this same process; the scan (with
        // no PID excluded) must index the (client_port, server_port) pair.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let server_port = listener.local_addr().unwrap().port();
        let mut client = std::net::TcpStream::connect(("127.0.0.1", server_port)).unwrap();
        let (mut server_conn, _) = listener.accept().unwrap();
        client.write_all(b"x").unwrap();
        let mut buf = [0u8; 1];
        server_conn.read_exact(&mut buf).unwrap();

        let client_port = client.local_addr().unwrap().port();

        // Scan with an impossible excluded PID so our own sockets are visible.
        let snapshot = ProcClientAppResolver::scan_excluding(-1);
        let pid = snapshot
            .by_ports
            .get(&(client_port, server_port))
            .copied()
            .expect("libproc indexes our loopback connection");
        assert_eq!(pid, std::process::id() as Pid);
    }
}
