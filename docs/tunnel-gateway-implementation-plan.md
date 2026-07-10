# Tunnel Gateway Implementation Plan

Status: active implementation plan.

This plan turns the remote debugging direction into executable engineering work. Qianlier is not building a consumer VPN product. The tunnel is an authorized client-to-desktop ingress path that brings device network connections into the desktop proxy and traffic inspector.

## Repository Scope

This document describes the active `src/` + `src-tauri/` Tauri workspace. The active frontend is Svelte 5 with Zustand vanilla stores and TypeScript IPC mirrors. `app/qianlier/` is not an implementation source for this plan.

## Product Boundary

Qianlier supports two client access modes:

1. Explicit proxy mode: the user configures the client to use the desktop HTTP/HTTPS proxy and installs the Qianlier debugging CA when HTTPS inspection is needed.
2. Tunnel mode: the client uses Android `VpnService` or iOS/macOS Network Extension to route selected or full-device traffic into the desktop gateway without manual proxy settings.

Service discovery and pairing are connection setup features. They must not be described as passive LAN sniffing. A client discovers a Qianlier desktop service, the user authorizes the pairing, and only that authorized client may send traffic into the gateway.

## Current State

### Implemented

- `crates/tunnel-core` defines shared tunnel types and stream framing.
- `crates/tunnel-gateway` contains `TunnelAcceptor`, `SessionManager`, `TransparentIngress`, `dns_proxy.rs`, and a reusable SOCKS5 parser in `socks5.rs`.
- `src-tauri/src/service/tunnel.rs` starts a desktop gateway on `0.0.0.0:9843` and relays generated tunnel records into the shared traffic event path.
- `src-tauri/src/commands/tunnel.rs` exposes gateway status and device revocation for the Devices surface.
- `crates/tauri-plugin-tunnel/android` contains an Android validation client that requests `VpnService` permission and emits tunnel stream frames.
- `crates/tunnel-gateway/src/bin/tunnel-validator.rs` provides a lightweight development listener that validates TCP, TLS, device claim, and stream-open framing without the Tauri UI.
- `crates/proxy/src/tunnel.rs` already implements explicit-proxy HTTPS CONNECT MITM and passthrough through `handle_connect_tunnel` and `handle_connect_passthrough`.
- `crates/proxy/src/record.rs` already supports tunneled records with `TrafficSource::Tunnel`, `TrafficRecord::new_tunneled`, `device_id`, `device_name`, `connection_id`, and `tunnel_type`.
- `crates/proxy/src/storage.rs` already persists `device_id`, `connection_id`, `tunnel_type`, and `traffic_source`.

### Gaps

- The desktop gateway starts unconditionally during app setup and is not controlled by a user-facing remote debugging state.
- Debug builds authorize a fixed `android-dev` device; production pairing is not implemented.
- `TransparentIngress` tracks FIN/RST state and connects upstream on `StreamOpen`, but `DATA` currently only logs and does not write to an upstream stream or return upstream bytes to the client.
- TCP, DNS, UDP, and proxy/MITM routing are not yet separated into testable transport components.
- HTTPS over tunnel mode does not yet feed into the existing proxy CONNECT/MITM machinery.
- Failure behavior is not explicit enough for client fail-open versus fail-closed policy.

## Target Runtime

```text
Svelte Devices surface
  -> device gateway store
  -> Tauri tunnel commands
  -> DeviceGatewayService
  -> TunnelAcceptor
  -> SessionManager
  -> TransparentIngress
  -> TcpRelay / DnsProxy / UdpRelay
  -> ProxyIngressAdapter
  -> proxy runtime / TrafficStore
  -> traffic-record events
```

The tunnel is not a third desktop capture mode. It is an ingress source for the existing proxy and traffic surfaces. The primary mode switch remains Proxy and PCAP; Devices owns pairing, gateway state, and connected clients.

## Target Code Structure

### Desktop Tauri

| Path | Status | Ownership |
|---|---|---|
| `src-tauri/src/commands/tunnel.rs` | modify existing | Thin IPC adapter for status, start/stop, pairing, and revoke commands. |
| `src-tauri/src/service/tunnel.rs` | modify existing | Desktop gateway lifecycle, bind policy, status transitions, and event emission. |
| `src-tauri/src/service/device.rs` | modify existing if DTO projection is needed | Current PCAP device model; add tunnel-device projection here only if a shared service device model is useful. |
| `src-tauri/src/settings.rs` | modify existing | Persist user-visible remote debugging preferences only, not active sessions. |
| `docs/ipc-protocol.md` | modify existing | Mirror every new command, event, and DTO. |

