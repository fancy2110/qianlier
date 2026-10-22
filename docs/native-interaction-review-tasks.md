# Native Interaction and Core UX Review Tasks

This task list captures the non-icon findings from the Tauri-native API and interaction review.

## Context

Current app stack: Tauri 3 + Svelte 5 + Zustand + Rust service runtime.

Official Tauri APIs reviewed:

- Window customization and native titlebar/window controls
- Window menu
- System tray
- Dialog plugin
- Notification plugin
- Clipboard plugin
- Opener plugin
- Global shortcut plugin
- Window state plugin
- App icon generation flow

## P0: Correctness and Command Contract

- [x] Fix `serviceStore.setMode` so it does not call `update_settings` with a partial `DaoSettings`.
  - Implementation: frontend mode switching calls the dedicated `set_network_mode` command.
  - Verify: switching Proxy/Capture persists mode without backend deserialization failure.

- [x] Split generic `serviceStore.start()` into mode-specific start flows.
  - Implementation: Proxy starts from the toolbar; Capture starts through the Capture panel with device/filter arguments; VPN desktop capture is rejected as unsupported/read-only.
  - Verify: clicking Start in each mode either starts correctly or shows a clear missing-input message.

- [ ] Register or remove remaining unimplemented frontend command calls.
  - Current gap: HAR export is frontend-local and should become a native save/export command before it is exposed as a durable desktop file action.
  - Completed since this review: notes use `update_traffic_notes`; copy actions use the Tauri clipboard-backed frontend service rather than unknown IPC.
  - Target: either implement commands and document them in `docs/ipc-protocol.md`, or disable/hide UI actions until supported.
  - Verify: no visible action calls an unknown Tauri command.

- [ ] Handle Tauri event relay send results in `setup.rs`.
  - Current issue: event emission uses `let _ = app_handle.emit(...)`.
  - Target: log acceptable no-listener cases and surface unexpected failures.
  - Verify: `cargo check -p qianlier` has no `unused_must_use` and no silent fallible operation in relay code.

## P1: Replace HTML-Only Features With Native Tauri Capabilities

- [x] Replace `navigator.clipboard` usage with Tauri Clipboard plugin.
  - Implementation: shared clipboard service used by `RecordHeader.svelte` and `ContextMenu.svelte`; browser fallback is limited to web preview development.
  - Target: use native clipboard API with explicit capability permissions.
  - UX gain: consistent desktop clipboard behavior and better permission/error reporting.
  - Verify: Copy URL and Copy cURL work in packaged app and show success/failure feedback.

- [ ] Replace custom in-page export/save behavior with native Dialog plugin.
  - Target actions: HAR export, PCAP import/open, certificate save-as, body export.
  - Target: use save/open dialogs with default filenames and extension filters.
  - UX gain: desktop-native file picking and safer paths.
  - Verify: export/import paths come from native dialogs and failures are visible.

- [ ] Use Opener plugin for revealing files and opening external help.
  - Target actions: reveal exported HAR, reveal copied certificate, open platform certificate documentation.
  - UX gain: users land in Finder/system browser instead of reading static path text.
  - Verify: after export/cert-copy, user can click "Reveal in Finder" or "Open guide".

- [ ] Replace in-app toast-only action feedback with Notification plugin for background-relevant events.
  - Target events: proxy started/stopped, capture failed, port conflict, HAR exported, certificate generated/copied, dropped traffic threshold crossed.
  - UX gain: important state changes remain visible when the app is not focused.
  - Verify: notifications are permission-aware and non-blocking.

- [x] Add native Window Menu.
  - Implemented menu: File -> Clear Sessions (⌘L) / Export HAR… (⌘S) / Quit; Capture -> Start (⌘↩) / Stop (⌘.) / Mode: Proxy (⌘1) / Mode: Capture (⌘2); View -> Search… (⌘F) / Clear Search (⌘K) / Toggle Tree-List (⌘T) / Replay Selected (⌘R); Help -> Certificate Guide (opens Settings -> HTTPS/CA).
  - The earlier draft listed Import PCAP… and Open Logs, but neither feature exists yet; the items were removed rather than shipped as no-ops. Re-add them only together with the command that backs them.
  - UX gain: expected desktop discoverability and keyboard shortcut placement.
  - Verify: menu actions call the same store/command path as toolbar actions.

- [x] Add System Tray for long-running capture.
  - Implemented: Show/Hide, Start Capture, Stop Capture, Settings, Quit, plus a template radar glyph.
  - Remaining: the tray menu is static; it does not yet reflect live service status or traffic counts.
  - Verify: tray state reflects service status and never starts duplicate capture loops.

