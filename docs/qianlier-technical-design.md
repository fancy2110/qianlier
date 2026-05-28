# Qianlier Technical Design

## Scope

This document describes the current Qianlier implementation and the target design implied by the current Rust/GPUI code and the interactive HTML prototype in `design-preview.html`.

Qianlier is a desktop network inspector. It captures traffic from multiple sources, stores normalized traffic records, and presents those records through a split-pane GPUI interface with filtering, structure/list browsing, and detailed inspection tabs.

## Current Implementation Summary

The application is already structured around these layers:

| Layer | Current files | Responsibility | Status |
| --- | --- | --- | --- |
| Application bootstrap | `app/qianlier/src/main.rs`, `app/qianlier/src/lib.rs`, `app/qianlier/src/boot_tasks.rs` | GPUI app creation, window creation, global service initialization, menu/actions/theme/settings setup | Implemented |
| UI shell | `home.rs`, `title_bar.rs`, `ui/toolbar.rs`, `ui/session_list_panel.rs`, `ui/content/mod.rs`, `ui/status_bar.rs` | Main window layout, toolbar events, traffic list/tree, detail tabs, status metrics | Implemented, needs polish |
| Capture service | `service/mod.rs`, `service/agent.rs`, `service/proxy.rs`, `service/pcap.rs`, `service/vpn.rs` | Network mode abstraction, agent lifecycle, traffic/device event fan-out | Proxy and PCAP partial, VPN placeholder |
| Domain model | `model/traffic.rs` | Normalized record enum and persistent session store | Implemented, persistence is summary-only |
| Proxy engine | `crates/proxy` | HTTP/HTTPS proxy runtime, traffic record generation, HAR/export helpers | Implemented outside app shell |
| Settings | `crates/settings`, `ui/settings/*` | Persistent settings and settings UI pages | Implemented baseline |
| Prototype design | `design-review.html`, `design-preview.html` | Visual and interaction proposal for the main inspector workflow | Static/prototype only |

## Application Framework

### Runtime Model

Qianlier runs as a GPUI desktop application.

The runtime sequence is:

1. `main.rs` creates a `gpui::Application` with icon assets.
2. Crash handling and release-channel state are initialized.
3. `Qianlier::init(cx)` runs all boot tasks through `task_graph::TaskExecutor`.
4. `create_new_window_with_size` opens the main GPUI window.
5. The main window hosts a `gpui_component::Root<Home>`.

### Boot Task Graph

Boot tasks are declared in `boot_tasks.rs` via `define_boot_task!`.

Required ordering rules:

| Task | Depends on | Purpose |
| --- | --- | --- |
| `qianlier::gpui_component` | none | Initialize GPUI component library |
| `qianlier::themes` | GPUI component | Register themes |
| `qianlier::settings` | GPUI component | Initialize settings subsystem |
| `qianlier::app_state` | settings | Register `AppState` global |
| `qianlier::service` | app state | Register `Service` global and agent factories |
| `qianlier::dao_settings` | settings | Register DAO/network settings |
| `qianlier::session_store` | settings | Register `TrafficStore` global |
| `qianlier::mock_data` | session store | Load development mock traffic |
| `qianlier::actions` | GPUI component | Register global actions |
| `qianlier::key_bindings` | GPUI component | Register keyboard shortcuts |

Design rule: any code that reads a GPUI global must be initialized after that global's boot task. New globals should be introduced through a boot task instead of ad-hoc initialization inside a view constructor.

### Window Composition

The main window is composed by `Home`:

```text
Root<Home>
  AppTitleBar
  ToolBar
  horizontal resizable container
    TrafficPanel
    ContentPanel
  StatusBar
```

Design rule: `Home` owns high-level entities and subscriptions. Child views own their local UI state, but cross-panel coordination should flow through explicit events or global stores.

## Core UX Design Rules

The current prototype and code imply the following product rules.

### Primary Workflow

1. User selects capture mode: `Proxy`, `PCAP`, or `VPN`.
2. User starts capture.
3. Agent publishes traffic records.
4. `TrafficStore` inserts new records at the top.
5. `TrafficPanel` shows records as a sequence list or grouped tree.
6. User filters records by status, HTTPS, host/path search, or context-menu focus.
7. Selecting a record updates `ContentPanel`.
8. Detail tabs expose overview, request, response, headers, cookies, SSL, timing, and notes.