Required command direction:

```text
get_tunnel_gateway_status() -> TunnelGatewayStatus
start_tunnel_gateway(input: StartTunnelGatewayInput) -> TunnelGatewayStatus
stop_tunnel_gateway() -> TunnelGatewayStatus
start_tunnel_pairing(input: StartPairingInput) -> PairingSession
confirm_tunnel_pairing(input: ConfirmPairingInput) -> TunnelDevice
revoke_tunnel_device(device_id: string) -> ()
```

The command layer must stay thin. It validates input, calls the service, and maps service errors into visible IPC errors.

### Gateway Crate

| Path | Status | Ownership |
|---|---|---|
| `crates/tunnel-gateway/src/acceptor.rs` | modify existing | TLS listener, device claim, authorization, frame read/write loop. |
| `crates/tunnel-gateway/src/session_manager.rs` | modify existing | Paired devices, active sessions, reconnect tokens, counters, persistence. |
| `crates/tunnel-gateway/src/ingress.rs` | modify existing | Stream dispatch. During refactor, move relay-heavy code out of this file. |
| `crates/tunnel-gateway/src/dns_proxy.rs` | existing, keep | DNS forwarding and cache. Do not create a duplicate `dns_relay.rs` unless the current proxy type is intentionally split. |
| `crates/tunnel-gateway/src/socks5.rs` | existing, keep | SOCKS5 parser and response helpers. Reuse for explicit SOCKS-style tunnel negotiation if needed. |
| `crates/tunnel-gateway/src/tcp_relay.rs` | new | Extract TCP target connect, bidirectional copy, FIN/RST handling, and per-stream limits from `ingress.rs`. |
| `crates/tunnel-gateway/src/udp_relay.rs` | new | UDP associate support. P0 may handle DNS-only and classify other UDP as unsupported. |
| `crates/tunnel-gateway/src/proxy_adapter.rs` | new | Bridge tunneled HTTP/HTTPS flows into the proxy crate without depending on Tauri. |
| `crates/tunnel-gateway/src/lib.rs` | modify existing | Export new modules and keep its architecture diagram current. |

`crates/proxy` must remain reusable and Tauri-free. The existing `crates/proxy/src/tunnel.rs` CONNECT implementation is the starting point for HTTPS explicit proxy behavior; it should not be duplicated in `tunnel-gateway`.

### Frontend

| Path | Status | Ownership |
|---|---|---|
| `src/lib/services/deviceGateway.ts` | modify existing | Typed invoke wrappers and DTO mirrors. |
| `src/lib/stores/deviceGatewayStore.ts` | new | Zustand vanilla store for status, start/stop gateway, pairing flow, and revoke device. |
| `src/lib/components/DeviceConnectionDialog.svelte` | modify existing | Devices surface: gateway state, pairing code, QR/manual endpoint, paired devices. |
| `src/lib/types/traffic.ts` | modify existing | Add frontend tunnel metadata only after backend DTOs expose it. |
| `src/lib/components/proxy/*` | modify existing as needed | Keep traffic display shared; add tunnel source badges and diagnostics. |

The UI should describe the tunnel as "Remote device debugging" or "Device connection", not as "VPN control".

## Phase 1: Productize Desktop Gateway

Goal: make the desktop gateway user-controlled, observable, and safe to expose on a LAN.

### Existing Code Inventory

- `src-tauri/src/setup.rs` currently starts `TunnelService` during application setup and authorizes `android-dev` in debug builds.
- `src-tauri/src/service/tunnel.rs` owns the current gateway listener but does not expose a full lifecycle state machine.
- `src-tauri/src/commands/tunnel.rs` returns a hard-coded `state: "listening"` and fixed port `9843`.
- `src/lib/services/deviceGateway.ts` mirrors the current status DTO with only `"listening"` as the allowed state.
- `crates/tunnel-gateway/src/session_manager.rs` already persists authorized devices and removes active sessions/tokens in `revoke_device`.

### Blocker Dependencies

None. This phase is the foundation for controlled LAN exposure and must land before production tunnel forwarding is enabled by default.

