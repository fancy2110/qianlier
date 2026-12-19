# Desktop migration map

| Existing responsibility | Native owner |
| --- | --- |
| Svelte shell, Zustand, app.css, i18n | desktop Workspace, GPUI Kit Root, theme tokens, bilingual labels |
| Tauri commands, managed state and event emission | core commands taking borrowed state, Tokio Service broadcasts |
| Proxy sessions and Capture packets | virtual rows, selection by ID, resizable detail, on-demand TrafficStore reads |
| Body Worker, JSON search, formatters | Rust background tasks with bounded pages |
| HAR, replay, annotations, SSL and breakpoint decisions | typed core calls from desktop actions |
| Devices, pairing, CA guidance and VPN | tunnel and CA commands, QR rendering, readonly VPN diagnostics |
| Rules, settings and scripts | capability-filtered editors and readonly preview |
| Tray, menus, dialogs and window state | native desktop adapters |
| Mobile shell | outside this desktop branch |

## Mount contract

The host initializes GPUI Kit once, creates a multi-thread Tokio runtime,
constructs one `Arc<qianlier::Backend>` inside the runtime and reads the initial
`DaoSettings`. Call `qianlier_desktop::mount(backend, handle, settings, window, cx)`
inside a Kit Root (or the builder of `gpui_kit::open_window`). It returns
`Entity<Workspace>`. The library never starts an application loop or terminates
a host on unmount. Preview windows must reuse that backend. Only the application
owner calls `Backend::shutdown` on global exit. The standalone host uses one
shared Once across AppKit termination and the return-from-run fallback.

Host adapters call `Workspace::dispatch(DesktopCommand, window, cx)` and subscribe
to `WorkspaceEvent` on that entity. Commands, events, route and locale types
live in `desktop/src/host.rs`. The host owns native menus, tray, single instance,
notifications and window state. The standalone binary installs
[desktop/src/system](gpui-system.md) once. Its keyboard bindings are local to
the application. Advisory single-instance locking is opt-in. Closing an inactive
window falls back to the sole remaining window only when its identity is
unambiguous.

## Module ownership

- `desktop/src/lib.rs`, `host.rs`, `events.rs`, `inspector.rs`, `body.rs` and
  `routes/mod.rs` own shared UI, events, traffic selection and integration.
- `desktop/src/routes/capture.rs` owns Capture entry, device/filter controls,
  start and packet formatting. Compose `s.workbench(w,cx)` below the controls.
  Use `TrafficListRecord.id` and `TrafficStore::get_by_id` unchanged. The selector and Start
  command share one availability check. Stop remains available if the device
  disappears. The packet view takes the selected Arc and request generation
  directly, skipping the Proxy body formatter. List refresh copies Arc
  handles for the hot snapshot and projects borrowed display fields from both
  tiers. It reads the store ID via `record_id` and never clones the full DTO,
  packet metadata or frame payloads during filtering and grouping.
- `desktop/src/routes/rules.rs` and its submodules own Breakpoints, Rewrite
  and readonly Scripts. Editors retain drafts across pages. The shared event
  layer owns the sole breakpoint queue, including during rule edits.
- `desktop/src/routes/devices.rs`, `settings.rs` and `vpn.rs` own their respective
  routes. Settings uses dedicated CA and system proxy commands. [Devices and VPN](gpui-devices.md)
  use the mounted gateway, actual proxy HTTP endpoint and read-only diagnostics.
  Standalone startup constructs an idle gateway. Production Proxy or Capture
  startup retains automatic gateway activation with the historical LAN bind.
  Fixture backends default to loopback even on automatic activation.
- Each module implements `routes::Panel` on a default `State` retained at
  `s.pages.<module>`. Allocate inputs and load data in `enter`, read in
  `render`, mutate from listeners. `Workspace::run` delivers Tokio results to
  the live view and shows errors. `s.t(en, zh)` and `Locale::text` localize copy.
  Keep shared file changes and dependency updates with the integrator.

## Mutation and event contracts

Use `Workspace::patch_settings(w,cx,move |settings| { ...; Ok(()) })` to edit
only owned fields. The backend serializes edits to the latest snapshot, validates
the runtime mapping, writes a temporary file and renames it before replacing
state. Errors surface in the window. Success emits `SettingsSaved` with
`restart_required`. For custom result handling use
`commands::settings::patch_settings(&backend.state, edit)` and reload settings.
Use the dedicated mode and SSL host paths instead of patching those fields.
`commands::ssl_proxying::update_host` returns whether the proxy is running,
whether its live policy and signing cache can inspect the host, and whether
a restart is pending. The first host added to a proxy started without a cache
requires an explicit restart. Removal cancels that pending change. A saved
list while stopped applies at next startup. Trust and individual handshake
success are separate from policy eligibility.