### Layout Rules

1. The app is a dense operational tool, not a landing page.
2. The first viewport must show real working surfaces: toolbar, request list/tree, selected detail, status.
3. Cards are only used for detail content groups, repeated items, modals, or settings groups.
4. The sidebar must support 200-320 px width and preserve readable method/status/duration columns.
5. Text must truncate inside fixed-width rows instead of resizing layout.
6. Method, status, TLS, and duration indicators must stay visible in list and tree modes.
7. Empty states must be explicit: no selected record, no matching records, no body, no cookies.

### Interaction Rules

1. Toolbar mode selection writes to `DaoSettings.network_mode`.
2. Start always delegates to `Service::connect(cx)`.
3. Pause/stop always delegates to `Service::disconnect(cx)`.
4. Clear always clears `TrafficStore`.
5. Search is a live filter and must emit `ToolBarEvent::SearchChanged`.
6. Record selection must emit `TrafficPanelEvent::Selected(Rc<TrafficRecord>)`.
7. Detail tabs must not mutate the selected record except explicit editable panels such as notes.
8. Context menu actions must be record-scoped and never operate on stale selection.

## Code Constraints

### Rust Rules

1. Prefer correctness and clarity over micro-optimization.
2. Do not use `unwrap()` or indexing where fallible alternatives are practical.
3. Do not silently discard fallible errors with `let _ =` unless the operation is explicitly non-critical and logged or intentionally visible through `.log_err()` style handling.
4. Async failures that affect capture, persistence, export, replay, or UI actions must propagate to the UI layer or produce user-visible status.
5. Avoid creative additions beyond the requested product surface.
6. Use full variable names.
7. Prefer existing files unless introducing a real new component.
8. Do not create `mod.rs` paths.
9. Use `./script/clippy` instead of raw `cargo clippy`.

### GPUI Rules

1. Use `Entity<T>`, `App`, `Context<T>`, and explicit `Window`.
2. Do not introduce old GPUI types such as `Model`, `View`, `AppContext`, `ModelContext`, `WindowContext`, or `ViewContext`.
3. In `Entity::update`, `read_with`, and `update_in` closures, use the inner `cx`.
4. Do not update an entity while it is already being updated.
5. Call `cx.notify()` after state changes that affect rendering.
6. Store `Task` handles when work should be canceled with the view; detach only when the task is intentionally independent.
7. Prefer `cx.subscribe`, `cx.observe_global`, and event enums over hidden cross-view references.

### UI Implementation Rules

1. Use `gpui_component` primitives where they already exist: `Button`, `TabBar`, `ListItem`, `TreeState`, `Settings`, `TitleBar`.
2. Use theme colors via `cx.theme()` instead of hard-coded colors in GPUI code.
3. Method and status color mapping must be centralized or kept consistent:
   - `GET`: info/cyan-blue
   - `POST`: success/green
   - `PUT`/`PATCH`: warning/amber
   - `DELETE`/`CONNECT`: danger/red
   - `2xx`: success
   - `3xx`: info
   - `4xx`: warning
   - `5xx`: danger
4. Buttons with side effects must have clear labels and icon equivalents where the component library supports them.
5. All filter state must be represented in renderable state, not only in transient closures.

## Module Communication Protocols

### Toolbar to Service

Protocol type: GPUI event emitter plus global service calls.

Current event enum:

```rust
pub enum ToolBarEvent {
    Start,
    Stop,
    Clear,
    ModeChanged(NetworkMode),
    SearchChanged(String),
}
```

Current command flow:

```text
ToolBar click Start
  -> Service::connect(cx)
  -> ToolBarEvent::Start
  -> cx.notify()

ToolBar click Pause
  -> Service::disconnect(cx)
  -> ToolBarEvent::Stop
  -> cx.notify()

ToolBar click Clear
  -> TrafficStore::global_mut(cx).clear()
  -> ToolBarEvent::Clear
  -> cx.notify()

ToolBar mode select
  -> DaoSettings::global_mut(cx).network_mode = mode
  -> ToolBarEvent::ModeChanged(mode)
  -> cx.notify()

ToolBar search key event
  -> update search_text
  -> ToolBarEvent::SearchChanged(search_text)
```