### Backend Tasks

- [!] Move gateway startup out of unconditional setup.
- [!] Add explicit lifecycle state:
  - `idle`
  - `starting`
  - `listening`
  - `pairing`
  - `connected`
  - `stopping`
  - `failed`
- [!] Add bind policy:
  - local-only default: `127.0.0.1`
  - LAN remote debugging: `0.0.0.0`
  - explicit port validation and conflict reporting
- [ ] Replace debug fixed authorization with pairing sessions.
- [ ] Emit tunnel status changes through a Tauri event, for example `tunnel-gateway-status-changed`.
- [x] Persist paired devices in the existing `SessionManager` persistence path.
- [!] Ensure stopping the gateway cancels listener tasks and active sessions.

### API Contract Draft

```rust
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TunnelGatewayStatus {
    pub state: TunnelGatewayState,
    pub host: String,
    pub port: u16,
    pub devices: Vec<TunnelDeviceDto>,
    pub pairing: Option<PairingSessionDto>,
    pub last_error: Option<String>,
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TunnelGatewayState {
    Idle,
    Starting,
    Listening,
    Pairing,
    Connected,
    Stopping,
    Failed,
}
```

### Frontend Tasks

- [ ] Add a Zustand vanilla Devices store for status and commands.
- [!] Show gateway state, host, port, and paired devices in the existing dialog.
- [ ] Provide "Enable remote debugging" and "Disable" controls.
- [ ] Provide pairing UI with code and manual endpoint.
- [!] Make revocation visible and immediate.

### Verification

```bash
cargo test -p tunnel-gateway session_manager
cargo test -p qianlier tunnel
cargo check --workspace --all-targets
./node_modules/.bin/svelte-check --tsconfig ./tsconfig.json
```

Manual checks:

- Start gateway from UI and verify the port opens.
- Stop gateway and verify the port closes.
- Attempt unauthorized device claim and verify rejection.
- Pair a device and verify it appears in the Devices surface.

Exit criteria:

- No listener starts without user action except development-only validators.
- Gateway status is accurate after start, stop, failure, and device revoke.

## Phase 2: Complete Tunnel Data Plane

Goal: make Android-to-desktop tunnel traffic actually reach upstream targets and return responses to the client.

### Existing Code Inventory

- `crates/tunnel-gateway/src/ingress.rs` already has `StreamRegistry` for local/remote FIN tracking.
- `TransparentIngress::handle_stream_frame` already dispatches `SYN`, `DATA`, `FIN`, and `RST`.
- `handle_stream_open` already decodes `StreamOpen` and dispatches TCP, DNS, and UDP stream types.
- `handle_tcp_connect` currently creates `proxy::TrafficRecord::new_tunneled` and connects upstream, but it drops the connected socket and does not persist stream runtime state.
- `handle_dns_query` records DNS metadata but does not forward raw DNS payloads.
- `handle_udp_associate` attempts a UDP connect when `udp_bind` is configured, then records metadata; it is not a full UDP relay.
- `crates/tunnel-core/src/framing.rs` owns frame header, stream frame, stream flags, and `StreamOpen` encoding.

### Blocker Dependencies

- Phase 1 must provide an explicit gateway lifecycle so relay tests can start and stop the listener deterministically.
- `TunnelAcceptor` must gain a writer path or session send channel before upstream response bytes can be returned to the client.

### Backend Tasks

- [x] Dispatch `SYN`, `DATA`, `FIN`, and `RST` frames.
- [x] Decode `StreamOpen` and connect upstream on TCP `SYN`.
- [!] Replace the FIN-only `StreamRegistry` with a stream runtime registry keyed by `(device_id, stream_id)`.
- [ ] Store upstream TCP writer/reader handles after `SYN`.
- [ ] On `DATA`, write payload to the upstream socket with bounded buffering.
- [ ] Add upstream read tasks that encode response bytes back into tunnel `DATA` frames.
- [!] On `FIN`, verify half-close semantics after real upstream sockets are stored.
- [!] On `RST`, abort upstream and remove stream state.
- [ ] Add connect timeout, idle timeout, and maximum stream count per device.
- [!] Add byte counters and active stream counters in `SessionManager`.
- [ ] Define client-facing error frames for connect refused, DNS failure, timeout, and policy rejection.
- [ ] Add explicit fail-open/fail-closed policy to the Android client:
  - fail-open: stop VPN or bypass new connections when desktop is unavailable
  - fail-closed: keep VPN active and surface blocked state