- [ ] Add Global Shortcut plugin for capture workflows.
  - Current behavior: in-app `⌘…` accelerators come from the native menu plus the webview key bridge (`appCommands.ts`); no OS-global (unfocused) shortcut is registered.
  - Suggested shortcuts: toggle capture, focus search, clear search, show/hide main window.
  - UX gain: faster repeated debugging workflows.
  - Verify: shortcuts register/unregister cleanly and avoid conflicts.

- [x] Use Window State plugin for window size/position persistence.
  - Implementation: `tauri-plugin-window-state` is registered in `lib.rs`.
  - Verify: app reopens with previous window geometry.

- [ ] Move theme persistence from `localStorage` to a typed app setting or Tauri Store plugin.
  - Current location: `TitleBar.svelte`.
  - Target: persist theme with the same settings lifecycle as other preferences.
  - Verify: theme survives app restart and can be exported/reset with settings.

## P1: Core Interaction Improvements

- [ ] Make service status the single source of truth.
  - Current issue: Toolbar derives running state from frontend store, but backend service status is authoritative.
  - Target: `serviceStore` updates only from command results and `service-status-changed` events.
  - Verify: failed start never shows Running.

- [ ] Add action-level feedback model.
  - Target: one feedback store for success/error/warning messages.
  - Replace scattered `console.warn`, inline status strings, and per-component toast timers.
  - Verify: copy/export/replay/start failures display consistently.

- [ ] Add disabled/loading states for long-running actions.
  - Target actions: start/stop, list devices, replay, export, certificate copy, settings save.
  - Verify: repeated clicks do not duplicate requests or corrupt state.

- [ ] Improve Capture mode start flow.
  - Target: device selection, optional BPF validation, empty-device state, permission/help state.
  - Verify: Capture cannot start with an empty device unless backend supports auto-selection.

- [ ] Add backend-driven endpoint/status labels.
  - Current issue: Toolbar uses hardcoded endpoints such as `127.0.0.1:8080` and `en0`.
  - Target: status pill reflects actual proxy port, selected device, VPN interface, and error state.
  - Verify: changing settings updates visible endpoint text.

- [ ] Make destructive operations confirmable.
  - Target: Clear all sessions, delete rules, reset settings.
  - Use native Dialog confirmation when available.
  - Verify: accidental single-click destructive actions are prevented.

- [ ] Align empty states per mode.
  - Proxy: explain how to configure proxy endpoint.
  - Capture: explain device/permission requirements.
  - VPN: show detected interfaces and limitations.
  - Verify: first-run user can discover the next action without reading docs.

## P2: Engineering and Documentation Hygiene

- [ ] Add a command contract test or static command inventory check.
  - Target: detect frontend `invoke(...)` calls missing from `tauri::generate_handler!`.
  - Verify: CI fails when a component calls an unregistered command.

- [x] Add frontend native capability inventory.
  - Target: document each Tauri plugin permission in `src-tauri/capabilities/main.json`.
  - Current inventory: core event/path/window permissions support application lifecycle and titlebar behavior; `clipboard-manager:allow-write-text` owns Copy URL and Copy cURL actions.
  - Verify: every new plugin permission is added to the Security Boundary section in `docs/architecture.md` with a user-facing feature owner.

- [x] Remove legacy GPUI/Vue implementation docs and generated review reports.
  - Target: avoid old docs competing with `docs/architecture.md` and `docs/ipc-protocol.md`.
  - Verify: README points to current architecture only.

- [ ] Add screenshot review for key desktop states.
  - Target states: Proxy empty, Proxy with traffic, Capture device empty, Settings security page, failed start.
  - Verify: Playwright/browser screenshots show no overlap at 1536x864 and 480x320.

## Native API Mapping Summary

| Current HTML/WebView pattern | Better native option | Priority |
|---|---|---|
| Custom settings modal for all preferences | Keep complex settings HTML, but use native menu entry and native dialogs for file/cert actions | P1 |
| `navigator.clipboard` | Tauri Clipboard plugin | P1 |
| Manual export path / console warnings | Dialog + Opener plugins | P1 |
| In-app toast only | Notification plugin for background-relevant events | P1 |
| Custom context menu for desktop actions | Tauri Menu where feasible, HTML only for record-specific rich UI | P2 |
| Static titlebar action row | Window menu + native window customization | P1 |
| No tray presence | System Tray | P1 |
| No keyboard command layer | Global Shortcut + menu accelerators | P1 |
| `localStorage` for theme | App settings or Store plugin | P2 |