Design requirement: `ToolBarEvent::Start` and `ToolBarEvent::Stop` should eventually carry or pair with error/result state so the UI can show failed start/stop operations.

### Home Cross-Panel Bridge

Protocol type: `cx.subscribe`.

Current flow:

```text
TrafficPanelEvent::Selected(record)
  -> Home subscription
  -> ContentPanel::set_record(record)

ToolBarEvent::SearchChanged(query)
  -> Home subscription
  -> TrafficPanel::set_host_search(Some(query) | None)
```

Design rule: `Home` is the correct place for UI composition events. `TrafficPanel` should not directly own or mutate `ContentPanel`.

### Service to Agent

Protocol type: trait object registry.

Core trait:

```rust
trait NetAgent: Send + Sync {
    fn start(&mut self) -> anyhow::Result<()>;
    fn stop(&mut self);
    fn is_running(&self) -> bool;
    fn subscribe(&self) -> broadcast::Receiver<TrafficRecord>;
    fn set_filter(&mut self, filter: FilterConfig);
    fn network_mode(&self) -> NetworkMode;
    fn name(&self) -> &'static str;
    fn all_devices(&self) -> Vec<DeviceInfo>;
    fn set_target_device(&mut self, device: Option<DeviceInfo>);
    fn observe_devices(&self) -> broadcast::Receiver<DeviceEvent>;
}
```

Agent registration protocol:

```text
define_agent!(mode: NetworkMode::Proxy, factory: factory_proxy)
  -> inventory::submit!(AgentEntry)
  -> Service::init iterates inventory
  -> factories[mode] = factory
```

Lifecycle protocol:

```text
Service::connect(cx)
  -> read DaoSettings.network_mode
  -> disconnect existing active agent if needed
  -> require_agent(dao)
  -> subscribe to device and traffic broadcasts
  -> agent.start()
  -> Service.is_active = true

Service::disconnect(cx)
  -> agent.stop()
  -> Service.is_active = false
```

Design requirement: `Service::connect` should only set `is_active = true` after `agent.start()` succeeds. Current code logs start failures inside `connect_inner` but still marks active, which can produce misleading UI state.

### Agent to Service

Protocol type: `tokio::sync::broadcast`.

Traffic channel:

```text
NetAgent::subscribe() -> broadcast::Receiver<TrafficRecord>
```

Device channel:

```text
NetAgent::observe_devices() -> broadcast::Receiver<DeviceEvent>
```

Channel size rules:

| Agent | Traffic capacity | Device capacity |
| --- | ---: | ---: |
| Proxy | 1024 | 64 |
| PCAP | 1024 | 64 |
| VPN | 256 | 64 |

Design requirement: broadcast lag must be handled explicitly. If a receiver falls behind, the UI should show dropped-record diagnostics instead of silently losing context.

### Service to TrafficStore

Protocol type: foreground GPUI task spawned by `TrafficPanel`.

Current flow:

```text
TrafficPanel::new
  -> Service::global(cx).subscribe()
  -> cx.spawn(async move |weak_self, cx|)
  -> while traffic_rx.recv().await
  -> weak_self.update(cx, ...)
  -> TrafficStore::global_mut(cx).add_traffic_record(record)
```

Design concern: storage ingestion is currently owned by `TrafficPanel`. This means traffic capture can be coupled to whether the panel exists.

Target protocol:

```text
Service publishes TrafficRecord
  -> app-level ingestion task or TrafficStore service subscribes
  -> TrafficStore::add_traffic_record(record)
  -> views observe TrafficStore
```

Migration rule: move ingestion out of `TrafficPanel` before adding multi-window, background capture, or headless capture.

### TrafficStore to UI

Protocol type: GPUI global observation.

Current flow:

```text
TrafficStore::init(cx)
  -> cx.set_global(TrafficStore)
  -> cx.observe_global::<TrafficStore>(persist)

TrafficPanel::new
  -> cx.observe_global::<TrafficStore>
  -> rebuild records and tree_state

StatusBar::new
  -> cx.observe_global::<TrafficStore>
  -> rerender counts
```

Persistence protocol:

```text
TrafficStore::persist()
  -> serialize Vec<PersistedRecord>
  -> write to paths::config_dir()/session_store.json
```

Persisted fields:

```text
id, method, host, path, status_code, tls_enabled, start_time
```