The shared event layer observes service state, notices, dropped records and
breakpoint broadcasts. Respond by hit ID. The global editor accepts a
serialized BreakpointMessage, forward or abort. Host notifications can listen
for the ID without copying message bodies. The traffic watch coalesces bursts.
UI clear uses `Backend::clear_traffic`, invalidates list and detail generations,
clears selection and actively refreshes. Filtering does not evict a selection.

The shared event subscriber uses `Service::subscribe_breakpoint_events`.
Each envelope holds only a weak reference to its originating relay alongside
the hit and its issue time. The original `subscribe_breakpoints` stream remains
available for plain hit consumers. The decision editor binds the rendered hit
ID, rechecks the front of the queue on click and rejects stale, expired and
duplicate hits. Overflow aborts the incoming request without advancing the
visible queue. Rules panels observe settings and service changes. Hosts may consume
`WorkspaceEvent::Breakpoint` by ID.

## Standalone menu integration

`DesktopCommand::Start` and `Stop` request explicit states. `Toggle` is for
the toolbar. Mode navigation uses `Navigate(Route::Proxy)` or
`Navigate(Route::Capture)`. Stop the active service before switching modes.
`ToggleTree`, `Search`, `ClearSearch`, `ReplaySelected`, `CertificateGuide`
and the HAR commands share the inspector handlers. A successful export emits
one `WorkspaceEvent::HarExported(PathBuf)` after writing. Cancellation emits
nothing, errors produce a notice. Reveal the file only on explicit request.
`CloseInspector` and `QuitInspector` are actions of the standalone binary.
Embedded windows use their own host's lifecycle.

## macOS proxy ownership

Query `get_system_proxy_status_for_service(service, state)` after changing
the selected network service. Other adapters' proxies are outside that
selection. Only a matching recovery snapshot grants ownership. Both Web and
Secure Web slots use the plaintext HTTP listener (CONNECT for HTTPS).
Enabling checks the listener and refuses external HTTP/HTTPS, PAC, SOCKS
and authenticated settings. A private, synced snapshot is installed before
any change and the service is read again before writing. Read-back verifies
both slots and bypass domains. Partial writes roll back only known values.
A failed rollback or an intervening third-party change keeps the snapshot
for diagnosis. macOS networksetup does not provide an atomic compare-and-set.


## System proxy ownership (X2)

Web and Secure Web both target the running HTTP listener. Secure Web sends
plaintext CONNECT to that listener. The dedicated HTTPS port does not
participate in system proxy readiness. Changing a saved port cannot redirect
the active system proxy. The host restores through the same manager before
disconnecting the service on exit.

## Validation and packaging

The [native verification ladder](verification-workflow.md) includes Kit
interactions, legacy data compatibility, fixture drift, loopback replay,
the gateway validator and a release build. The retained frontend remains
under its own checks during migration. The native binary does not load it.
Use [release checks](release.md) for an unsigned validation bundle. This
build does not include a signed Network Extension. Extension entitlements,
installation, user approval, distribution signing and notarization require
separate validation. Legacy shell replacement scripts do not package GPUI.

## WebSocket records

The WS tab reads the ordered frame stream on a selected record, with a fallback
to the older single-frame field. Pages hold 100 frames. Text previews stop at
a UTF-8 boundary within 4096 bytes and binary previews show the first 256 bytes
as hex. An ellipsis marks omitted data. C denotes the client and S the server.

This view requires recorded frames. A loopback WebSocket exchange over CONNECT
on both the legacy and native proxy paths yielded a tunnel summary with zero
frames. The production relay does not feed the frame tracker. The Kit test
injects tracker output and verifies display and navigation only.

## Proxy session filters

Open **Filters** to combine local or tunnel scope, device, application,
method, status family and protocol. A record must match every active
dimension and the search text. Multiple choices in a dimension form a
union. Choices come from the whole available Proxy history, including cold
summaries. Device IDs and app bundle IDs (or PID fallback) distinguish
duplicate names. Unknown values remain selectable. **Save scope** retains
the selected source, device and application IDs by name for this window.
Applying a scope preserves method, status, protocol and text. **Reset**
clears structured choices. None of these controls alters collection or
device authorization.

The session count excludes host headers and includes hidden children. When
more than 5,000 records match, the header shows the projected limit and total.
Only the first 5,000 matches are grouped. Selection survives grouping, search,
newer records and filtering while the ID remains in the store. Only visible
rows render. Source labels use recorded device and application metadata.
A lock denotes recorded TLS. Explicit MITM and pass-through annotations
come from inspection metadata. Current policy cannot establish whether a
past request was decrypted.
