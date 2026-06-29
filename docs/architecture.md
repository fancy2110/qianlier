# Qianlier Architecture

Qianlier is a Tauri 2 desktop application with a Svelte 5 webview frontend and a Rust backend. The active application lives in `src/` and `src-tauri/`; `app/qianlier/` is retained temporarily as a migration reference.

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

## Frontend

- `src/App.svelte` owns the shell layout and switches mode panels.
- `src/lib/components/` contains mode-specific UI:
  - `proxy/` for HTTP session list, details, tabs, diff, GraphQL and WebSocket views.
  - `pcap/` for packet capture table and packet details.
  - `vpn/` for VPN status dashboards.
- `src/lib/stores/` contains Zustand vanilla stores. Components may call store actions through `store.getState().action()`, but reactive reads must use `$state` plus `store.subscribe(...)` and release subscriptions with `onDestroy`.
- `src/lib/types/` mirrors command payloads and backend DTOs.

## Backend

- `src-tauri/src/lib.rs` registers all Tauri commands and initializes the app.
- `src-tauri/src/setup.rs` loads settings, initializes `TrafficStore`, creates `Service`, and installs shared `AppState`.
- `src-tauri/src/commands/` is the IPC adapter layer. Commands should validate/normalize arguments and return `Result<T, String>`.
- `src-tauri/src/service/` owns runtime orchestration:
  - `Service` tracks active mode, status, active agent, relay task, traffic sender, and dropped event count.
  - `NetAgent` is the backend capture abstraction.
  - `pcap`, `proxy`, and `vpn` implement or stub agent behavior.
- `src-tauri/src/model/traffic.rs` owns traffic data, filtering, stable IDs, summaries, and persistence.
- `src-tauri/src/settings.rs` owns `DaoSettings` load/save.

## Security Boundary

The webview is not trusted with direct system access. Tauri commands are the only frontend-to-backend API. The app uses `src-tauri/capabilities/main.json` to bind the main window to explicit core permissions. Shell plugin permissions are not granted because the active frontend does not call shell APIs.

Production CSP is configured in `src-tauri/tauri.conf.json`. If future UI work needs external assets or WebSocket dev endpoints, update CSP deliberately and document the reason.

## Data Flow

1. The user starts a mode through `serviceStore.start()`.
2. The store invokes `start_proxy`, `start_capture`, or `start_vpn`.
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

- Several backend types are still unused while the Tauri migration is being wired together.
- `Service` owns relay/status plumbing, but command-level event emission and frontend dropped-event display need further completion.
- Some frontend command names exist before backend implementation (`copy_curl`, `export_har`, `update_traffic_notes`) and need explicit command contracts or UI gating.
- Legacy GPUI and Vue artifacts should remain archived references rather than active implementation targets.