Design requirement: this is currently summary persistence. Full body/header persistence must be a separate explicit feature because it has storage and privacy implications.

### Record Selection Protocol

Selection is UI-local today:

```text
TrafficPanel.selected_record: Option<Rc<TrafficRecord>>
ContentPanel.record: Option<Rc<TrafficRecord>>
TrafficStore.selected_index: Option<usize>
```

Design requirement: choose one selection authority before adding record deletion, replay updates, multi-select, or persisted selection. Recommended authority is `TrafficPanel` for purely local selection, or `TrafficStore` if selection must be shared globally.

### Record Shape Protocol

App-level record:

```rust
pub enum TrafficRecord {
    Pcap(RawTraffic),
    Proxy(proxy::TrafficRecord),
    Vpn(RawTraffic),
}
```

Raw traffic:

```rust
pub struct RawTraffic {
    pub timestamp: DateTime<Utc>,
    pub source: String,
    pub destination: String,
    pub protocol: String,
    pub size: u64,
    pub metadata: HashMap<String, String>,
}
```

UI-safe accessors:

```text
title()
protocol_name()
status_code()
method()
path()
duration_ms()
source_type()
host()
response_size()
has_tag(tag)
```

Design rule: UI code should prefer these accessors. Only content-specific detail tabs should downcast with `as_proxy()`.

## Capture Mode Design

### Proxy Mode

Current behavior:

1. Builds `ProxyConfig` from `DaoSettings`.
2. Creates a dedicated Tokio runtime.
3. Starts `ProxyRuntime`.
4. Converts proxy records to `TrafficRecord::Proxy`.
5. Publishes records through broadcast.
6. Publishes synthetic proxy devices for HTTP and HTTPS listen addresses.

Required improvements:

1. Return start errors to `Service::connect`.
2. Surface port bind failures in toolbar/status bar.
3. Apply `FilterConfig` before publishing or clearly document that filters are UI-only.
4. Avoid creating repeated subscription forwarding tasks on every reconnect without cleaning old tasks.

### PCAP Mode

Current behavior:

1. Fetches OS devices through `pcap::Device::list`.
2. Supports device/file capture sources in code.
3. Starts blocking capture loops on native threads.
4. Publishes basic `RawTraffic` records.

Required improvements:

1. Capture loop must observe `capture_running`; current loop does not check the flag and may block stop behavior.
2. Packet parsing must extract source, destination, and protocol instead of placeholder TCP/empty addresses.
3. Device selection UI must call `Service::set_target_device`.
4. Errors should flow to UI.

### VPN Mode

Current behavior:

1. Placeholder agent.
2. Publishes a synthetic VPN device.
3. Does not publish traffic.

Required improvements:

1. Define supported platform scope.
2. Define privilege model.
3. Implement tunnel adapter or explicitly hide VPN from production builds until ready.

## Detail Panel Design

Tabs currently planned/implemented:

| Tab | Purpose | Current notes |
| --- | --- | --- |
| Overview | General metadata, timing, headers, body preview | Implemented |
| Request | Request headers and body | Implemented |
| Response | Response headers and body | Implemented |
| Headers | Combined request/response headers | Implemented as `SummaryPanel` |
| Cookies | Cookie inspection | Implemented |
| SSL | TLS metadata | Implemented |
| Timing | Timing waterfall/chart | Implemented as `ChartPanel` |
| Notes | User annotations | Implemented local panel |

Design rule: tabs should tolerate non-proxy records. For PCAP/VPN, tabs should show protocol/source/destination/raw metadata rather than blank HTTP-only fields.

## Error and Status Design

Status must be visible at three levels:

1. Toolbar status pill: selected mode, configured port/device, running/idle.
2. Status bar: running/idle, record count, upload/download totals, average duration.
3. User feedback surface: start failure, bind failure, capture permission failure, export/copy errors.

Current gaps:

1. `Service::connect_inner` logs agent start errors but does not return them.
2. Clipboard/export context-menu handlers currently ignore results.
3. PCAP capture loop sends records with `let _ = traffic_tx.send(record)`.

Target rule: user-triggered actions must return actionable feedback to the UI. Non-critical broadcast send failures may be logged and stop the producer loop if appropriate.

## Security and Privacy Design

