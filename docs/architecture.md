# Qianlier Architecture

Qianlier is a Tauri 3 desktop application with a Svelte 5 webview frontend and a Rust backend. The active application lives in `src/` and `src-tauri/`.

## Runtime Shape

```text
Svelte components
  -> Zustand vanilla stores
  -> Tauri invoke/listen API
  -> src-tauri commands
  -> AppState
  -> Service
  -> NetAgent implementations
  -> broadcast channels
  -> Tauri events
  -> frontend stores
```

## Android Tunnel Validation

The Android demo is a separate mobile runtime, not a fourth desktop capture mode. The Tauri/Svelte shell calls `tauri-plugin-tunnel`, whose Kotlin implementation requests `VpnService` permission and owns the foreground service and TUN file descriptor. The current validation service reads and classifies IPv4/IPv6 packets but intentionally does not forward them; normal networking is restored when capture stops.

Desktop-only proxy, capture, tray, menu, and system-proxy modules are excluded from mobile compilation. A production data path must add a bounded encrypted transport and desktop gateway before the Android service may claim forwarding or inspection.

The desktop product treats the tunnel as an ingress channel for Proxy sessions, not as a separate VPN workspace. The primary mode switch therefore contains Proxy and Capture only; device pairing and gateway state live in the Devices surface. The legacy VPN monitor commands remain compatibility APIs but have no primary navigation entry.

The `tunnel-validator` binary is a development-only gateway that isolates TCP, TLS, device claim, and stream framing from Tauri and the proxy runtime. Emulator validation uses `adb reverse`; production device pairing must supply a reachable endpoint and pinned desktop identity.

## Frontend

- `src/App.svelte` owns the shell layout and switches mode panels.
- `src/lib/components/` contains mode-specific UI:
  - `proxy/` for HTTP session list, details, tabs, diff, GraphQL and WebSocket views.
  - `workbench/CaptureRoute.svelte` for the packet-capture table and packet details.
  - `vpn/` for VPN status dashboards.
- `src/lib/stores/` contains Zustand vanilla stores. Components may call store actions through `store.getState().action()`, but reactive reads must use `$state` plus `store.subscribe(...)` and release subscriptions with `onDestroy`.
- `src/lib/types/` mirrors command payloads and backend DTOs.
- JSON response bodies use a dedicated structured-view adapter. Parsing, node/depth validation, and key/value search run in `jsonStructure.worker.ts`; the Svelte tree consumes JSON Pointer paths, renders large containers in 100-item pages, and retains Pretty/Raw/Hex as independent fallback views. Structure mode is disabled for truncated or over-2 MiB bodies.

## Backend

- `src-tauri/src/lib.rs` registers all Tauri commands and initializes the app.
- `src-tauri/src/setup.rs` loads settings, initializes `TrafficStore`, creates `Service`, installs shared `AppState`, and starts slow recovery work after state registration so the first window is not blocked by macOS network preference operations.
- `src-tauri/src/commands/` is the IPC adapter layer. Commands should validate/normalize arguments and return `Result<T, String>`.
- `src-tauri/src/service/` owns runtime orchestration:
  - `Service` tracks active mode, status, active agent, relay task, traffic sender, and dropped event count.
  - `NetAgent` is the backend capture abstraction.
  - `capture` and `proxy` implement capture agents; VPN status inspection is exposed through dedicated commands.
  - `ProxyLaunchConfig::try_from(&DaoSettings)` is the single mapping point for active proxy connection, capacity, body-capture, timeout, TLS mode, storage, and policy settings.
  - Rewrite, Breakpoint, Map, Throttle, and No-Cache are converted into one immutable `ProxyPolicyConfig` snapshot when the proxy starts. The active handler does not load same-named rules from independent files; changes require a proxy restart.
  - Breakpoint hits are coordinated by unique IDs. Pending decisions are isolated per request, expire after 60 seconds, and are aborted when the proxy runtime shuts down.
  - System proxy management lives in `service/system_proxy/`. `SystemProxyManager` owns product policy, recovery, conflict detection, and local endpoint readiness checks. `NetworkSetupBackend` is the production writer for macOS HTTP/HTTPS system proxy settings, while the macOS-only `SystemConfigurationBackend` is read-only diagnostics until native write is explicitly enabled behind a rollout gate. Enabling preserves the user's proxy bypass domains and merges loopback entries (`127.0.0.1`, `localhost`, `::1`, `*.local`, `169.254/16`); restore writes the original list verbatim. The macOS system proxy is an independent user-controlled switch: enabling validates that the local listener is reachable but never starts the proxy, and stopping the proxy never rewrites macOS proxy settings. Normal app exit restores the snapshot via `SystemProxyManager`; a snapshot remaining after a crash or forced termination is recovered on the next launch.
- `src-tauri/src/model/traffic.rs` owns traffic DTOs, filtering, bounded session storage, list-summary projection, and optional full-detail persistence. Startup session lists use lightweight summaries; full headers and bodies are fetched only through detail commands.
- `src-tauri/src/settings.rs` owns `DaoSettings` load/save.

## Workspace Boundary

The Rust workspace contains the active desktop app and its dependency closure:
`qianlier`, `proxy`, `tunnel-core`, `tunnel-gateway`,
`tauri-plugin-tunnel`, `util`, `collections`, `util_macros`, and
`perf`. `trafficgen` is a development-only offline traffic driver used by the
verification loop; it depends on `proxy` and never ships in the app. New crates
must represent a real ownership boundary and be referenced by an active workspace
member.

Deterministic traffic fixtures live in `crates/proxy/src/fixtures.rs` and are the
single source for offline replay, debug UI seeding, and the generated frontend
mock export. See `verification-workflow.md`.

## Security Boundary

The webview is not trusted with unrestricted system access. Tauri commands are the primary frontend-to-backend API, while narrowly scoped plugins provide explicit native capabilities. The app uses `src-tauri/capabilities/main.json` to bind the main window to core window permissions and clipboard text writes used by session copy actions. Shell plugin permissions are not granted because the active frontend does not call shell APIs.

Production CSP is configured in `src-tauri/tauri.conf.json`. If future UI work needs external assets or WebSocket dev endpoints, update CSP deliberately and document the reason.

## Data Flow

1. The user starts a mode through `serviceStore.start()`.
2. The store invokes `start_proxy` or the Capture panel invokes `start_capture`; VPN mode polls read-only system tunnel status.
3. The command calls `Service::connect`.
4. `Service` creates the mode-specific `NetAgent`, starts it, and relays agent traffic into the shared traffic broadcast channel.
5. Frontend stores listen for Tauri events and append records to Zustand state.
6. Components update from store subscriptions.

## Engineering Rules

- Rust fallible operations must not be silently discarded. Handle, propagate, or log errors.
- UI subscription lifetimes must be explicit. Any component-level `subscribe` call needs cleanup.
- IPC commands should not contain business logic beyond adaptation and validation.
- Settings changes must either hot-apply to runtime state or surface that restart is required.
- `design-preview.html` is a visual reference, not an executable source of truth.

## Known Gaps

- HAR export is still frontend-local; it needs a native save/export command
  before becoming a durable desktop file action.
- VPN is intentionally a read-only system tunnel monitor. Compatibility start/stop commands return an explicit unsupported error and never publish `Running`.
