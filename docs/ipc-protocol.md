# Native host and legacy IPC contracts

## Native desktop

The standalone host uses Rust calls. `desktop/src/host.rs` defines
`DesktopCommand`, `WorkspaceEvent` and the route and locale types. Dispatch
through the mounted Workspace. Subscribe to its events for navigation,
settings saves, service transitions, breakpoint IDs, notices, drop counts,
clear and successful HAR export. Do not forward sensitive payloads through
notifications. `backend/src/commands/` accepts borrowed state. Check each
operation's result and bind asynchronous detail to both ID and generation.

`Backend::revision` is a coalescing invalidation signal. It cannot represent
all service transitions or deliver a count of every packet. Capture list IDs
come from the store and identify a hot record for its lifetime. Timestamp
alone is ambiguous. The inspector retains summary fields, then reads detail
from `TrafficStore::get_by_id`. Evicted Capture rows cannot be paged back.

The workspace reads the running service mode and listener pair from
`Service`. `WorkspaceEvent::Dropped` carries the current cumulative total.
A subscription reads the current value and recovers it after broadcast lag.
Identical totals can coalesce. A reset can publish zero.

On macOS, `list_devices_with_warning` returns device rows and a separate
libpcap warning so the extension can remain selectable. Capture subscribes
before starting the worker. Only the current relay may report its exit.
EOF leads to Idle after draining. Worker errors or a failed drain lead to
Failed. See [capture lifecycle and statistics](network-extension.md#gpui-抓包与查看).

### Native sessions and HTTPS

Native [network analysis](network-analysis.md) calls the typed diagnostics
service and publishes operation errors once via the native workspace notification center. The optional
detail field `timing.network` holds monotonic offsets. Measurement and HTTP
version fields added to native list projections are skipped by serde. Frozen
WebView bindings are unchanged.

The inspector filters hot and cold summaries, counts matches and sorts
favorites and timestamps before taking 5,000 sessions. Host and optional
path headings do not consume session slots. Repeated URLs keep distinct
IDs. Folded groups count matching new IDs. Source, device, application and
inspection mode describe the recorded connection.

Only an explicit normalized host with matching ClientHello SNI and an
available certificate cache can enable HTTPS interception. The legacy
global flag grants no access. Host edits affect new CONNECT requests.
Adding the first host after starting without a cache requires a restart.
The CONNECT ID links decrypted requests via `connection_id`. A local 525
can update an earlier 200 after the client handshake fails. See the
[HTTPS design](https-mitm-design.md).

For eligible HTTP/1.1 upgrades, the 101 appears first. Captured WebSocket
frames arrive in a single update to that ID when both peers close or
forwarding ends. `ws_frames` carries ordered frames and `ws_frame` the last
one. `ws-capture-incomplete` flags interrupted capture. Opaque tunnels
provide no frames. Refreshing a selected handshake preserves annotations
and the current draft.

### Native traffic clear

The native confirmation captures `TrafficStore::clear_scope()` under the
store lock. Its scope includes all hot and cold rows across routes, generation,
publication epoch, accepted change revision, enabled snapshot/spill and pending
recovery state. `Backend::clear_traffic_if_unchanged` rechecks it under the
same store guard as clear, inside the dataset gate when storage is active.
`ScopeChanged` consumes the dialog without writing, revoking identities or
advancing the watch. A new confirmation is required. Direct unconditional
calls remain available to explicit non-dialog callers.

`Backend::clear_traffic` and `commands::traffic::clear_traffic_result` return
`ClearResult`. The inspector emits `WorkspaceEvent::ClearFinished` with the
typed receipt. `Ok(ClearCommit)` carries the new generation. Only commits
invalidate owners, advance the backend watch and cause the initiating
inspector to release drafts and emit `Cleared`. A nonempty `RecoveryCopy`
on a commit requires separate handling, never another automatic clear.

`Err(ClearFailure)` carries the unchanged generation and a stage code.
Preparation, refresh, snapshot replacement and spill without a snapshot
need no rollback. `SpillSnapshotRestored` still means clear failed.
`SpillRestoreFailed` requires manual recovery. `RecoveryCopy` distinguishes
no outstanding copy, a retained copy and failed cleanup with an I/O error
kind. Clear notices use fixed summaries. No path, traffic field, raw SQLite
diagnostic or recovery command enters the workspace event.

A retained copy can carry a process-local opaque recovery ticket. Only a
user-initiated location request may borrow the local path. On Unix this
requires the original dataset epoch, copy version and pinned regular file
identity, unchanged status time and size, and a single link. Unverifiable
locations fail closed. Each receipt describes only its own attempt. Scope
rejections never confer a ticket. The same Store can still locate an earlier
retained copy under its original ticket after a later clear. A new Store
cannot inherit it. Muting a reminder preserves the incident and locate action
in history. Clipboard diagnostics use fixed category, stage,
application code and copy status plus time and dataset generation.
Notification retries exclude pending copies, rollback failures, stale
confirmations and commits. Both the retry action and final confirmation
recheck the complete scope including any copy version.

The unit/string command adapter retains its signature. Its exceptional
committed warning explicitly says that the clear committed and must not be
repeated. Use the typed call for all state transitions. Historical engine
SQL rows and frozen WebView DTOs are unchanged.

### Native response sizes and revalidation

The proxy records the original Content-Length even when it describes a
representation that was not sent. HEAD, 1xx, 204, 205 and 304 contribute
zero body bytes to transfer totals and list summaries. Their detail explains
the protocol outcome independently of capture settings.

Plain HTTP records from one accepted socket share a generated
`metadata.connection_id`. Decrypted requests keep their parent CONNECT
ID. A historical link from a 304 requires an earlier completed GET 200 on
the same connection, source, endpoints, device and application, matching
URL including query, request headers except cache validators, and matching
Vary selectors. The request and both responses must agree on a single
strong ETag or, without If-None-Match, a valid Last-Modified date.
Missing context, replay, partial transfers, ambiguous validators and
unverifiable bodies do not qualify. Lookup checks at most four cold details.
Only the response tab reports lookup scope. Initial attempts and click
rechecks count hot candidates, cold reads, completed comparisons, missing
rows and read failures separately. A verified match takes precedence over
an earlier failed read. Incomplete checks allow an explicit in-place retry.
The link and return path identify the actual records. Evidence names the
validator type and matching fields without exposing header values. Absent
application fields do not establish a verified source application.
The selected 304 retains a Store revision and optional record instance.
Disabling the body cache advances the Store change revision when it drops
cold records. Pending reads of those records lose their revision guards.
Hot records keep their revisions and the dataset generation stays the same.
Initial lookup, explicit clicks and candidate re-reads are scoped to the
response tab, detail request, selection, dataset and editor state. A new
click or opening replay invalidates older operations even after replay closes.
The overview action to open a replay’s original shares these operation
guards, bound to the overview tab. Both a successful read and an expired
original must still belong to the same child before changing the view or
reporting an error. A missing or superseded original triggers one membership
check under the Store lock after releasing record guards. Only an original
that is still absent can produce an expiry warning. This check never opens
a replacement. Opening replay also invalidates this navigation.
Locale changes and annotation receipts behind a replay editor defer 304
formatting until exit and coalesce into one refresh. Each annotation field
settles its own draft revision independently. The returned record may update
the detail and 304 origin only while its Store revision remains current.
If a tracked save fails after advancing the 304 revision, one read checks
the same dataset and instance for the stored state after rollback. This
refresh does not assign either editor value or retry the save.
A click may re-read
the candidate once after a revision change. Another change requires a
fresh user action. Stale matches and misses cannot navigate. The return action keeps the original 304's
dataset, ID, optional instance and record revision. It checks these against
one detail read and guards that revision through adoption. Even without an
engine instance, a same-ID replacement invalidates the original revision.
A failed return leaves the earlier 200 and its drafts in place. The return
action remains available above an empty decoded body notice. No automatic
request, browser cache access or body substitution occurs. These rules use
existing fields without changing the archived DTOs.

### Native HAR files

`export_traffic_har` includes only records with Proxy source. Omitting IDs
selects the hot window. An explicit list can include current cold IDs.
Duplicates collapse, an empty list yields zero entries and an unavailable
ID fails the export. Known sensitive header values become `[redacted]`.
**Treat HAR files as sensitive.** URLs, query parameters, custom headers
and body bytes can contain credentials. Imported values are untrusted.

HAR 1.2 output uses camelCase, `redirectURL` and UTC RFC 3339 timestamps
with milliseconds. Import also accepts legacy snake_case fields and epoch
milliseconds as strings or integers. HAR connect time includes SSL.
Repeated headers survive. Binary `content.text` uses Base64 with `encoding`.
Binary `postData.text` uses the private `_encoding` field. `_omitted` and
`_truncated` distinguish absent bytes and prefixes from complete empty
bodies. Other readers may ignore these extensions. Form parameters alone
cannot reconstruct the original upload.

`import_traffic_har_file` checks the selected regular file and caps the
actual read. The string and file paths validate the entire document before
adding Proxy records and returning the imported count. Neither resolves
external references. See [HAR limits](memory-budget.md#har-replay-and-connection-buffers).

### Native request scripts

Open **Scripts → New script…**. Set an absolute HTTP(S) source URL with an
exact authority and path, e.g. `https://api.example.test/v1/*`. Only a final
`*` is a wildcard. A blank method matches all methods. The path match ignores
the query. Omit credentials, fragments and query strings from the saved scope.

Write the body of a synchronous function that receives `request`. Change the
object in place and leave the return value undefined. **Dry run** uses the
configured scope and a synthetic fixture with `page=1`. It shows bounded
before/after text without network I/O. **Save** makes the script available
for matching request breakpoints. Select **Script…**, choose a script and
confirm **Run and forward**. This uses the original request and ignores the
JSON draft. The script executes in the proxy after the hit is resolved.
The deadline and one-shot semantics of the hit still apply.

```js
request.path = "/v1/users";
request.query.set("page", "2");
request.query.append("tag", "local test");
request.headers.set("X-Debug", "local");
```

| Field | Contract |
|---|---|
| `method` | HTTP token up to 32 bytes. CONNECT and TRACE are rejected. |
| `url` | Absolute URL or use `scheme`, `host` (hostname or bracketed IPv6), `port` (empty for default), `path` and raw `search`. Use URL-encoded paths. The final origin must equal the authorized origin including explicit port. |
| `query`, `headers`, `cookies`, `form` | Use `get`, `getAll`, `set`, `append`, `delete`, `entries`. Names and values are strings. Header names ignore case. Assign an object or ordered array of string pairs for complete replacement. Untouched query/form pairs retain their raw representation during edits. Cookie edits reserialize the Cookie header. |
| `hasBodyAccess` | True for a complete editable buffer. Check it before accessing body properties. |
| `text`, `json`, `bytes` | Assign UTF-8 text, JSON, or an array of bytes / Uint8Array. JSON and byte getters return copies. Assign changes back. JSON and form writes set Content-Type. Set it explicitly for text or raw bytes if needed. |

With **Body, cookies and credentials** authorized, a JSON endpoint can use

```js
request.method = "POST";
request.cookies.set("view", "compact");
if (request.hasBodyAccess) {
  request.json = { ...request.json, page: 2 };
}
```

For a form use `request.form = [["tag", "a"], ["tag", "b"]]`.
For binary data use `request.bytes = [0, 255, 128]`.
Without permission known credential headers (including cookies) are hidden
and retained by the proxy even on header replacement. Adding them or using
credential-like query keys fails. This name filter cannot recognize arbitrary
secrets in custom fields or paths. Review all code before granting access.
A script can move visible data anywhere within its authorized origin.

**Alternate origin** fixes a different destination such as
`https://staging.example.test:8443`. This mode supplies a fresh GET to the
destination root with empty headers, query and body. Explicitly set the
desired path, method and payload in code. It cannot be combined with access
to original credentials or downgrade HTTPS to HTTP. Keep the field empty for
ordinary same-origin edits. Scripts cannot enable HTTPS inspection.

The native-only `BreakpointDecision::Script` carries a saved revision. The
backend verifies equality with the current settings and the coordinator
requires a pending request hit. The command has no legacy serialized variant.
Automatic operation is opt-in. Start or restart the proxy after enabling,
editing or disabling automatic scripts. A pause overrides all automatic
scripts. Otherwise the first match wins. Local routes, opaque tunnels and
Map Local responses bypass execution. Destination changes by earlier policies
and upgrades are unsupported. The proxy owns Host, length, content encoding,
Expect and transport headers. Compressed, unbuffered or oversized uploads
allow envelope edits only. Body edits remove stale digest fields.

The handler records the original inspection data under the ordinary capture
policy and tags success with `request-script`. Script errors stop forwarding
with HTTP 422 and a `script-<automatic position or manual>-<failure>` tag.
A numeric source line is included when available. No exception text, source,
header value or body is included in the diagnostic. A dry run previews only
the script, independent of live maps, TLS, compression and transport state.

### Native system proxy

The Rust `start_proxy` command returns `Result<(), ProxyStartError>`. The
error carries the command message and, for listener failures, the socket
address, `std::io::ErrorKind` and OS reason. These fields come from the
original bind or listen error. The status broadcast and frozen WebView
contract are unchanged.

`system_proxy_snapshot` reads diagnostics and the listener port under the
same service lock. `enable_for_listener` rechecks the displayed port.
`stop_proxy` restores managed settings before disconnecting in Proxy mode.
Leaving Proxy mode also requires successful restoration. A conflict returns
an error and retains the recovery snapshot. Capture stops skip this step.
See [macOS recovery](settings-capabilities.md#macos-system-proxy).

### Native replay

The desktop calls `replay_preview` for validation and `replay_in_generation`
for sending. The typed entry checks store generation and source availability
before preparing a request and again before recording the response.
The native error type `ReplayFailure` identifies the stage without including
request data. Only local rejection before transport proves that nothing was
sent. If response headers never arrive, verify the outcome before retrying.
An incomplete response body is a separate read failure. Complete HTTP errors
remain normal replay results. Stopping a wait does not imply delivery failure.
The `replay_request` wrapper returns a safe string on error and uses the current generation. The source is a stored Proxy ID. Replaying a child keeps
the root ID in `metadata.replay_of`. The editor allows method, URL, header
and text or Base64 body overrides. Omitted and truncated
uploads require explicit nonempty replacement bytes different from the
retained prefix. Editing the method or headers cannot bypass that check.
A complete empty body is valid. For legacy data, a missing body with positive
length or transfer encoding cannot prove completeness. Without either clue
old missing uploads cannot be identified reliably.
WS requests become ordinary HTTP GETs. The client removes transport-owned
fields and does not follow redirects.

Replay streams until EOF, counts all received bytes and retains a bounded
prefix. It records the response HTTP version, repeated headers and elapsed
time from send through the final chunk. There is no fixed overall deadline.
Cancel, discarding the selection or closing the originating window stops
pending work. Switching detail tabs keeps it running. Cancellation cannot
undo a request already received by the server. A failed read yields no
partial session. On success the command inserts once and the desktop
signals a revision. Only a still-current selection on Proxy can open the
result automatically. The workbench keeps the source selected, shows
comparisons in the second pane and limits history navigation to its thread.
Sending the original bypasses draft overrides. Both paths apply the same
validation and credential rules. Query rows edit encoded components in order,
including bare flags and empty segments. Header values preserve same-name
order across repeated rows, JSON members and arrays.

`include_sensitive_headers` defaults to false each time the editor opens.
It controls **known** credential header names and decoded query names, such
as Authorization, Cookie, X-API-Key and access_token. The list in
`backend/src/commands/proxy.rs` cannot identify arbitrary secrets. Review
custom headers, URL paths, other query parameters and body bytes before
sending or copying. URL edits and leaving the editor reset opt-in. Confirmation
shows only the destination scheme and authority. Each send or retry freezes a
fresh candidate and prompts again when opted in. Cancelling the prompt discards
that candidate and restores focus without starting network work. The clipboard action
also asks for confirmation, always filters known credentials and skips
binary bodies. `body::curl` returns a Result. Conversion failure or
cancellation leaves the clipboard unchanged. An incomplete request is rejected
before any copy prompt. The notice distinguishes a missing upload, uncertain
legacy data and a truncated prefix.

### Native device registry

The native Devices view checks the displayed pairing timestamp before revocation.
A stale confirmation returns `RegistryError::Changed` without side effects.
A write failure returns `RegistryError::Unsaved` after the runtime change. The
string command reports the restart risk. The native-only `unsaved_devices` flag
survives navigation. `retry_device_save` takes no device ID and saves the current
registry. Neither the flag nor the retry action changes the serialized protocol.

No live WebView exports exist in the standalone backend. The retained
`src/lib/types/generated/` files are frozen at `6c10f6a`. The snapshot check
and frontend builds cover the retained client only. Reintroducing a live
bridge requires its own command registration, permission review, Rust/TS
bindings and generation tests.

---

**Legacy reference only.** The following command tables, events, registration
paths, Android plugin and TypeScript instructions describe the separate
`6c10f6a` Tauri host. They do not advertise native IPC endpoints.

## Android Tunnel Plugin

The mobile validation build exposes `plugin:tunnel|start`, `plugin:tunnel|stop`, and `plugin:tunnel|status`. Each returns `TunnelStatus` with lifecycle state, permission state, packet/byte counters, IP/protocol counters, latest packet endpoints, current non-loopback device IP addresses, current device network interfaces with prefix/subnet information, and an optional error. These commands control an Android foreground `VpnService`; they do not start the desktop proxy service and the demo does not forward captured packets.

`plugin:tunnel|network_status` returns the current Android network environment without starting the VPN service. The mobile home screen calls it on startup and subscribes to the `network-status-changed` plugin event, which the Android implementation emits from `ConnectivityManager.NetworkCallback` when Wi-Fi/cellular availability or capabilities change. All mobile tunnel plugin commands exposed through the Svelte shell must be declared in `tauri-plugin-tunnel/build.rs` and included in the `tunnel:default` permission set; otherwise the WebView invoke is rejected before it reaches the Android plugin implementation.

`plugin:tunnel|start` is invoked without frontend arguments and the Rust mobile bridge supplies an automatic Android gateway payload: an empty `desktopHost` means the Android plugin chooses `10.0.2.2` on emulators and `127.0.0.1` otherwise, with `desktopPort = 9843` and no explicit `deviceId`. The Android plugin must also tolerate an omitted payload and retain the resolved start parameters across the `VpnService` permission callback. Explicit `connect` parameters continue to take precedence for LAN or paired-device flows. Gateway sockets that resolve to loopback, known emulator host aliases, or the same local subnet are treated as local control channels and are not passed through `VpnService.protect`; remote gateway sockets must still be protected successfully. When the automatic emulator host `10.0.2.2` fails, Android also tries `127.0.0.1` to support validator runs that use `adb reverse`.

The desktop exposes tunnel gateway commands for the Devices surface. Gateway
status includes the reachable host, port, paired devices, active connection
state, byte counters, and stream count. Pairing is currently a desktop-confirmed
code flow; a mobile-side code submission handshake is still required before
pairing can be fully automatic.

## Command Rules

- Commands live under `src-tauri/src/commands/`.
- Commands return `Result<T, String>` for Tauri compatibility.
- Commands should hold async mutex locks for the shortest practical scope.
- Commands may call `Service`, `TrafficStore`, or `DaoSettings`; business behavior belongs in those modules.
- Frontend callers should treat command failures as user-visible errors.

### TypeScript bindings

Command/event DTOs are mirrored to TypeScript. New DTOs **must** be generated,
not hand-written:

- Derive `ts_rs::TS` on the Rust struct/enum (with `serde(rename_all =
  "camelCase")` matching the wire format) and annotate `#[ts(export,
  export_to = "../../src/lib/types/generated/<area>.ts")]`.
- Integer fields that travel as JSON numbers need `#[ts(type = "number")]`
  (ts-rs maps `u64` to `bigint`, which does not match Tauri's JSON IPC).
- Generated files are committed under `src/lib/types/generated/`; frontends
  import from there (see `src/lib/services/deviceGateway.ts`).
- For live hosts, `./scripts/verify_ts_bindings.sh` requires actual export
  tests and fresh output in an isolated directory. Missing output or drift fails. The tunnel command DTOs are the reference pilot covering
  `TunnelDeviceDto`, `TunnelGatewayStatusDto`, `PairingSessionDto`,
  `StartTunnelGatewayInput`, and `ConfirmPairingInput`.

## Commands

| Command | Request | Response | Owner | Notes |
|---|---|---|---|---|
| `start_proxy` | none | `()` | `commands/proxy.rs` | Starts the proxy service using loaded settings. It never changes the macOS system proxy; that is controlled independently via `enable_system_proxy` / `disable_system_proxy`. |
| `stop_proxy` | none | `()` | `commands/proxy.rs` | Disconnects the proxy service. In Proxy mode it restores managed macOS system proxy settings before disconnecting; Capture stops skip this step. |
| `get_proxy_status` | none | `String` | `commands/proxy.rs` | Temporary debug shape; should become typed status DTO. |
| `breakpoint_respond` | `{ id: string, decision: BreakpointDecision }` | `()` | `commands/proxy.rs` | Resolves exactly one pending hit; rejects stale or duplicate IDs. Decisions are `forward`, `replace_and_forward`, or `abort`. |
| `copy_cert_to_downloads` | none | `String` | `commands/proxy.rs` | Returns a user-facing message. |
| `get_ca_status` | none | [`CaStatus`](../src/lib/types/generated/ca.ts) | `commands/ca.rs` | Ensures the MITM root CA exists (generates it on first use) and verifies it with `/usr/bin/security verify-cert` (macOS). `trusted=false` drives the proactive install-the-CA banner when HTTPS inspection is enabled. Non-macOS builds report `platformSupported=false`. |
| `install_ca_trust` | none | `String` | `commands/ca.rs` | macOS: generates the CA on demand, then adds and trusts the MITM root CA in the current user's **login keychain** (no elevation, no password prompt; user-scope trust settings are honoured by Safari, Chrome and WKWebView). Idempotent: it reports success when the CA is already trusted. The write is re-verified with `security verify-cert` before success is returned, and the real `security` stderr is surfaced on failure. Returns manual guidance on non-macOS platforms. |
| `replay_request` | `{ input: ReplayRequestInput }` | `TrafficRecord` | `commands/proxy.rs` | Replays source defaults or validated method/URL/header/body overrides and records `metadata.replay_of = <source id>` (plus the legacy `replay-source:<id>` tag). Header values accept either a string (`{name: value}`, the dialog form) or an array. Replaying a replay child re-anchors to the root request; the pseudo-method `WS` replays as `GET`. Sensitive headers are excluded unless explicitly enabled; Host, Content-Length, and Transfer-Encoding are always regenerated. |
| `get_traffic_records` | none | `TrafficListRecord[]` | `commands/traffic.rs` | Reads lightweight persisted/in-memory traffic summaries. Full request/response headers and bodies are intentionally omitted from the list path. |
| `get_traffic_detail` | `{ id: string }` | `TrafficRecord | null` | `commands/traffic.rs` | Proxy-id oriented; pages a cold (evicted) record back from `body_spill.db` when it is no longer resident in the hot tier. |
| `clear_traffic` | none | `()` | `commands/traffic.rs` | Clears records and selection only after required persistence writes and enabled spill-cache deletion succeed. Storage failures return an error and do not publish a cleared event; historical proxy-engine SQL rows remain retained by policy. |
| `update_traffic_notes` | `{ id: string, notes: string }` | `()` | `commands/traffic.rs` | The native detail editor uses the typed generation-aware path, which also carries the captured process-local Proxy record identity. The unchecked ID-only persistence entry point was removed. Active engine SQLite updates require the captured identity; records without an engine mirror remain store-only, and a failed or stale engine write preserves the editor draft. The identity is internal and does not change the IPC shape. |
| `filter_traffic` | `TrafficFilter` | `TrafficListRecord[]` | `commands/traffic.rs` | Applies the request filter to the current in-memory records and returns lightweight summaries. |
| `export_traffic_har` | `{ ids?: string[] \| null }` | `String` (HAR 1.2 JSON) | `commands/traffic.rs` | Serializes proxy records (optionally restricted to `ids`) to HAR; Capture/VPN records are skipped. |
| `import_traffic_har` | `{ content: string }` | `number` | `commands/traffic.rs` | Parses a HAR document, appends its entries to the store, and returns the imported count. |
| `get_settings` | none | `DaoSettings` | `commands/settings.rs` | Loads current in-memory settings. |
| `update_settings` | `{ newSettings: DaoSettings }` | `{ restart_required: boolean }` | `commands/settings.rs` | Saves settings, syncs full-persistence and the `body_spill_enabled` cold tier at runtime, and reports when an active proxy must restart before runtime fields take effect. |
| `set_network_mode` | `{ mode: NetworkMode }` | `()` | `commands/settings.rs` | Rejects mode changes while a service is active, then updates runtime and persisted settings. |
| `start_capture` | `{ device: string, filter?: string \| null, promiscuous?: boolean }` | `()` | `commands/capture.rs` | When `device` is `system-extension` it first ensures the extension/filter is activated, then starts the macOS Network Extension backend (UDS `/tmp/qianlier-packets.sock`, no BPF/`/dev/bpf`); otherwise it validates the libpcap device, applies the optional BPF expression, and uses `promiscuous` (default true) for live capture (65535-byte snaplen). Invalid devices/filters return visible errors. |
| `stop_capture` | none | `()` | `commands/capture.rs` | Disconnects current service. |
| `list_devices` | none | `{ name, description, addresses, system, active? }[]` | `commands/capture.rs` | On macOS the first entry is the `system-extension` pseudo-device (`system: true`, `active` from `NEFilterManager`); remaining entries are real libpcap interfaces. |
| `activate_system_capture` | none | `()` | `commands/capture.rs` | macOS only; two-step activation (`OSSystemExtensionRequest` then `NEFilterManager.saveToPreferences`) on the main thread. First run shows the system authorization prompt. |
| `get_system_capture_status` | none | `boolean` | `commands/capture.rs` | Whether the packet-filter system extension is currently enabled (loads NE preferences on the main thread, then reads `NEFilterManager.isEnabled`). |
| `start_vpn` | none | error | `commands/vpn.rs` | Compatibility command that explicitly reports VPN capture as unsupported; VPN is currently a read-only monitor. |
| `stop_vpn` | none | error | `commands/vpn.rs` | Compatibility command; there is no VPN capture agent to stop. |
| `get_vpn_status` | none | `VpnStatus` | `commands/vpn.rs` | Read-only macOS system tunnel scan. It does not claim packet capture or measured throughput. |
| `get_system_proxy_status` | none | `SystemProxyStatus` | `commands/system_proxy.rs` | Lists enabled macOS network services, the currently Qianlier-managed proxy state, and backend diagnostics. |
| `enable_system_proxy` | `{ service: string }` | `SystemProxyStatus` | `commands/system_proxy.rs` | Verifies local proxy ports, rejects competing PAC, SOCKS and automatic proxy discovery modes, snapshots state, and sets Web/Secure Web Proxy for one explicitly selected service. Preserves the user's bypass domains and adds loopback entries (`127.0.0.1`, `localhost`, `::1`, `*.local`, `169.254/16`). |
| `disable_system_proxy` | none | `()` | `commands/system_proxy.rs` | Conflict-checks and restores the saved proxy snapshot. |
| `get_tunnel_gateway_status` | none | `TunnelGatewayStatus` | `commands/tunnel.rs` | Returns derived gateway state, reachable endpoint, and paired device summaries. |
| `get_local_lan_ip` | none | `string \| null` | `commands/tunnel.rs` | Best-effort primary LAN IPv4 of this machine: enumerates usable real-interface IPv4 addresses (filtering loopback, link-local, unspecified, multicast and broadcast addresses, ranking virtual/tunnel interfaces last) and falls back to OS route lookup via an unconnected UDP socket (no traffic sent), used to build the device cert URL/QR. `null` when offline/loopback-only. |
| `start_tunnel_gateway` | `{ input: { host: string, port: number } }` | `TunnelGatewayStatus` | `commands/tunnel.rs` | Applies the requested bind policy while idle, starts the desktop gateway, and returns an error on invalid bind or startup failure. |
| `stop_tunnel_gateway` | none | `TunnelGatewayStatus` | `commands/tunnel.rs` | Stops the desktop gateway and returns updated status. |
| `start_tunnel_pairing` | none | `PairingSession` | `commands/tunnel.rs` | Creates a one-time 6-digit pairing code while the gateway is listening. |
| `confirm_tunnel_pairing` | `{ input: { code: string, deviceId: string, deviceName: string, publicKeyHex?: string } }` | `TunnelDevice` | `commands/tunnel.rs` | Consumes a valid pairing code and authorizes the device. |
| `revoke_tunnel_device` | `{ deviceId: string }` | `()` | `commands/tunnel.rs` | Removes authorization, sessions and reconnect tokens. Reports a save failure even though the runtime revocation remains in effect. |

## Events

| Event | Payload | Producer | Consumer | Status |
|---|---|---|---|---|
| `traffic-record` | `TrafficRecord` | setup/service relay | `trafficStore.startListening()` | Active target pattern. |
| `service-status-changed` | `ServiceStatus` | service status channel | `serviceStore.startListening()` | Active target pattern. |
| `traffic-dropped` | `{ count: number }` | shared service/Tauri relay telemetry | `serviceStore` / `StatusBar` | Active; cumulative per capture run and reset on start or mode change. |
| `breakpoint-hit` | `BreakpointHit` | proxy breakpoint coordinator | `BreakpointDialog` | Includes unique hit/rule IDs, phase, and editable method, URL, status, headers, and body. |
| `proxy-notice` | `ProxyNotice` (tagged `kind`; `client_certificate_untrusted { host, client, reason }`) | proxy MITM handshake classifier → service/setup relay | `certNotice` store → `CertNoticeHost` banner | Emitted when a TLS client rejects the proxy CA (e.g. `UnknownCA`); benign disconnects (reset/EOF/timeout) are suppressed. Guides the user to install the root CA. |

Event names should stay kebab-case and domain-prefixed when the domain is not obvious.

## DTO Conventions

- Rust serialized enums use serde tags or snake_case field names.
- TypeScript interfaces in `src/lib/types/` are the frontend contract mirror.
- New DTOs should be added to both Rust and TypeScript in the same task.
- Avoid exposing raw engine types directly when the UI only needs summaries.

### Policy Rules

`DaoSettings` owns the canonical IPC and persistence shape for Rewrite, Breakpoint, and Map rules. Every rule has a stable `id`, editable `name`, `url_pattern`, optional HTTP `method`, and `enabled` state. Rewrite actions use an internally tagged `{ type: "snake_case", ...fields }` union; breakpoint phases are `request | response`; map types are `local | remote`. Proxy engine rule types remain internal and are populated through an explicit conversion layer.

Policy edits are restart-required while a proxy is active. On startup, the backend converts all enabled rules plus Throttle and No-Cache settings into a single proxy-engine policy snapshot.

### Capture Records

Capture `RawTraffic` carries `raw_bytes`, `captured_length`, `truncated`, and ordered `ProtocolLayer[]`. Every layer and field uses byte `offset` and `length` into `raw_bytes`; the protocol tree and Hex selection must use that shared coordinate system. IPC bytes are capped at 16 KiB while `size` retains the original packet length. The first parser tier covers Ethernet, IPv4, IPv6, TCP, UDP, ICMP, and ICMPv6 and labels malformed or unknown packets without indexing beyond captured data.

### Traffic List Records

`get_traffic_records` and `filter_traffic` return `TrafficListRecord`, a
summary DTO shaped for the session list. Proxy summaries include ID, method,
URL/path/host, status, TLS flag, duration, response size, source metadata,
GraphQL operation label, and `replayOf` (origin id for replay children, which
the frontend nests under the origin thread). They must not include full request
or response headers, body records, timing phase detail, complete metadata, or
WebSocket payload bytes. The detail inspector loads those fields lazily through
`get_traffic_detail` for the selected record.

### Tunnel Gateway DTOs

`TunnelGatewayStatus.state` is `idle | starting | listening | pairing |
connected | stopping | failed`. The command layer derives `pairing` from active
unexpired pairing sessions and `connected` from active tunnel sessions, even
though the service base state remains `listening`.

Tunnel-originated proxy records use `metadata.source = "tunnel"` and may include
`device_id`, `device_name`, `connection_id`, `tunnel_type`, and
`inspection_mode`. The frontend summary mapper must preserve these fields so
session rows can display tunnel and inspection badges.

### System Proxy DTOs

`SystemProxyStatus.services` contains enabled macOS network service names.
`managed` is present when an active service currently points at the configured
Qianlier HTTP/HTTPS loopback endpoints. `managed.web` and `managed.secure_web`
describe those endpoints, while `managed.environment` reports PAC, SOCKS,
auto-discovery, and bypass configuration. The diagnostics object additionally
exposes `competing_proxy`, `external_conflict`, `recovery_stale`, and
`endpoint_ready` (a live TCP probe of both configured loopback listener ports).
`diagnostics.backend` is the production writer currently used by the manager;
`diagnostics.native_read_available` indicates whether the SystemConfiguration
read-only adapter can be initialized on this machine.

## Error Shape

Current commands return `String` errors. The target contract is:

```ts
interface CommandError {
  code: string;
  message: string;
  recoverable: boolean;
}
```

Until this is implemented, command callers must still display or store the returned error string.

## Known Protocol Gaps

- HAR export is currently frontend-local. It should gain a native save/export
  command if the app needs filesystem permissions, auditability, or multi-record
  export.
- `get_proxy_status` should return typed `ServiceStatus` instead of a formatted debug string.