1. Captured HTTP bodies, headers, cookies, and authorization values may contain secrets.
2. Summary persistence is acceptable by default; full persistence must be opt-in.
3. UI should mask common sensitive fields:
   - `authorization`
   - `cookie`
   - `set-cookie`
   - `password`
   - `token`
   - `secret`
4. HAR export must be explicit and should support redaction.
5. Copy as cURL must warn or redact when it includes sensitive headers.

## Implementation Task Breakdown

Each task below is independently implementable and verifiable.

### Task 1: Service Start Result Propagation

Goal: make capture start failures visible and truthful.

Implementation:

1. Change `Service::connect_inner` to return `anyhow::Result<()>`.
2. Set `Service.is_active = true` only when `agent.start()` succeeds.
3. Emit or store the last service error for UI rendering.
4. Update toolbar/status bar to show failed state.

Verification:

1. Run `./script/clippy`.
2. Start Proxy on an occupied port.
3. Confirm toolbar/status bar do not show Running.
4. Confirm the error message is visible to the user.

### Task 2: Move Traffic Ingestion out of TrafficPanel

Goal: decouple capture storage from a specific sidebar view.

Implementation:

1. Add an app-level ingestion task during service/session-store initialization.
2. Subscribe to `Service` traffic broadcasts once per active agent lifecycle.
3. Add records directly to `TrafficStore`.
4. Remove ingestion responsibility from `TrafficPanel::new`.

Verification:

1. Run app with the traffic panel mounted.
2. Capture records and confirm they appear.
3. Temporarily avoid constructing `TrafficPanel` in a test harness and confirm `TrafficStore` still receives records.
4. Confirm no duplicate records appear after reconnecting.

### Task 3: Normalize Selection Ownership

Goal: prevent divergent selected record state.

Implementation:

1. Choose `TrafficPanel` or `TrafficStore` as the single selection authority.
2. Remove unused or duplicate selected fields.
3. Ensure list and tree modes preserve selection when switching views.
4. Ensure content panel receives exactly one selected record event per selection.

Verification:

1. Select a record in list mode.
2. Switch to tree mode.
3. Confirm the same record remains selected and detail panel is unchanged.
4. Clear records and confirm selection clears cleanly.

### Task 4: Filter Model Consolidation

Goal: make status, TLS, search, and future filters testable.

Implementation:

1. Introduce a `TrafficFilter` struct in an existing model or UI file.
2. Move status/TLS/host matching into pure functions.
3. Reuse the same filtered record list for list and tree views.
4. Add unit tests for matching behavior.

Verification:

1. Test `All`, `2xx`, `3xx`, `4xx`, `5xx`, `HTTPS`.
2. Test host/path search case-insensitivity.
3. Confirm list and tree counts match for the same filter.

### Task 5: Tree Identity Fix

Goal: make tree leaf IDs stable after filtering and sorting.

Implementation:

1. Use record IDs from `proxy::TrafficRecord.id` where available.
2. Avoid using filtered vector indices inside tree item IDs.
3. Store a record-id lookup map for tree leaf selection.

Verification:

1. Apply a filter.
2. Select a tree leaf.
3. Confirm the opened detail record matches the clicked leaf.
4. Remove the filter and confirm selection still points to the same record.

### Task 6: PCAP Stop Semantics

Goal: make PCAP capture stop reliably.

Implementation:

1. Pass a shared cancellation flag into live/offline capture loops.
2. Check the flag between packet reads.
3. Use pcap timeout behavior to avoid indefinite blocking.
4. Handle thread join errors explicitly.

Verification:

1. Start PCAP capture.
2. Stop capture.
3. Confirm thread exits.
4. Repeat start/stop multiple times without hanging.

### Task 7: PCAP Record Parsing

Goal: replace placeholder raw records with meaningful packet summaries.

Implementation:

1. Parse Ethernet/IP/TCP/UDP layers using an existing packet parser crate already suitable for the project.
2. Populate source, destination, protocol, size, timestamp, and metadata.
3. Keep parsing failures visible in logs without stopping capture.

Verification:

1. Capture sample TCP and UDP traffic.
2. Confirm source/destination/protocol appear in the UI.
3. Load an offline pcap and confirm records are generated consistently.

### Task 8: Detail Tabs for Non-Proxy Records

Goal: make PCAP/VPN records inspectable.

Implementation:

