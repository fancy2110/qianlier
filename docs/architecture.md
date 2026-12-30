# Qianlier Architecture

## Runtime shape

The default workspace member is `desktop/` (package `qianlier-desktop`).
Its executable starts GPUI Kit 1.1.0 with its default GPUI 0.3.0 backend,
one multi-thread Tokio runtime and one shared
`Arc<qianlier::Backend>`. The library mounts an inspector into a Kit Root
using an existing backend, runtime handle and settings snapshot. See the
[mount contract](gpui-migration.md). The host owns shutdown and invokes
`Backend::shutdown` once across app quit and event-loop return. Closing the
last window requests quit. A deferred close with no key window can close a
sole remaining inspector.

```text
desktop host -> Workspace -> backend commands -> Service -> NetAgent
      ^             ^                              |
      |             |                      traffic broadcast
 WorkspaceEvent     |                              v
                    +-- revision watch <-- TrafficStore
                    +-- status, drop, notice and breakpoint subscriptions
```

The seven main destinations are Proxy, Capture, Breakpoints, Rewrite, Scripts,
Devices and Settings. VPN diagnostics are auxiliary. A route or command being
defined does not guarantee that its panel or OS adapter is complete.

The standalone binary opts into persisted appearance before the first
frame. The mounted library leaves window placement and shutdown to its host.
See [host differences](gpui-migration.md#host-differences) for comparison with
the separate historical tree. Legacy shell path references in repository
automation do not register commands or change Cargo workspace membership.

## Inspector and service

The primary mode is Proxy or Capture. A device tunnel is an ingress to Proxy.
The validator exercises TCP, TLS, device claim and stream framing separately
from the application gateway and device pairing. Android validation and the
old Svelte shell are outside this desktop workspace.

`desktop/src/host.rs` defines actions and events. The inspector projects
summary rows and renders virtual lists. It requests detail by stored ID and
checks asynchronous generations before applying results. The traffic watch
coalesces store changes. Event subscribers handle status, lag and pending
breakpoint decisions even when no new traffic arrives. Settings patches merge
owned fields against the latest snapshot and report restart requirements.

[Network analysis](network-analysis.md) decorates the proxy connector and
body streams. The backend projects measurements and runs explicit diagnostics.
The inspector owns tool state and computes statistics from matching summaries.

The inspector builds replay threads from hot and cold summaries before
filtering or grouping. A refresh revision protects the index. A separate
selection generation protects the asynchronous difference view for a root
and child. The replay workbench keeps the source selected. Each window
retains its editor entities by store generation and source ID. Leaving clears
credential opt-in, frozen candidates and response references. Store refresh
drops drafts whose sources have expired, including sources outside visible
filters. A separate operation sequence rejects stale completion, confirmation
and history callbacks. Each preview checks its own revision.
[Native replay](ipc-protocol.md#native-replay) covers the editor,
credential filtering, direct responses and clipboard boundary.

### Native body inspection

Only the selected detail enters the background formatter. The inspector
validates its generation before installing text, search hits and images.
Pretty and Raw decode HTTP content codings and character sets on copies.
Copy body uses decoded source. Hex and Copy hex use captured bytes before
HTTP decoding. The list and historical links retain no extra bodies.

HTML, scripts, stylesheets and XML are inert source. Static SVG goes
through a bounded XML parser with no DTD or entity resolver, a restricted
element set and disabled string and data image resolvers. The renderer
uses an in-memory pixel buffer with no system font loading. Unsupported SVG
falls back to source. Animated raster playback uses a view-local timer,
honors reduced motion on entry and releases its timer and textures when the
element leaves the window. See [preview limits](memory-budget.md#native-body-previews).

## Backend

- `backend/src/lib.rs` loads settings, constructs the store and service, registers the gateway, starts the traffic relay and schedules recovery separately. UI tests use a memory-only backend without startup recovery.
- `backend/src/commands/` exposes typed Rust operations over borrowed state.
- `backend/src/service/` owns runtime orchestration:
  - `Service` tracks active mode, status, active agent, relay task, traffic sender, and dropped event count.
  - `Service::running_proxy_ports` checks the active HTTP agent and relay, then pairs the bound HTTP port with HTTPS from the same successful launch. `Service::mode` reports the service mode. `DroppedTrafficTelemetry::count` reads the cumulative count even after missed broadcasts. Start and mode changes reset that count.
  - `NetAgent` is the backend capture abstraction.
  - `capture` and `proxy` implement capture agents. VPN status inspection uses dedicated commands.
  - `ProxyLaunchConfig::try_from(&DaoSettings)` is the single mapping point for active proxy connection, capacity, body-capture, timeout, TLS mode, storage, and policy settings.
  - Proxy persistence pairs each live record with an opaque process-local identity before its database write, carries that identity through service relay and publication, and requires the same captured identity for engine note writes. The identity registry uses per-ID synchronization shared by runtimes that open the canonical same database path; it is not serialized or inferred from a restored row ID.
  - Rewrite, Breakpoint, Map, Throttle, and No-Cache are converted into one immutable `ProxyPolicyConfig` snapshot when the proxy starts. Policy edits require a proxy restart.
  - [Request scripts](ipc-protocol.md#native-request-scripts) use the same startup snapshot for automatic rules. A matching manual decision instead supplies the saved revision. The handler selects on the original absolute target, then runs a single script after ordinary request policies and before upstream construction. Each invocation uses a disposable QuickJS realm without a module loader, host bindings, file, process or network APIs. Only a validated result reaches the forwarder. Response policy matching retains its original inputs.
  - Breakpoint hits are coordinated by unique IDs. Pending decisions are isolated per request, expire after 60 seconds, and are aborted when the proxy runtime shuts down.
  - `service/system_proxy/` owns conflict detection, endpoint readiness and recovery. The macOS writer applies Web and Secure Web proxy settings and merges managed bypass entries with existing domains. A Proxy stop or transition out of Proxy mode first restores any managed settings under the service lock. Failed restoration blocks that operation. Host shutdown attempts restoration before disconnecting. Startup recovery only acts on a snapshot present at launch.
- `backend/src/model/traffic.rs` owns traffic DTOs, filtering, bounded session storage, list-summary projection, and optional full-detail persistence. The native inspector requests complete Proxy headers and bodies on demand.
- `backend/src/settings.rs` owns `DaoSettings` load/save.

## Workspace boundary

The backend package `qianlier` has no GPUI or Tauri dependency. The native
desktop embeds no WebView. Windows toast notifications can transitively use
`tauri-winrt-notification`. The workspace includes `proxy`, `tunnel-core`,
`tunnel-gateway`, `util`, `collections`, `util_macros`, `perf` and `trafficgen`.
The last is an offline test driver. All deterministic traffic derives from
`crates/proxy/src/fixtures.rs`.

`src/` retains a browser preview and regression tests. The residual Tauri
host cannot supply a fallback. Use a separate historical build as described
in the [release guide](release.md).

## Security boundary

The desktop title bar opens the fixed URL `https://github.com/fancy2110/qianlier`
via GPUI's system URL handler on explicit activation. Hover and render use local
assets and text. No captured, imported or configured data enters that URL.

Native file, notification, certificate, URL and system-proxy actions must
enforce their own authorization and validation. The former WebView CSP and
plugin capabilities cannot mediate Rust calls. Treat captured content and
imported files as untrusted data. Keep credentials, payloads, pairing codes
and private keys out of diagnostic logs. Record failures and surface actionable
errors. Keep subscriptions scoped to the view and ensure that closing a
window cannot create a second backend or duplicate recovery.