### API Contract Draft

Add error signaling to `tunnel-core` rather than encoding failures only as logs:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameErrorCode {
    ConnectRefused = 0x01,
    DnsFailed = 0x02,
    Timeout = 0x03,
    PolicyRejected = 0x04,
    UpstreamClosed = 0x05,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct StreamError {
    pub stream_id: u16,
    pub code: FrameErrorCode,
    pub message: String,
}
```

The implementation may encode `StreamError` as a `Control` frame first; introduce a dedicated frame type only if the control payload becomes ambiguous.

### Android Tasks

- [!] Ensure the control socket is protected from VPN recursion.
- [!] Bound initial desktop connection attempts so the app does not stay in `starting`.
- [!] Render startup failures from `TunnelState.error`.
- [ ] Add logs for permission granted, service started, control connected, TUN established, stream opened, and reconnect attempt.
- [ ] Add a non-VPN probe command if needed to validate TLS and frame send without TUN permission.

### Verification

Unit and integration tests:

```bash
cargo test -p tunnel-core
cargo test -p tunnel-gateway
cargo check --workspace --all-targets
```

Focused gateway integration:

```text
local echo server
  <- TunnelAcceptor
  <- synthetic tunnel client
  <- StreamOpen + DATA
  -> response DATA
```

Live Android validation:

```bash
./scripts/verify_android_tunnel.sh
adb -s emulator-5554 reverse tcp:9843 tcp:9843
```

Expected validator milestones:

```text
LISTENING
TCP_ACCEPT
TLS_OK
DEVICE_CLAIM
STREAM_OPEN
DATA_IN
DATA_OUT
FIN
PASS android_to_desktop=true
```

Manual checks:

- Android opens a plain HTTP URL and receives a response through the desktop gateway.
- Desktop shutdown does not leave Android permanently stuck in `starting`.
- Revoke a device while connected and verify sessions close.

Exit criteria:

- TCP round trip works through tunnel frames.
- Stream cleanup is deterministic.
- The Android UI reports connection failure within a bounded time.

## Phase 3: Feed Tunnel Traffic Into Proxy/MITM

Goal: reuse Qianlier's existing proxy engine for tunneled HTTP/HTTPS inspection instead of rebuilding HTTP parsing in the gateway.

### Existing Code Inventory

- `crates/proxy/src/tunnel.rs` already implements:
  - `handle_connect_tunnel(req, client_addr, server_addr, cert_cache, traffic_sender, handler)`
  - `handle_connect_passthrough(req, client_addr, server_addr, traffic_sender)`
- `crates/proxy/src/handler.rs` already routes explicit HTTP proxy requests and CONNECT handling.
- `crates/proxy/src/ca.rs` owns root CA and generated leaf certificate cache.
- `crates/proxy/src/record.rs` already supports `TrafficSource::Tunnel`, `TrafficRecord::new_tunneled`, `device_id`, `device_name`, `connection_id`, and `tunnel_type`.
- `crates/proxy/src/storage.rs` already persists `device_id`, `connection_id`, `tunnel_type`, and `traffic_source`.
- `src-tauri/src/model/traffic.rs` converts proxy records into frontend traffic DTOs; tunnel metadata may need projection there before the UI can render source badges.

### Blocker Dependencies

- Phase 2 must provide a bidirectional stream abstraction that can be passed to proxy code without losing backpressure and close semantics.
- Proxy integration should not start until explicit proxy behavior has regression coverage, because `crates/proxy/src/tunnel.rs` is already used by the main desktop proxy path.

### Data Model Changes

Do not duplicate existing tunnel fields. Reuse:

```rust
MetadataRecord {
    source: TrafficSource::Tunnel,
    device_id: Some(...),
    device_name: Some(...),
    connection_id: Some(...),
    tunnel_type: Some(TunnelType::LanDirect),
}
```

The only new model field currently justified is inspection outcome:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InspectionMode {
    Http,
    HttpsMitm,
    TlsPassthrough,
    RawTcp,
    UdpUnsupported,
}
```

Preferred placement is `crates/proxy/src/record.rs` as `MetadataRecord::inspection_mode: Option<InspectionMode>`, with matching updates in:

- `crates/proxy/src/storage.rs`
- `src-tauri/src/model/traffic.rs`
- `src/lib/types/traffic.ts`
- `docs/ipc-protocol.md`

If this field would force a broad migration too early, use `metadata.tags` as a temporary display-only bridge with values like `inspection:https_mitm`; remove that bridge once the typed field lands.

### Backend Tasks

- [ ] Add an ingress abstraction in `crates/proxy` only if the existing listener path cannot accept tunneled streams cleanly.
- [ ] Add `ProxyIngressAdapter` in `crates/tunnel-gateway` that converts tunnel stream metadata into proxy input.
- [ ] For cleartext HTTP:
  - detect request preface
  - pass stream into the proxy handler
  - emit normal `proxy::TrafficRecord`
- [x] For HTTPS explicit proxy mode, reuse existing `crates/proxy/src/tunnel.rs` CONNECT MITM and passthrough behavior.
- [!] Route explicit proxy records from mobile clients through the existing proxy runtime and preserve tunnel metadata.
- [ ] For HTTPS transparent tunnel mode:
  - do not duplicate `handle_connect_tunnel`
  - create a proxy ingress path that can terminate TLS from a tunneled stream when policy allows MITM
  - use `StreamOpen.target` and TLS ClientHello SNI when available
  - generate host certificates through the existing CA/cache
  - passthrough when SSL proxying is disabled, SNI is unavailable, or policy rejects MITM
- [!] Add or project tunnel source metadata to frontend records:
  - reuse existing `device_id`
  - reuse existing `connection_id`
  - reuse existing `tunnel_type`
  - add `inspection_mode` as a typed field or temporary tag
- [x] Keep upstream TLS verification enabled in proxy code.

### API Contract Draft

The proxy crate needs the smallest possible stream abstraction. A candidate shape:

```rust
pub struct TunneledStreamContext {
    pub device_id: String,
    pub device_name: Option<String>,
    pub connection_id: String,
    pub target_host: String,
    pub target_port: u16,
    pub tunnel_type: TunnelType,
}

pub async fn handle_tunneled_http<S>(
    stream: S,
    context: TunneledStreamContext,
    traffic_sender: tokio::sync::mpsc::UnboundedSender<TrafficRecord>,
    handler: std::sync::Arc<HttpMessageHandler>,
) -> anyhow::Result<()>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Send + Unpin + 'static;
```

Keep this lower than Tauri. `TunneledStreamContext` must use proxy crate types or neutral primitives, not `src-tauri` DTOs.

Existing CONNECT reference:

```rust
pub async fn handle_connect_tunnel(
    req: http::Request<hyper::body::Incoming>,
    client_addr: std::net::SocketAddr,
    server_addr: std::net::SocketAddr,
    cert_cache: std::sync::Arc<proxy::ca::CertCache>,
    traffic_sender: tokio::sync::mpsc::UnboundedSender<proxy::TrafficRecord>,
    handler: std::sync::Arc<proxy::handler::HttpMessageHandler>,
) -> Result<http::Response<http_body_util::Full<bytes::Bytes>>, hyper::Error>
```

This is the behavior to reuse or factor, not reimplement.

### Existing Explicit Proxy HTTPS Behavior

The current desktop proxy already handles:

```text
client CONNECT host:443
  -> crates/proxy/src/handler.rs
  -> crates/proxy/src/tunnel.rs::handle_connect_tunnel
  -> CA leaf certificate generation
  -> client TLS termination
  -> upstream TLS forwarding
  -> proxy::TrafficRecord emission
```

Tunnel work should focus on connecting mobile-originated streams to this path while preserving device/session metadata.

### Transparent HTTPS Tasks

- [ ] Parse ClientHello enough to extract SNI before choosing MITM versus passthrough.
- [ ] Use passthrough when SNI is missing or policy rejects interception.
- [ ] Surface suspected pinning/certificate rejection as a diagnostic record when the client aborts after generated cert presentation.
- [ ] Leave mTLS as passthrough with a visible reason.

### Frontend Tasks

- [ ] Show device/source badges in the session list.
- [ ] Show HTTPS inspection result:
  - decrypted
  - passthrough
  - certificate rejected
  - suspected pinning
  - unsupported UDP/QUIC
- [x] Keep request/response detail components shared with normal proxy sessions.

### Verification

Proxy tests:

```bash
cargo test -p proxy
cargo test -p proxy --test proxy_server_tests
```

Gateway-to-proxy tests:

```bash
cargo test -p tunnel-gateway http_ingress
cargo test -p tunnel-gateway https_passthrough
cargo test -p tunnel-gateway transparent_mitm
```

Live checks:

```bash
./scripts/verify_proxy.sh 8080 8443
./scripts/verify_android_tunnel.sh
```

Scenario matrix:

| Scenario | Expected result |
|---|---|
| Explicit proxy HTTP | Full request and response record |
| Explicit proxy HTTPS with trusted CA | CONNECT MITM record with decrypted details |
| Explicit proxy HTTPS with pinning | Visible TLS/certificate failure |
| VPN tunnel HTTP | Full request and response record |
| VPN tunnel HTTPS with MITM disabled | TLS passthrough metadata |
| VPN tunnel HTTPS with trusted CA and no pinning | Decrypted HTTPS record |
| VPN tunnel QUIC | UDP/QUIC diagnostic or controlled fallback |
| Desktop gateway unavailable | Client follows configured fail-open/fail-closed policy |

Exit criteria:

- Existing proxy behavior is unchanged for desktop explicit proxy users.
- Tunnel HTTP records use the same detail UI as proxy records.
- HTTPS failures produce user-visible diagnostics, not silent drops.

## Security Implementation Anchors

| Requirement | Implementation anchor |
|---|---|
| Remote debugging is opt-in | `src-tauri/src/service/tunnel.rs` must not start the listener from setup without a saved/user action. |
| LAN listeners require pairing | `SessionManager::is_device_authorized` remains mandatory in `TunnelAcceptor`. |
| Pairing codes expire and are single-use | Add `SessionManager::pairing_codes: RwLock<HashMap<String, PairingSession>>`; consume on confirmation. |
| Device identity uses public key material | `DeviceInfo::public_key_hex` must be `Some` after production pairing. |
| Desktop identity is pinned by client | Pairing payload includes desktop public key/fingerprint; Android stores and verifies it. |
| Revoking closes sessions and tokens | `SessionManager::revoke_device` already removes sessions and reconnect tokens; keep test coverage. |
| Sensitive data follows persistence policy | Use existing body capture, redaction, and storage settings in `crates/proxy`. |
| Gateway logs avoid secrets | Boundary logs include ids, target, status, and byte counts, not raw bodies or sensitive headers. |

## Observability

Each layer needs an explicit boundary log and metric:

| Boundary | Required signal |
|---|---|
| Desktop listener | bind address, port, start/stop/failure |
| TLS accept | peer address, handshake success/failure |
| Device claim | device id, authorized/rejected |
| Session | session id, connected/disconnected, duration |
| Stream | stream id, type, target, open/error/close |
| Relay | bytes in/out, backpressure, timeout |
| Proxy adapter | inspection mode and emitted record id |
| Client | permission, control connect, TUN established, reconnect/fail-open |

## Work Breakdown

Recommended issue order:

1. Add controlled desktop gateway lifecycle and status event.
2. Add pairing session model and remove debug fixed authorization.
3. Add Devices Zustand store and gateway controls.
4. Add synthetic tunnel client integration test.
5. Implement TCP stream registry and bidirectional relay.
6. Add Android bounded startup failure reporting.
7. Add DNS forwarding and UDP diagnostic classification.
8. Add proxy ingress adapter for cleartext HTTP.
9. Project existing tunnel metadata to frontend records and UI badges.
10. Add explicit proxy HTTPS validation from Android.
11. Add typed `inspection_mode` or temporary inspection tags.
12. Add transparent HTTPS MITM policy and diagnostics.
13. Add mDNS/NSD/Bonjour discovery and QR pairing.

## Definition Of Done

The tunnel feature is complete enough for product use when:

- A user can enable remote debugging on desktop.
- A client can discover or manually connect to the desktop.
- Pairing is explicit, visible, revocable, and persistent.
- Android tunnel mode can load a plain HTTP endpoint through the desktop.
- Explicit proxy HTTPS inspection works with installed/trusted CA.
- Unsupported or blocked HTTPS cases explain the likely reason.
- Desktop unavailability follows a documented client policy.
- Tests cover framing, session lifecycle, relay cleanup, proxy emission, and IPC DTOs.