1. Update `OverviewPanel` to render `RawTraffic`.
2. Update Request/Response/Header tabs to show clear non-HTTP empty states.
3. Add a raw metadata table for PCAP/VPN.

Verification:

1. Select a `TrafficRecord::Pcap`.
2. Confirm Overview shows source, destination, protocol, timestamp, and size.
3. Confirm HTTP-only tabs do not panic or show misleading blank data.

### Task 9: Sensitive Data Redaction

Goal: protect users from accidental credential exposure.

Implementation:

1. Add shared redaction helper for headers/body key names.
2. Apply to Overview, Request, Response, HAR export, and Copy cURL where appropriate.
3. Provide an explicit unredacted-view affordance later if required.

Verification:

1. Load records with Authorization, Cookie, Set-Cookie, password, and token fields.
2. Confirm default UI masks values.
3. Confirm exported/copied payloads follow the configured redaction mode.

### Task 10: User Feedback for Clipboard, Replay, and HAR

Goal: remove silent failures from detail and context actions.

Implementation:

1. Make clipboard utilities return `Result`.
2. Show success/failure notifications through GPUI notification layer.
3. Implement replay as an explicit service command or mark it disabled until supported.
4. Make HAR export choose a target path or use a predictable app export location.

Verification:

1. Copy URL.
2. Copy cURL.
3. Export HAR.
4. Trigger a failure path and confirm the UI reports it.

### Task 11: Settings to Runtime Synchronization

Goal: ensure settings changes affect the active service intentionally.

Implementation:

1. Define which settings are live-reloadable and which require restart.
2. Observe `DaoSettings` changes in `Service`.
3. Restart or reconfigure the active agent when necessary.
4. Show a restart-required indicator for non-live settings.

Verification:

1. Change proxy port while idle and start capture.
2. Change proxy port while running and confirm the chosen policy is applied.
3. Confirm toolbar port label stays in sync.

### Task 12: Prototype-to-GPUI Visual Alignment

Goal: translate `design-preview.html` into the GPUI implementation.

Implementation:

1. Align toolbar control order and labels.
2. Align sidebar header, filter row, list/tree toggle, and footer.
3. Align detail header, tab labels, and Overview card layout.
4. Keep GPUI theme usage instead of hard-coded prototype colors.

Verification:

1. Compare the running GPUI app against `design-preview.html`.
2. Verify at 480x320 minimum window and at normal desktop size.
3. Confirm no text overlap in toolbar, sidebar rows, detail header, or tabs.

### Task 13: Persistence Policy

Goal: define and implement session persistence boundaries.

Implementation:

1. Keep current summary persistence as default.
2. Add a settings flag for full persistence only if needed.
3. If full persistence is added, store bodies separately and apply size limits.
4. Document retention and redaction behavior.

Verification:

1. Capture records.
2. Restart app.
3. Confirm summary records load.
4. Confirm bodies are not persisted unless explicitly enabled.

### Task 14: Broadcast Lag Diagnostics

Goal: make event loss visible.

Implementation:

1. Handle `broadcast::error::RecvError::Lagged`.
2. Track dropped traffic/device event counts.
3. Render dropped counts in status bar or diagnostics panel.

Verification:

1. Simulate high-volume traffic.
2. Force receiver lag.
3. Confirm dropped count increments and UI remains responsive.

### Task 15: Automated UI Regression Checks

Goal: prevent core inspector interactions from regressing.

Implementation:

1. Add focused tests for pure filter/tree-building logic.
2. Add GPUI visual or interaction tests where existing test infrastructure supports it.
3. Keep `design-preview.html` as a review artifact, not the source of truth.

Verification:

1. Run unit tests.
2. Run `./script/clippy`.
3. Manually verify start, filter, selection, tree/list toggle, and detail tabs.

## Acceptance Criteria for the Overall Design

The implementation should be considered aligned with this design when:

1. Start/stop/mode/filter/search interactions are state-consistent and user-visible.
2. Capture records are stored independently of view construction.
3. Proxy, PCAP, and VPN modes have explicit status: production-ready, partial, or placeholder.
4. Record selection is consistent across list/tree/detail panels.
5. Sensitive data is redacted by default in display and export paths.
6. All fallible user actions either succeed visibly or report an actionable error.
7. The GPUI implementation matches the operational density and information hierarchy of `design-preview.html`.
