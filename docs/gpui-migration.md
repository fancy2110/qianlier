# Desktop migration map

| Existing responsibility | Native owner |
| --- | --- |
| Svelte shell, Zustand, app.css, i18n | desktop Workspace, GPUI Kit Root, theme tokens, bilingual labels |
| Tauri commands, managed state and event emission | core commands taking borrowed state, Tokio Service broadcasts |
| Proxy sessions and Capture packets | virtual rows, selection by ID, resizable detail, on-demand TrafficStore reads |
| Body Worker, JSON search, formatters | Rust background tasks with bounded pages |
| HAR, replay, annotations, SSL and breakpoint decisions | typed core calls from desktop actions |
| Devices, pairing, CA guidance and VPN | tunnel and CA commands, QR rendering, readonly VPN diagnostics |
| Rules, settings and scripts | policy editors and offline request script previews |
| Tray, menus, dialogs and window state | native desktop adapters |
| Mobile shell | outside this desktop branch |

## Host differences

The comparison baseline is the separate `6c10f6a` checkout. Each row names
the evidence still needed before claiming equivalent behavior. The retained
client, mobile tools and NE sources have separate owners. Keeping or removing
them and approving a new deployment target are release decisions.

| Area | Historical host | Native desktop and remaining evidence |
| --- | --- | --- |
| Launch and OS | `src-tauri/src/main.rs` calls `qianlier_lib::run()`. Its manifest pins Tauri 3.0.0-alpha.2 and its macOS metadata specifies 10.15. | `desktop/src/main.rs` mounts GPUI Kit. Follow the [README](../README.md) for the locked command. 15.0 is the validation target. Verify first frame, interaction, quit and relaunch on that OS and current macOS from both CLI and Finder. |
| Backend and IPC | Registered Tauri commands, WebView events and generated TS bindings. | `backend/src/{commands,service,model}` and Rust workspace events. The retained TS snapshots cover the old API only. Registry retry and unsaved status belong to [native Devices](ipc-protocol.md#native-device-registry). |
| Window and preferences | 480×320 minimum, window state plugin, browser-local language and theme. | 880×540 main content minimum, compact navigation and list/detail toggle, separate placement and appearance files. No localStorage migration. Verify real displays, scale changes, IME and focus. |
| Service status | WebView status bar and Capture report drops. | Live listener pair and cumulative losses across pages. Both system proxy slots still use HTTP/CONNECT. Live system proxy recovery needs dedicated OS validation. |
| Session work | Device and app pickers, saved scopes, chips, favorites, tags, replay threads and body views. | [Structured filters and source metadata](#proxy-session-filters) use stored IDs. Named scopes last for the window. No import of browser-local marks. [Replay threads](ipc-protocol.md#native-replay) allow root and sibling navigation while filtered. [Body inspection](#body-inspection) includes bounded previews and GraphQL. Favorites, combined mark filters and foreground equivalence need further review. |
| Rules and transport | Proxy policy and breakpoint controls, script examples. | Kit edits and loopback restarts can be exercised together. Saved scripts support scoped request edits. Legacy examples remain read-only. Authorized HTTP/1.1 upgrades support bounded frame capture. See [WebSocket records](#websocket-records). |
| Shortcuts and lifecycle | Foreground shortcuts, global shortcut plugin present, window plugin. | Only app-local shortcuts. No default instance lock or second-launch focus. [Shutdown](gpui-system.md) waits for restoration once and can delay exit. Global chords, arbitrating instances and real crash recovery remain open. |
| Distribution and recovery | Separate WebView bundle, Tauri packaging scripts, mobile and extension tooling. | Unsigned validation app without NE. Signing, installation, real devices and CI artifacts need independent evidence. Follow the [release guide](release.md). Roll back only to a separately built and verified host after quitting and checking proxy state and backups. |

## Mount contract

The host initializes GPUI Kit once, creates a multi-thread Tokio runtime,
constructs one `Arc<qianlier::Backend>` inside the runtime and reads the initial
`DaoSettings`. Call `qianlier_desktop::mount(backend, handle, settings, window, cx)`
inside a Kit Root (or the builder of `gpui_kit::open_window`). It returns
`Entity<Workspace>`. The standalone host awaits the Kit window task on the
GPUI foreground executor before installing native adapters. An open failure
requests app quit. The library never starts an application loop or terminates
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
  and Scripts. Editors retain drafts across pages. The shared event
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
UI clear captures the shared store scope when the dialog opens and calls
`Backend::clear_traffic_if_unchanged`. A scope change requires confirmation
again. Only a commit invalidates list and detail generations, clears selection
and actively refreshes the cleared projection. Filtering does not evict a selection.
Replay navigation uses the unfiltered summary index. Selecting a child reads
only that child. Compare loads the original on demand and retains only the
difference for that selection. After an explicit send, or when stepping
between siblings with the comparison open, an already selected or hot
original can supply the difference immediately. A cold original still
requires an explicit comparison. Opening the original offers a return to the
specific child. Selection generations guard both comparisons and replay results
independently of tab and body formatting changes.

The shared event subscriber uses `Service::subscribe_breakpoint_events`.
Each envelope holds only a weak reference to its originating relay alongside
the hit and its issue time. The original `subscribe_breakpoints` stream remains
available for plain hit consumers. The decision editor binds the rendered hit
ID and phase, rechecks the front of the queue on click and rejects stale,
expired and duplicate hits. A new head gets a fresh editor and undo history.
When a response hit has no editable body (`message.body = None`), the UI
shows the reason, keeps the message read-only and permits only unchanged
forwarding or abort. This restriction does not apply to a request with no
body or a response containing an empty string. A response edit waits for
backend validation before the queue advances. Rejection retains the draft,
original hit ID and deadline. See [response limits](memory-budget.md) for
the distinction between a rewrite and a breakpoint replacement. Overflow aborts the incoming request without advancing the
visible queue. Rules panels observe settings and service changes. Hosts may consume
`WorkspaceEvent::Breakpoint` by ID.

## Working in compact windows

The breakpoint editor shows the remaining time from the original publication
instant. In short windows it takes the work area. Collapse it to resume the
current page with the message draft intact. Collapsing never pauses the
60-second deadline. Aborting requires confirmation for the same live hit.
The next head starts expanded without a pending confirmation. The status
bar reports timeouts for five seconds without covering the next decision.

Breakpoints and Rewrite retain independent filters, list scroll positions
and drafts. Narrow windows keep the method or target on the second line.
Throttle and cache controls remain available through their filter at any width.
The [script editor](ipc-protocol.md#native-request-scripts) uses synthetic data for local previews. The original example viewer remains inert.

Capture shows the wire and captured lengths in separate columns. Display
search filters the retained list and metrics. BPF applies to the next
ordinary capture. The system extension accepts neither BPF nor promiscuous
mode. Wide windows can expand and restore the decoder. At smaller widths
or heights use Details and Back. Packet and drop counts appear in the
metrics strip. When only the list is visible, the footer identifies the
selected packet. The decoded view shows the selection in its own header.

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

Proxy uses selection, control state or brief toolbar text for routine success.
The session menu groups host grouping and HAR import and export. The
always-visible trash button, Capture and File share the same cancel-first
clear confirmation. It includes hidden and favorite sessions, notes, tags
and all packets in the shared store, including arrivals before the clear.
Only a known empty store disables the button. A filtered count cannot
predict deletions. Collection continues after clearing. The request menu opens the full URL,
cURL, selected HAR, SSL actions, protocol views, tags and notes. Replay and
favorite move there when the tab row runs out of room. Keyboard commands
and the row context menu remain available.

## macOS proxy ownership

Query `system_proxy_snapshot(Some(service), state)` after changing
the selected network service. Other adapters' proxies are outside that
selection. Only a matching recovery snapshot grants ownership. Both Web and
Secure Web slots use the plaintext HTTP listener (CONNECT for HTTPS).
Enabling checks the listener and refuses external HTTP/HTTPS, PAC, SOCKS,
automatic proxy discovery and authenticated settings. A private, synced snapshot is installed before
any change and the service is read again before writing. Read-back verifies
both slots and bypass domains. Partial writes roll back only known values.
A failed rollback or an intervening third-party change keeps the snapshot
for diagnosis. macOS networksetup does not provide an atomic compare-and-set.

Keep the system proxy and listener actions icon-only at all supported sizes.
Both use 32-point targets with a 24-point mark slot. Start and stop share
a neutral foreground. The system proxy check mark requires confirmed
ownership and a ready listener on the current port. Waiting and recovery
use clock and warning badges. Localized help follows hover and keyboard
focus, including disabled controls, without reserving title-bar width.

The toolbar switch and the Settings panel share the selected service,
pending operation and diagnostic snapshot. Saved ports apply on restart.
Stop restores managed settings before disconnecting. Switching away from
Proxy requires an idle service and successful recovery. The host owns
shutdown and startup recovery. See [ownership and conflicts](settings-capabilities.md#macos-system-proxy).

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

For ordinary explicit HTTP and successfully inspected HTTPS, the HTTP/1.1
relay checks the GET offer, version 13, nonce and matching 101 upgrade,
including the server accept value. Opaque CONNECT never enters the decoder.
Disabled body capture, a zero budget, negotiated extensions or an unoffered
subprotocol leave the upgraded stream opaque. Forwarding remains bidirectional.
Per-direction buffers handle partial frames, multiple frames per read, masking
and continuation frames. Stop observing on an invalid boundary or at the
first exceeded limit (64 KiB per frame, 1,024 frames, total payload bounded
by the smaller of the body setting and 2 MiB). Mark incomplete capture with
`ws-capture-incomplete`. Publish once on the original GET ID after both
Close frames, observation stops or the relay exits. Preserve notes and tags.
A selected provisional CONNECT or 101 can receive its terminal state without
resetting the editor. Cold summaries omit frame payloads.

## Replay failure and preview ownership

A foreground failure uses the result pane and one notification history entry.
The editor keeps the failed candidate only in memory until success, reset,
departure or cancellation of an in-flight send. Retry uses this snapshot,
including the original destination, with a new credential prompt for every
attempt that includes credentials. Cancelling the prompt sends nothing.
Resolution is scoped to the dataset and the initial send sequence. A fresh send cannot resolve a different failed snapshot.
Background cards fold on activation. Device persistence warnings retain
their separate recovery policy.

## Body inspection

The session and replay readers receive source text separately from MIME,
size and protocol state. Only body text gets line numbers. A partial capture
can have both source lines and an unnumbered warning. An empty body has none.

New Proxy windows open the Response tab on selection. Request and Response
show a collapsed header count. Expand it for the scrollable table, a
read-only text view or a copy of all stored key-value pairs. Repeated values
are separate rows. The capture model does not retain wire order or whitespace.
The body format menu offers Pretty, Raw, Hex and JSON. Toolbar copy actions
distinguish the URL, retained body and hex bytes.

The Request and Response tabs distinguish empty, omitted and truncated
data. The body toolbar shows a complete payload's size once. Truncated
previews show retained and original sizes, with unknown length marked
explicitly. Search opens from the body toolbar. Older captures may lack
the original length. The GraphQL tab shows
a readable GET or POST operation, variables, data and errors when available.
Operation detection recognizes common declarations without parsing the
full GraphQL language. It never executes the operation.

Pretty can display a single raster frame from a complete PNG, JPEG, GIF or
WebP with matching MIME and format. It reads only local captured bytes.
Use Hex for unsupported images, failed decoding or binary data. JSON
inspection supports escaped pointer paths and navigation between pages.
Text matches count occurrences, tree matches count nodes. Results from
a previous detail generation cannot replace the current view.
See [preview limits](memory-budget.md#native-preview-limits).

## Proxy session filters

Use **List** or **Tree**, the View menu or Command-T. List mode always stays a
per-row timeline. Tree groups by host, and **Group by path** is on by default
but remains toggleable; it adds up to five directory levels from the first 512
path bytes and keeps the remaining tail on the leaf. Query strings, fragments
and consecutive slashes stop further splitting; percent-encoding is preserved;
`/a` is a leaf while `/a/` may have a directory. Repeated URLs remain distinct
leaves.

Tree view additionally aggregates finished native CONNECT rows only. Pending
rows, HAR imports, RAW, UDP, placeholder targets and ordinary leaves stay
individual. Each bucket is keyed by canonical host (from the original URI
authority), port, terminal state, source, device, app and favorite membership;
a single member stays an ordinary row, and a bucket occupies its first
member's slot with members in input order when expanded. ×N counts distinct
IDs in the current displayed window and the bucket carries the earliest to
latest start time. An error bucket exposes only a failure stage shared by all
members, never the first member's reason. Host, path and tunnel keys are
typed, never contain row indexes, counts, latest times or first member IDs,
and are shared by grouping, cleanup, keyboard navigation and reveal. Bucket
state and failure stage come from the shared status table
(`backend/src/model/status.rs` via `desktop/src/inspector/status.rs`), the
same classification used by list rows and accessible names; pending Accepted,
HAR imports and ordinary HTTP 525 rows stay individual.

Tunnel buckets default folded and remember explicit expansion; other headings
default expanded. Fold a heading to count newly arrived matching IDs within the
displayed projection. Only genuinely new IDs count; a status update on an
existing ID, a cold/hot move, or a filter that hides members does not. A new
bucket's first-formation baseline is zero, and folding it again resets the
badge. Cleanup follows unfiltered members, while clearing or switching
datasets releases fold and arrival state and keeps the path preference.

Left and Right collapse and expand the selected path, including tunnel
buckets; switching view or explicitly locating a real ID expands all of its
ancestors. The default order within each group is newest first. Choose
**Oldest first** to reverse time order. Favorites retain priority. Group
headers are never sessions: selecting, filtering or folding never replaces the
selected session ID, keeps its detail, search and drafts, and only clears the
visible row index. Export and row actions target real IDs only.

macOS application attribution uses the accepted socket's actual local address.
The resolver runs once per admitted IPv4 loopback connection on the blocking
pool. Remote clients, IPv6, address failures and unmatched scans remain
unattributed. This best-effort information is independent of device identity.

The session header's device menu reads connected, authorized devices from
the bound gateway and deduplicates by stable device ID. It refreshes on
entry, on opening and on the workspace tick. This Mac and selected IDs form
a union. All devices clears that restriction. Disconnected IDs remain
selected and can still match historical records. The selection is part of
a named scope and combines with the other dimensions below.

Click the search input or arrow, or press Down, for Recent and Saved
within one panel. Typing dismisses it and searches directly. Use arrows
and Return to apply a plan, or Tab to reach its edit button. Selecting a
plan replaces the current query, groups and attributes while preserving
the device union and favorites-only switch. Reset clears all restrictions.
One undo restores the previous filter and available selection. Hidden
notes and tags stay with their request ID. Return to draft clears the
restrictions and opens that request’s editor. Clearing the library
invalidates old details and the undo selection.

**Filters** shows quick status, method and protocol choices. **Advanced**,
new and edit close the picker and open a window-level dialog. Keyword
groups combine independently by AND or OR, both within and across groups.
Additional query text and structured dimensions intersect that result.
Values in each dimension are alternatives except tags, which must all
match. Trailing `#prefix` terms match case-insensitive tag prefixes.
Previews use the same matcher across hot records and cold summaries
before grouping or display limits. Only the current revision can update
the count and up to 32 examples. Tag counts omit the tag dimension.
On small screens preview and editing share the same dialog viewport.

Temporary application leaves the saved library and recent order unchanged.
Saving or selecting updates a five-entry recent list by ID. See the
[persistence policy](persistence-policy.md). The device picker retains
window-local **Save scope** for source, device, application and tags.
Applying a scope preserves method, status, protocol, groups and text.
Application bundle IDs (or PID fallback) and device IDs distinguish
duplicate names. Unknown values remain selectable.

Search matches substrings, a leading or
trailing wildcard, or an anchored regular expression, including app and
device IDs. With both panes open, the selected row stays at the
nearest list edge as it scrolls out of view. A selection hidden by a filter,
collapsed host or display limit appears in the detail header, marked outside
the list. Entering favorites without a selection or explicitly removing the
selected favorite can select the first visible favorite. Later refreshes
preserve explicit thread jumps. None of these controls alters collection or
device authorization.

The filtered count shows matches over all available sessions. It excludes host headers and includes hidden children. When
more than 5,000 records match, the header shows the projected limit and total.
Only the first 5,000 matches are grouped. Selection survives grouping, search,
newer records and filtering while the ID remains in the store. Only visible
rows render. While the host heading is legible, children omit the matching
host. If the heading scrolls out or a pinned row covers it, the children
show it again. The pinned row itself always includes its host.

Source labels use recorded device and application metadata. Session rows
show short device IDs intact or a distinguishing fragment of a long ID.
The row tooltip and accessible name retain the full device ID and name.
Filtering and saved scopes use the original ID.
A lock denotes recorded TLS. Explicit MITM and pass-through annotations
come from inspection metadata. Current policy cannot establish whether a
past request was decrypted.

### Native appearance and editing

The workspace installs both GPUI Kit palettes together. The appearance action
changes the active theme without remounting the workspace or editor. A pointer
activation returns focus to the previous control. Keyboard activation keeps
focus on the theme command. Code colors resolve when painting each visible
line, independently of the background text layout.

Session rows use 47 logical points, or 46 through 600 points of window height.
The initial list takes 30.5% of the area after navigation, clamped to 313–392
points. A user drag takes precedence. The detail reader measures against the
same clamped width. Replay rows keep their input entities when editing or
deleting neighboring fields. The two readers own separate format, wrapping
and scroll settings. Changing a display setting does not rewrite request bytes.

Replay labels use the transport preview before dispatch and the selected
record after completion. A retry keeps the failed method, origin and credential
policy even when the editable draft changes. Confirmation remains per attempt.
Only the scheme, host and effective port appear alongside the method. Credential
values, paths and queries stay out of these labels and alerts. Navigation or URL
edits clear the draft inclusion choice. A result retains its own identity.
