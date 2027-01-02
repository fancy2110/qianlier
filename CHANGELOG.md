# Changelog

All notable changes to Qianlier are documented here. Format follows
[Keep a Changelog](https://keepachangelog.com/); versions are tagged on `main`.

## [Unreleased]

- Shape long host titles to preserve same-level identifying fragments while keeping the canonical host available for accessibility, hover, selection and details.

- Disable View → Toggle Tree/List and its shortcut outside the Proxy sessions list. The menu explains where to use it.

- Keep rewrite action values and their focus rings fully visible when using Tab or Shift+Tab. The form scrolls only as far as needed.

- Return from an expired load report to its notification title, or to the history heading if the entry was removed. Escape closes history and returns to the bell without clearing active failures.

- Discard pending history results for cold sessions removed when body caching is turned off. Keep surviving hot sessions and their drafts in place.

- Keep notification history within 32 entries during repeated clear failures. Browse and verify each retained copy separately, even after muting the reminder.

- Keep the latest saved notes, tags and 304 history link when saves finish out of order. A failed database commit preserves unsaved edits while refreshing the stored response revision.

- Report an original session that expires while opening it from the overview. Keep the replay child and its draft selected, and suppress a stale warning if the original has returned.

- Preserve each failed clear’s private copy separately across later clears. Muting a reminder keeps its original location check available in notification history.

- Show how many 304 history candidates were checked, missing or unreadable and whether others remain unchecked. Retry an incomplete lookup in place and review the matched IDs and evidence before returning to the original response.

- Defer 304 history refreshes while editing a replay. A changing earlier response gets one automatic recheck per click before another user action is needed.

- Keep the current replay editor and draft when a delayed “Open original session” action finishes after leaving the overview or opening replay.

- Keep clear failures and pending private copies visible across views. Review their impact, copy safe diagnostics or check the local copy location before quitting. Eligible retries require an unchanged scope and fresh confirmation.

- Keep the earlier 200 and its drafts open if the original 304 can no longer be verified. The return button also stays visible when a compressed response decodes to an empty body.

- Keep a replay draft and its focus when an earlier 304 history lookup finishes. Stale history clicks and failed rechecks cannot replace a newer action.

- Require fresh confirmation when shared sessions or packets change before a clear can commit, including hidden arrivals and same-ID updates.

- Keep cold session details accessible when clear rolls back. If a private recovery copy remains after clear commits, retire the cleared sessions and report the residual copy without repeating the clear.

- Keep sessions, selection, drafts and record identities intact when clearing fails. If snapshot rollback also fails, avoid retrying the clear and secure the private copy for manual recovery before quitting.

- Improve conditional 304 history lookup within the four-cold-candidate limit by skipping summaries whose existing source-app ID or name projection conflicts with the current request, while retaining the full matcher for every selected detail.

- Restore the selected Proxy session, detail tab, and list and body scroll positions after visiting another route when the same traffic dataset is still active. Looking up a replay's original session now keeps the child selected and reports a recoverable error when the source has expired.

- Keep Proxy and Capture contexts independently across route changes in the same traffic dataset. Restore their selected record, query and filters, list and packet detail position, drafts, and visible focus; discard saved contexts when the dataset generation changes.

- Defer session snapshot persistence for tracked annotation saves until the engine SQLite transaction commits, so a failed commit cannot leave transient notes or tags in the restored session.

- Track note and tag editor changes by dataset and record instance as they happen, so a late save receipt cannot displace a new same-ID record's unsaved edits after clearing traffic.

- Keep WebSocket details while selecting WebSocket records, reset per-record paging and location, show recorded frame counts with direction/type/bytes including zero-byte frames, and return to Response for known HTTP records while preserving manual explanations.

- Open completed load reports from notification history at a stable, readable report heading; the first Tab and layered Escape return through the originating notification item without activating load-test controls.

- Add a native HAR export scope decision for current matching Proxy sessions, all exportable Proxy sessions, and context-menu targets. Show hidden session and favorite counts before file selection, warn about sensitive request data, and reject stale or empty snapshots.

- Show whether saved HTTPS inspection hosts match the running proxy, and distinguish unrelated pending restarts.
- Use a neutral selected-row surface while preserving keyboard focus separately, and make folded CONNECT groups keep visible host context, exact shared status codes, distinct `×N` counts, and localized accessible names with a visible dial-failure cue.
- Reveal a device row when keyboard focus reaches its revoke action, keeping the full device identity and action visible without moving an already visible row. Label online device counts as current sessions and active streams with singular and plural English copy; keep offline counts as an em dash.
- Redesign the Proxy detail Overview tab as structured `DescriptionList` cards: summary (status badge, duration jump, sizes, protocol, inspection disposition), connection (source, addresses, encryption, copyable connection ID with hover details), device/app attribution, and tags/notes with edit jumps. Diagnostic headers or native tunnel failures show a top Alert linking to the SSL tab; the full metadata JSON stays available in a collapsed fallback. Replace the SSL tab raw dump with TLS-specific facts and copyable diagnostic headers with explicit missing markers, and turn the TLS passthrough notice into a compact icon header with a `ListenerState` switch (new-connection-only behavior and `ssl-feedback` preserved).
- Redesign proxy session rows as full-width flat compact rows (26/28 unit, shared group/leaf height, reserved selection edge, tighter indentation) with icon-only status/TLS/content states from the shared status table, compact method plus exact status code, width-budgeted tail clusters, context-aware path shortening that preserves ports, domain tails and path tails, and accessible row/group names. CONNECT and pass-through rows show `host:port` without TLS text placeholders; the group listening switch is an icon toggle with localized `ListenerState` readout, tooltip and independent hit area. Capture rows and list behavior remain unchanged.
- Add a shared pure status classification table for native CONNECT stages, HTTP responses, content evidence, and per-host listener readouts, with embedded offline icon mappings and a per-page text-to-icon audit plus narrow-column width budgets in `docs/design/icons.md`. Hot and cold session summaries share the native stage mapping; serialized list DTOs are unchanged.
- Project the session tree without changing stored sessions: path grouping is on by default (still toggleable), and finished native CONNECT sessions aggregate in the tree only into stable per-host/port/terminal-state/source/device/app/favorite buckets. List mode remains a per-row timeline; bucket ×N counts distinct IDs in the current 5,000-session window with a start-time range, a single member stays an ordinary row, and error buckets expose only a common failure stage. Host, path and tunnel keys are typed and shared by grouping, cleanup, keyboard navigation and reveal; tunnel buckets default folded with remembered explicit expansion, and only genuinely new IDs raise the fold badge. Tree bucket states and failure stages use the shared status table, so list rows, tree buckets and accessible names classify the same native evidence.
- Fix generated HTTPS leaf certificates for strict clients: add the required `serverAuth` extended key usage and `digitalSignature` key usage, renew cached leaves within one day of expiry, and reuse the existing root CA across restarts. Record bounded CONNECT handshake diagnostics (SNI match result, offered/selected ALPN, stable TLS failure reason, truncated error) on the existing CONNECT row, serve HTTP/2 only when ALPN negotiated `h2`, and classify resets, EOF, timeouts and ALPN mismatch as traffic diagnostics rather than certificate rejection notices.
- Aggregate TLS client-rejection notices by canonical host, normalized reason and reliable client IP (excluding ephemeral ports and localized copy). A 60-second window shows one alert with a live count and last-seen time; continued failures do not re-popup a dismissed card, take focus or reset read state, while expiry, proxy restart or recovery starts a new window. Cards and bells omit hosts and addresses; details locate the canonical host, client scope and reason, including `CertificateExpired`, `CertificateRevoked` and `UnsupportedCertificate`. Every CONNECT traffic record stays separate.

- Show regular proxy and VPN proxy together in the Devices list area, and list all usable LAN IPv4 addresses while the tunnel gateway is listening. The regular proxy card shows the running HTTP proxy address and port for each LAN address with copy feedback, explains how to start the proxy when stopped, and links to the public root certificate and its download QR code. `get_local_lan_ip` now prefers real LAN interfaces before falling back to route detection.

- Fix HTTP/2 decrypted requests to TLS origins that only speak HTTP/1.1: the upstream client now lets ALPN choose the protocol instead of forcing h2, avoiding 502 responses for allowlisted HTTPS hosts. Reject a second proxy instance binding the same HTTP/HTTPS port instead of sharing it with `SO_REUSEPORT`, and add `scripts/verify_phone_proxy.sh` to verify LAN HTTP/HTTPS proxy responses, session capture and `/cert` trust chain from a simulated phone.

- Mark TLS passthrough sessions as not decrypted in the session list and detail panel, with no URL, request or response content, and offer a one-click entry to add the target host to the HTTPS decryption allowlist. The entry uses the same normalized, deduplicated `ssl_proxying_hosts` store as Settings, disables IPv6 literals that cannot match TLS SNI and reports whether the change applies to new connections or needs a proxy restart; existing sessions keep their passthrough mode.

- Use neutral rounded gray backgrounds for selected states across the desktop app instead of blue borders and blue highlights. Selection remains distinct from hover and keyboard focus in both light and dark themes; primary actions, links, status indicators and diff highlighting keep their blue accents.

- Keep the global proxy start/stop and system proxy controls in the title bar across every primary route instead of only Proxy. Capture keeps its own capture control in the toolbar, while the title bar always starts or stops the proxy; replay still shows only appearance and notification controls.

- Use icon-only back buttons with localized tooltips and accessible labels across device diagnostics, pairing certificates, Proxy tools, replay history and kept drafts.

- Make the public root certificate link selectable and copyable with inline "Copied" feedback, and show its QR code by default in the certificate card and in the pairing certificate view.

- Move API stats, DNS lookup and load test from the title bar into a Tools
  section of the navigation rail. Selecting a tool opens it in the Proxy pane
  and selecting it again, or selecting Proxy, returns to sessions. Active rail
  entries use a neutral rounded background, and tool toolbars keep only the
  session back action.

- Detect macOS automatic proxy discovery as a competing system-proxy mode and
  show inline failures and actionable errors when `networksetup` is denied or
  fails. Reject system-proxy writes explicitly in the sandboxed App Store build.

- Warn that a replay may have been processed when no response arrives. Distinguish local rejection, incomplete responses and stopping a wait.

- Label the previous or selected replay and its destination while a new request is pending.

- Keep replay Hex bytes and ASCII clear of the vertical scrollbar and use the singular English field label for one entry.

- Show the actual method, destination and credential choice throughout replay and retry. Reserve space for Hex scrollbars and response tools, and keep the active settings tab marked independently of focus.

- Show a replay failure next to its retry action and keep one entry in notification history. Retry the failed snapshot with a fresh credential decision. Keep headers, sizes and empty states outside source lines.
- Keep host and port visible in session rows. Expand the selected target in detail and use consistent field and selection styling across native editors.

- Keep system proxy and start/stop as equal, icon-only controls. Show localized help on hover or keyboard focus and use a neutral stop icon.

- Refine light and dark desktop themes, session density, source guides and keyboard focus. Edit ordered replay fields in a table and control format and wrapping together in each preview. Keep the current draft and caret when changing appearance.


- Distinguish empty DNS answers from invalid names, phase coverage from whole-group error rates, and manual load stops from error protection. Use outlined tracks for overlapping time spans.
- Add proxy timing waterfalls, API statistics with effective ports and adjacent time windows, captured and live DNS details, upstream Server-Timing, and a guarded single-target HTTP/1 load test for authorized local or private endpoints.

- Open the main window at 1220×790 points and enforce an 880×540 content minimum during creation, resizing and restoration. Keep valid saved positions and sizes.
- Edit replay requests alongside their responses. Keep per-source drafts in memory, preserve repeated query and header values, compare related results and retry without losing edits. Confirm credentials on every send. Cancellation restores focus and sends nothing when confirmation is still pending.

- Show desktop errors in persistent GPUI Kit notifications that clear toolbars and focused inputs. Review errors and retry from the title bar bell. Unsaved device revocations stay visible even if you leave Devices before saving finishes.

- Wrap long request and response source lines to fit the inspector. Turn wrapping off to scroll horizontally with a visible scrollbar or use Home and End in the focused body.

- Explain 304 and other bodyless HTTP responses, count only transferred body bytes and link verified earlier 200 captures. Preview request and response source, forms, compressed text, static SVG and animated GIF, WebP and PNG in the native inspector.

## [0.3.2](docs/release-0.3.2.zh.md) - 2026-12-25

- Adapt the Proxy session toolbar to its pane width, group search and filters, and show matching session counts. Use a neutral stop square and a separate system proxy icon with confirmed status and recovery hints.

- Keep the desktop Proxy start and stop control the same size throughout each action. Ignore stale listener checks during startup and keep real failures in the footer with expandable details and recovery steps.

- Restore the Qianlier application icon in Finder and the Dock by bundling and sealing the multi-size artwork in the native app across macOS channels.
- Add an Apple Silicon drag-install DMG and app tarball with macOS SHA-256 checksums. Keep the existing ZIP for ad hoc candidate checks.
- Add an owner-only manual macOS draft workflow. It requires Developer ID Application signing, notarization, stapling and Gatekeeper checks for both the app and disk image. Publication remains manual.

## [0.3.1](docs/release-0.3.1.zh.md) - 2026-12-24

- Starting with 0.3.1, macOS supports Apple Silicon only. Ship one arm64 ZIP with a SHA-256 checksum. Linux and Windows retain their x86_64 builds.
- Seal the public macOS app with an ad hoc signature after assembly. Verify the unpacked bundle, executable mode, arm64-only architecture, system dependencies and native version. Developer ID signing and notarization remain pending.

## [0.3.0] - 2026-12-24

- Print the native desktop version with `--version` before starting GPUI, opening settings or touching the network. The desktop and backend now share the workspace release version.

- Verify the arm64 GPUI host, packet system extension and expanded installer on a macOS 26 runner targeting macOS 15. The owner-dispatched Mac App Store check verifies Apple’s macOS provisioning and Mac Installer Distribution policies, signing requirements and embedded XAR signer certificate without uploading signed artifacts.
- Build and preview Proxy filters with independent AND/OR keyword groups, reuse saved filters after restarting, and undo a filter change without losing the selected request’s draft.
- Keep devices, favorites and a confirmed, library-wide clear action visible in both session layouts. Clearing includes hidden records and packets and leaves collection running.
- Use play and stop icons in the desktop toolbar. Show the local Proxy endpoint and network service picker in the footer, distinguish pending ports and keep recovery available after a failed restore.

- Update the git2 test dependency to 0.22.0 to address RUSTSEC-2026-0706.
- Keep listening status visible across workspaces, free space for packet inspection on small windows and align device traffic totals and certificate actions.
- Group rule creation commands and keep breakpoint decisions available when the intercepted message is collapsed.
- Separate device authorization from live tunnel status, show one QR code at a time, and keep the current pairing draft and deadline while viewing the public certificate.
- Ask before stopping the tunnel gateway and make expired pairings, offline devices and unsaved revocations easier to act on.
- Give common desktop actions larger icon buttons, keep list and tree views directly selectable, and use short labels for actions that need more context.
- Skip routine save confirmations for settings, rules, tags and notes while keeping errors and restart guidance.
- Save scoped JavaScript request edits in the native Scripts page, preview them offline, apply one at a request breakpoint or opt into automatic execution on proxy restart. Credential access and alternate destinations require confirmation. Compare changes alongside the editor or switch to preview in short windows. Review the script revision and permissions before allowing access or forwarding a paused request.

- Upgrade the native desktop to GPUI Kit 1.1.0 and GPUI 0.3.0, await window creation before installing system integrations and pin Rust/Cargo 1.100.1 for builds and CI.
- Fix the macOS Start shortcut (⌘Return), prevent it from starting capture during text composition and keep menu commands disabled when unavailable.

- Keep desktop navigation and title bars aligned across routes, with clearer focus, selection and switch states in both themes.
- Group Proxy list and tree controls, streamline detail tabs and give response bodies more space.
- Align Capture counters and packet columns and highlight matching protocol fields and bytes across the split view.
- Keep rule actions and editors accessible in compact windows and clarify breakpoint, script, device, VPN and settings controls.
- Reduce memory use when saving and reopening large sessions and preserve the previous snapshot if saving fails.
- Save one session snapshot per HAR import when full persistence is enabled. Live records still save immediately.
- Reject oversized Network Extension frames before reading the payload and keep accepting new connections.
- Apply BPF filters to offline captures and skip transport decoding for noninitial IPv4 fragments.
- Link the macOS NetworkExtension framework, check the configured packet provider and report when activation requires a restart.
- Preserve occupied capture sockets and reconnect the Swift packet sender without replaying packets from stopped sessions. Raise the standalone extension’s default build number to 4.
- Request XML entitlements when verifying signed macOS apps and their Network Extensions.

- Deduplicate explicit HAR selections and reject missing records instead of exporting incomplete results.
- Bound WebSocket frame previews and identify continuation frames.
- Show upstream dial failures separately from TLS rejection after CONNECT.
- Refresh the selected tunnel when its handshake ends without replacing unsaved annotations.
- Link decrypted requests to the original CONNECT session and preserve the destination port.
- Explain client certificate rejection and the scope of root trust.
- Keep selected and focused bytes visible while hovering or pressing Hex and ASCII cells.
- Show malformed or truncated TCP headers and respect the TCP data offset.

- Import and export HAR 1.2 with repeated headers, timestamps and retained text or binary bodies. Files are limited to 64 MiB and 5,000 entries. Exports mask known sensitive headers. URLs and bodies may still contain secrets.
- Use packet timestamps and link types from the capture source. Report interface errors, failed reads and pending deliveries on stop. Show an unknown TLS / QUIC share when packet labels are incomplete.
- Cancel a replay while waiting for headers or streaming the response. Completed replays preserve repeated headers and measure duration and bytes through the last chunk.
- Refresh Settings and Rules from current saved values after overlapping edits. Keep unsaved drafts available after a failed write.

- Replace direct Chrono use with the existing time crate while preserving UTC timestamps, saved device records and pairing confirmations.

- Update SQLite, tunnel, URL, JSON and other audited dependencies. Use Rustls for PEM loading, inherit the workspace license in the desktop crate and remove advisory exceptions. CI checks the locked dependency graph with all features enabled.

- Use separate standard and Retina artwork to keep the macOS menu bar icon sharp across displays.

- Group desktop settings by when they apply. Keep rule actions reachable on narrow windows, show the breakpoint countdown and confirm aborts. Review readonly scripts, pairing and VPN status in focused views. Capture separates display search from BPF and shows captured bytes beside wire length.

- Require an exact HTTPS host entry and matching SNI before decryption. Older global settings cannot enable interception. Manage hosts in Settings or from a session and see when a restart is needed.
- Switch between a list, host groups and optional path levels. See new arrivals under folded headings, filter hot and cold sessions by tags, sort by time and identify local applications on wildcard listeners.
- Record bounded WebSocket frames for negotiated HTTP/1.1 upgrades on visible traffic. Update the same handshake once both sides close or forwarding ends. Opaque tunnels stay private.

- Keep the selected Proxy session in view while scrolling, grouping or filtering. Open Response first, expand full headers on demand and use Shift–Command–F to find text in the body. Session and request menus keep less frequent commands within keyboard reach. Filter by status or method beside the list, open Advanced for saved scopes, and distinguish same-name devices by ID.

- Keep Proxy filters beside session search. Select connected devices by ID, retain disconnected selections and clear the full query in one action. Show request actions and body sizes once, with routine feedback in place.
- Control the macOS system proxy separately from the listener. Confirm the service and live HTTP port, and restore managed settings before stopping or leaving Proxy mode. Keep recovery data on conflicts.
- Open the project repository from the GitHub icon beside the desktop language switch.

- Show differences immediately after sending a replay when the original is still in memory. Keep comparisons open across sibling navigation without reading a cold original.

- Make the native GPUI Kit desktop the default for development, builds and startup. Keep the historical Svelte preview under explicit web scripts. Legacy Tauri packaging stays outside the native release path.

- Resolve selected GraphQL operations across definitions, restore JSON depth and search boundaries, bound image previews, and distinguish omitted, partial and empty bodies.

- Target Proxy row actions at the clicked session, keep the selected scope when clearing quick filters, and support wildcard and anchored searches. Show when the inspected session sits outside the current list.

- Open replay children without reading the original payload. Compare on demand and return to the same replay from its original request.

- Keep captured size and search matches visible while freeing another line for the response on short displays.

- Star Proxy sessions from the row, context menu or request header and filter to favorites. The standalone desktop keeps only their IDs in local preferences.

- Show the current device and source filters in Proxy. Keep the return arrow, host, response modes and body visible in short windows with collapsible HTTP headers.

- Separate the selected request and its actions from underlined detail tabs. Display HTTP headers alongside a searchable monospace body with independent virtual scrolling.

- Align Proxy sessions and seven Capture columns, restore quick status filters and add keyboard selection to both virtual lists.

- Give route panels the actual remaining window area so compact layouts can manage their own scrolling.

- Embed workbench icons for offline and sandboxed windows and register the full Kit icon catalog in the desktop app.

- Place packet decoding below the Capture list with a resizable split and a single service control beside interface and BPF settings.

- Count filtered Capture packets and the TLS/QUIC subset before viewport and display limits.

- Restore the desktop title bar, icon navigation, service indicators and compact light and dark workbench themes.

- Inspect bounded JSON, raster images and GraphQL data. Navigate matches across pages, discard stale results and release capture snapshots before filtering.

- Simplify fixed-width Capture byte buttons while retaining Hex and ASCII selection, copy actions and accessible labels.

- Block replay and cURL copies of incomplete uploads until a valid replacement is supplied for replay. Keep the clipboard intact and explain missing or truncated data.

- Keep response breakpoints pending until validation succeeds. Forward binary and oversized data unchanged unless a rule explicitly sets the body.

- Distinguish omitted uploads from empty bodies and preserve original binary response bytes on breakpoint Forward. Disable replacement for response hits without editable text and clear drafts on each new hit.

- Edit Proxy replays and compare children with the root. Replay stops at redirects and filters known credentials by default. Review custom headers, paths and bodies before sending or confirming a cURL copy.

- Keep complete HTTP uploads and echoes independent of the capture cap. Report original buffered sizes and stream oversized incoming bodies.

- Enforce hot count and byte limits after restore and in-place updates. Only the newest record can exceed the byte limit alone.

- Separate native desktop ownership, local verification and release evidence from the historical WebView host and document remaining differences.

- Filter Proxy sessions by source, device, app, method, status family and protocol. Save named scopes in the window, see TLS and source metadata, and keep the session count stable on collapse.

- Share one desktop shutdown path across quit and event-loop return. Check small saved windows, missing displays and delayed recovery in headless tests.

- Restore the 480×320 desktop minimum, compact navigation and inspector controls, remember language and theme, and show live listeners and cumulative traffic loss across routes.

- Expose the live HTTP and HTTPS listener pair, service mode and cumulative dropped record count to native views. System proxy routing is unchanged.

- Devices warns when authorization changes cannot be saved. Revocation still closes active tunnels and blocks reconnection. Retry saving before quitting to prevent old grants from returning on restart.

- Show stored WebSocket frames in bounded pages with direction, opcode, byte count, UTF-8 and hex previews. Live relay frame collection remains unavailable.

- Run the native verification ladder from pre-push, selecting the frozen frontend snapshot or live ts-rs generation from locked workspace metadata. Document unsigned bundle and Network Extension limits.

- Default fixture gateways to loopback and check that late disconnects preserve newer sessions. Production gateway activation is unchanged.

- Manage the device gateway, pair and revoke devices, export a public certificate and inspect read-only VPN diagnostics in the native desktop.

- Keep one-way tunnel transfers alive while data is flowing in either direction.

- Device certificate links use the active HTTP listener and a validated public PEM. Export rechecks the displayed certificate and refuses to overwrite existing files.

- VPN diagnostics distinguish an empty tunnel list from an unavailable or failed macOS command.

- Isolate tunnel streams by connection, report live device totals and wait for gateway shutdown. Revocation closes the device’s tunnels while ordinary disconnects preserve authorization. Canceling a pending code leaves other pairings intact.

- Avoid copying full captured packets, protocol trees and WebSocket frames while refreshing Inspector rows.

- Show the latest host-specific SSL outcome inline. Rules and Settings share the pending restart state across routes, including edits made before either page opens.

- Integrate native settings, certificate and service controls. Both system proxy slots require this instance’s running HTTP listener. An unrelated notification no longer ends an in-flight save.

- Report when adding the first SSL host requires a proxy restart. The Inspector distinguishes saved rules, active inspection for new connections and global policy overrides.

- Disable caching of /cert setup and failure responses as well as downloads. Exercise path replacement, redaction and an ordered session-stream check.

- Integrate breakpoint and rewrite editors and the read-only Scripts page. A single decision queue stays active across navigation, including during rule edits.

- Protect /cert downloads with bounded single-certificate validation. Missing CAs still show setup instructions, and unsafe or malformed files return a generic error.

- Wire Capture device and filter controls to the Inspector, with request-scoped packet highlights and a shared toolbar and menu startup check. Stop stays available after interface loss.

- Connect native menus, tray, notifications and window restoration to the standalone GPUI host. Single-instance locking remains opt-in and shortcuts are application-local.

- System proxy diagnostics now target the selected network service. Enablement saves recovery data before writing and checks for outside changes. Failed rollback retains the recovery file.

- Added a read-only HTTP port query for device certificate links. It reflects the active proxy runtime through settings changes and restarts.

- The close action still closes a sole inspector after focus loss and avoids choosing between inactive windows.

- Fixed a startup panic when registering the standalone close and quit actions. macOS uses Command and other platforms use Control. Shutdown logs record the result of proxy recovery.

- Added shared menu commands for start and stop, search, host grouping, replay and certificate guidance. HAR export reports the saved path only after a successful write. Request and response views now copy headers, text or hex.

- Opening Capture in an unsupported macOS host keeps ordinary interfaces available and marks the system extension unavailable. Activation fails before requesting approval if the filter manager is absent.

- Breakpoint controls verify the rendered hit and proxy relay lifetime. Expired and duplicate hits are ignored and overflow aborts the new request.

- The inspector retains only packet summaries, displays UTC and original bytes, and disables start or stop during transitions. The standalone window supports close and quit keys. Single-record HAR export includes spilled sessions and saved annotations refresh immediately.

- Editing DNS spoof rules now flags the running proxy for restart. Restoring the active rules clears the flag.

- Recover sessions from the early macOS ~/.config/zed directory and pre-tunnel records. Upgrade older SQLite traffic tables before indexing them.

- Mode and per-host SSL edits now surface save failures before changing shared settings or the running service.

- Give captured packets stable, distinct detail IDs even when timestamps match or the traffic store is cleared.

- Add a mountable inspector with virtual sessions, body views, JSON navigation, HAR, replay, notes, tags and breakpoint decisions.

- Merge settings edits into the latest snapshot and propagate validation, save and restart results.

- Support editing tags alongside notes for resident and spilled proxy sessions.

- Move the inspector, tunnel, capture and recovery lifecycle into a Rust library shared with the desktop.

- Start the native GPUI desktop workspace with seven destinations and light and dark themes.

## [0.2.0] - 2026-11-07

### Added

- **Linux, Windows, and macOS builds**: the release pipeline now produces
  installers for all three desktop platforms from one tag push — macOS
  universal `.dmg` (Apple Silicon + Intel, signed and notarized when the
  `APPLE_*` secrets are present), Linux `.AppImage`/`.deb`, and Windows
  `.msi`/NSIS `.exe`. The GitHub Actions matrix (`macos-15`, `ubuntu-22.04`,
  `windows-latest`) installs the Tauri Linux packages, `libpcap`, and the
  Npcap SDK where each build needs them.
- **Windows CI check job**: `cargo check --workspace --all-targets` now also
  runs on `windows-latest`, so Windows-only compile breakage is caught before
  a release tag instead of during it.
- **macOS signing and notarization**: the release job forwards the
  `APPLE_*` secrets (certificate, signing identity, notarization account) to
  `tauri-action`, which signs the universal app with the hardened runtime and
  notarizes the DMG. Windows and Linux artifacts are unsigned by design.

### Documented

- `docs/release-macos.md` becomes `docs/release.md` and documents the
  three-platform matrix, per-platform artifacts, required secrets, and the
  local build commands.

## [0.1.0] - 2026-10-22

### Added

- **Root-CA download for LAN devices (`GET /cert`)**: the manual device setup
  flow (device → Wi-Fi HTTP proxy → `http://<mac-lan-ip>:<port>/cert`) pointed
  at an endpoint that did not exist. The proxy listener now answers requests
  addressed to itself — `/cert` returns the existing root CA as
  `application/x-x509-ca-cert`, any other path returns a landing page — using
  the connection's concrete local address, and keeps these local endpoints out
  of the captured session list. The Devices route also reads the proxy port
  from Settings instead of hardcoding `8080`.
- **Capture and theme keyboard shortcuts**: `⌘E` toggles the capture service
  and `⌘⇧L` toggles light/dark, matching the shortcut reference shown in
  Settings. `⌘⇧L` is matched before `⌘L` so the theme chord no longer falls
  through to "Clear Sessions".
- **Help → Certificate Guide now works**: the menu item navigates to
  Settings → HTTPS/CA, where the install/export actions live.

### Fixed

- **TLS stack advisories patched** (published after the first 0.1.0 cut):
  RUSTSEC-2026-0346/0347/0348/0349 affected `rustls` 0.23.45 and
  RUSTSEC-2026-0382/0383 affected `rustls-webpki` 0.103.15 /
  `webpki-root-certs` 1.0.9, which made the `cargo deny` gate fail. Bumped to
  `rustls` 0.23.46, `rustls-webpki` 0.103.16 and `webpki-root-certs` 1.0.10.
  The Linux-only `zbus` stack pulled in by Tauri's tray icon is marked
  unmaintained upstream with no replacement in the pinned version; the
  `deny.toml` ignores now document that (nothing is compiled on macOS).
- **Tokio I/O-safety advisory and a yanked clipboard crate**: RUSTSEC-2026-0386
  (`AsyncFd` I/O safety, patched in tokio >= 1.53.3) and the yanked
  `clipboard-win` 5.4.1 kept the `cargo deny` gate red. Bumped tokio
  1.53.1 -> 1.54.1 and clipboard-win 5.4.1 -> 5.4.3 (Windows-only tray/clipboard
  path).
- **Release workflow could not start**: the macOS release job used
  `if: ${{ secrets.APPLE_CERTIFICATE != '' }}` on its steps, but GitHub does
  not expose the `secrets` context to `if` expressions, so every tag push
  produced a run that failed in under a second. The flag is now resolved once
  in the job-level `env`, and `setup-node` uses Node 22 (pnpm 11 requires
  >= 22.13).
- **Release drafts had no artifacts**: the upload step globbed
  `src-tauri/target/release/bundle/*`, but this Cargo workspace writes bundles
  to the repository-root `target/`. The glob is corrected, the `.app`
  directory (not attachable) is dropped in favour of the DMG, and the draft is
  named `Qianlier vX.Y.Z` with an explicit `tag_name`.
- **No more fabricated traffic on backend failure**: when
  `get_traffic_records` fails, the session list stays empty and shows the
  underlying error (`wb.loadFailed`) instead of silently substituting the
  design/fixture corpus, which made invented sessions look like captured
  traffic. The desktop build also starts with an empty list and no selection —
  the design corpus is now loaded only for the browser preview.
- **Settings reports real CA trust**: the root-certificate row reads
  `get_ca_status` and shows the actual trust state and certificate path
  instead of a hardcoded green dot plus a fixed path string.
- **Shortcut reference matches the keyboard bridge**: `⌘L` clears sessions
  (was labelled `⌘K`), `⌘S` exports HAR, and the list documents `⌘E`/`⌘⇧L`.
- **HTML response viewer**: the "Source" tab in the body viewer is clickable
  again (it had no click handler).
- **Native menu**: File → Import PCAP… is gone (no PCAP import command backs
  it). Help → Certificate Guide now opens Settings → HTTPS/CA, and Help →
  Open Logs opens the file-log directory added in this release.
- **Root CA / rule persistence**: `crates/proxy/src/persistence.rs` tests use a
  temporary directory instead of writing into the user's home, and corrupt
  persisted JSON is logged and replaced by defaults rather than silently
  swallowed (`serde_json::from_str(..).unwrap_or_default()`).
- **Clippy**: `tooling/perf` used `chunks_exact_mut(2)`, which
  `clippy::chunks_exact_to_as_chunks` rejects under `-D warnings`; it now uses
  `as_chunks_mut::<2>()`.
- **Bundle version**: `src-tauri/Info.plist` no longer pins
  `CFBundleShortVersionString`/`CFBundleVersion` to `0.0.0`, so the bundled app
  reports the version from `tauri.conf.json`.
- **Plugin ACL restored**: `tauri.conf.json` listed only the `main` capability,
  which disables every other capability file — clipboard, opener, dialog,
  notification and global-shortcut permissions never reached the window, so
  "copy body" and "reveal in Finder" failed with a permission error in packaged
  builds. Both `default` and `main` are now enabled (regenerated snapshot in
  `src-tauri/gen/schemas/capabilities.json`).
- **Menu-bar icon**: the tray glyph is now built with
  `icon_as_template(true)`, so macOS tints the monochrome radar for the active
  menu-bar appearance instead of rendering a fixed black icon that vanishes on
  dark menu bars.

### Removed

- **Unimplemented UI affordances**: the capture-toolbar Save button (it only
  toasted "capture export command is not implemented yet") and the device-card
  "View sessions" button (no handler) are gone, along with the unused
  `capture.save*` and `dev.openSessions` strings. Settings also drops the
  "Upstream proxy" field: it wrote `upstream_servers`, which no proxy path
  consumes, violating the settings-capability matrix.
- **Debug console noise**: the tunnel client and Android demo no longer log
  every network-status poll to the console.

### Changed

- **Upgraded Tauri 2 to Tauri 3 (3.0.0-alpha.2)**: the runtime is now an
  explicit build-time dependency instead of a Cargo feature of the `tauri`
  crate — the app depends on `tauri-runtime-wry` 3.0.0-alpha.2 and selects it
  via `Builder::runtime(tauri_runtime_wry::Wry::default())`; building without a
  selected runtime now fails with `RuntimeNotConfigured`. `tauri-build` and the
  plugin author crate `tauri-plugin` move to 3.0.0-alpha.1, and all official
  plugins (shell, dialog, notification, opener, clipboard-manager,
  window-state, global-shortcut) move to 3.0.0-alpha.1. The internal
  `tauri-plugin-tunnel` crate and its `rust-version` bump to match (MSRV 1.95).
  On the frontend, `@tauri-apps/api` moves to 3.0.0-alpha.2, the JS plugins to
  3.0.0-alpha.1, and `@tauri-apps/cli` to 3.0.0-alpha.2. v3 materializes the
  `allow-$command`/`deny-$command` ACL permissions on demand, so per-command
  permission TOML files are no longer generated; the regenerated ACL/capability
  schemas under `src-tauri/gen/schemas/` are committed.

### Added

- **OS-conventional runtime log files with independent console/file levels**:
  runtime logs now roll daily under `~/Library/Logs/qianlier/` (macOS),
  `%LOCALAPPDATA%\com.fancy2110.qianlier\logs\` (Windows), and
  `${XDG_STATE_HOME:-~/.local/state}/qianlier/logs/` (Linux); rotated files
  older than 14 days are pruned at startup. The console layer keeps its
  `RUST_LOG` defaults while the file layer is filtered separately by
  `QIANLIER_FILE_LOG` (default `debug`), writes are non-blocking, and a panic
  hook records every thread's panics (payload, location, backtrace) as
  `runtime.panic`. Previously silent error paths — system-proxy enable/restore
  rollbacks and recovery snapshots, all command failure branches, settings
  migrations, proxy upstream connect/TLS handshake failures — now emit
  `warn!`/`error!`, key lifecycle points emit `info!`, and core proxy flows
  gained `debug!` detail (`qianlier_system_proxy`, `qianlier_frontend`,
  `qianlier_nepacket` targets). The webview forwards uncaught errors and
  unhandled promise rejections (throttled) to the file; Help → Open Logs and
  Help → Certificate Guide reveal the log/CA directories.
- **Per-host HTTPS decryption**: right-click a session to toggle MITM for
  that host without restarting the proxy. A new shared, runtime-updatable
  policy (`crates/proxy/src/mitm_policy.rs`) decides per CONNECT whether to
  decrypt or pass through; the master `ssl_proxying_enabled` switch decrypts
  every host, while the persisted `ssl_proxying_hosts` allow-list selects
  individual hosts with the switch off. The `set_ssl_proxying_for_host` IPC
  command persists the host and hot-updates a running proxy; a CA is
  provisioned whenever the allow-list is non-empty. Session rows show a lock
  indicator (decrypted vs tunnelled). If a selected host's certificate cannot
  be signed, the proxy degrades to passthrough instead of breaking the
  request, and un-decrypted tunnels expose only CONNECT/metadata. The detail
  pane now shows inline root-CA install guidance
  (`DetailCertGuide.svelte`) when decryption is on but the CA is untrusted.
- **Proactive root-CA trust check for HTTPS inspection**: a new
  `get_ca_status` IPC command (`src-tauri/src/commands/ca.rs`) generates the
  MITM root CA on demand and verifies it against the OS trust store via
  `/usr/bin/security verify-cert`. When `ssl_proxying_enabled` is on but the
  CA is not trusted — at app start, after toggling “Decrypt HTTPS”, or after
  starting the proxy — the certificate banner appears immediately with an
  install action, instead of relying on the browser sending a TLS alert. The
  install command now generates the CA even before the proxy first runs, and
  the banner distinguishes proactive trust warnings from per-host handshake
  rejections (`cert.notice.caBody`).
- **Unified startup timeline with an in-app splash screen**: a new process-wide
  timeline (`src-tauri/src/startup_trace.rs`) anchors before the Tauri runtime
  is built and merges native backend milestones (`startup.backend.*`), webview
  lifecycle (`startup.native.*`), and webview-relayed marks (`startup.ui.*`)
  onto one elapsed-since-process-start axis. The webview `performance.now()`
  clock is aligned to the native clock on the first UI mark via paired
  wall-clock readings, and each UI mark also logs IPC latency. A zero-JS inline
  splash in `index.html` paints the brand background and mark before any JS
  loads; the window background color is set to the brand dark in
  `tauri.conf.json` so the pre-HTML window is no longer white. The splash fades
  only after both the shell mounts and the first session list settles, with an
  8s fallback.
- **System Capture via macOS Network Extension**: the Capture device list now
  offers a first-class `system-extension` device backed by a signed
  `NEFilterPacketProvider` system extension, capturing system-wide L3 IP packets
  over `/tmp/qianlier-packets.sock` without opening `/dev/bpf` (no root and no
  `BPF device … Permission denied`). Adds the Swift extension, two-step
  activation (`activate_system_capture`, also invoked by `start_capture`),
  `get_system_capture_status` that loads NE preferences before reporting active
  state, a shared `capture_parser` for the libpcap L2 and
  NE L3 backends, interface/captured/original-length frame metadata, build/sign
  scripts, and `docs/network-extension.md`. `build-macos.sh` now provides a one-command
  debug loop: it validates matching profiles and signing identity, embeds/signs
  the extension and app, replaces `/Applications/Qianlier.app`, launches it, and can
  reuse an existing app bundle when iterating only on the extension. See that doc
  for signing/profile requirements.
- **System proxy diagnostics**: settings now reports live loopback endpoint
  readiness, external PAC/SOCKS/HTTP configuration, and stale recovery-snapshot
  state. Enabling snapshots/restores an ordinary existing HTTP/HTTPS proxy
  instead of treating it as a blocker, while still refusing PAC/SOCKS modes.
- **Capture controls**: the Capture device/filter target is shared through
  `serviceStore`; starting system capture activates the extension automatically,
  and the promiscuous-mode switch controls libpcap instead of remaining visual
  only.
- **HTTPS certificate-trust guidance**: when a TLS client rejects Qianlier's
  MITM CA (`UnknownCA`/bad-certificate), the proxy emits a `proxy-notice` event
  and the UI shows a dismissible banner with an inline "Install certificate"
  action; Settings also gains an "Install & trust" button. Benign disconnects
  (reset/EOF/timeout) do not trigger it.

- **Native save-as for captured text**: a new `save_text_file` IPC
  command opens the platform save dialog and writes the chosen body to disk,
  backing the detail viewer's save-as action.

- **Capture device and scope pickers**: the workbench toolbar now has the
  prototype's device selector and capture-scope selector (`DevicePicker`,
  `ScopePicker`, backed by the new `captureScope` runes store). The scope
  popover lists the 7-app catalog and 3 devices, supports per-app/per-device
  toggles, group select-all and quick filters; the session list re-filters by
  the selected app scope, and offline emulator devices are shown disabled.
  In Tauri the device list refreshes from the real tunnel gateway.
- **Replay request editor**: the replay dialog now offers the prototype's
  form/JSON header editing modes (key-value rows with add/delete, live JSON
  validation), method/URL/body fields and a sensitive-header option, shared by
  the browser and Tauri paths.
- **Finder reveal**: large captured bodies add a "Reveal in Finder" action
  (`revealItemInDir`) alongside the existing save-as action.
- **TLS version and record timestamps**: the detail meta line shows the real
  negotiated TLS version, and design records carry per-record capture time
  used for ordering.
- **Root-CA trust lifecycle**: new `uninstall_ca_trust` and `reset_root_ca`
  commands remove keychain trust and rotate the CA; settings exposes
  "Remove trust" and "Reset". First-use generation is serialised by an
  advisory `flock` and writes via temp-file + rename, so concurrent status
  queries and proxy starts can no longer produce two different CAs or a
  half-written pair. Partial cert/key state is quarantined with a
  `.partial-<ts>` backup instead of silently overwriting the surviving file;
  the private key is born with 0600 permissions. `get_ca_status` is now a
  pure read with no key-generation side effect, and cert guidance explains
  that OpenSSL-based CLI tools (curl, git, npm, pip) need the exported PEM
  via `NODE_EXTRA_CA_CERTS` / `SSL_CERT_FILE`.

### Changed

- **Unified navigation-rail color**: all rail icons now use a single neutral
  `--muted` value regardless of state, and the active item is indicated only
  by a neutral `--surface-2` fill. The accent-tinted active background and
  the left accent bar were removed; the breakpoint badge dot keeps its
  functional `--warn` color.
- **Neutral tree child rows**: sessions under a tree host no longer use
  per-method/status semantic colors — method, status, query, and the
  tunnel/GraphQL badges all render in a single neutral `--muted` value with
  `--surface-2` badge backgrounds. The per-row left accent bar was removed;
  selection is indicated only by the tinted background. (The lock still
  turns accent-colored when the host is decrypted.)
- **Neutral host groups in the session tree**: each host label no longer
  gets its own color — the sticky label is neutral and adjacent groups are
  separated by a divider line at the bottom of each group (after its child
  rows), not on the label. On each child row the method and status now sit at
  the tail and are hidden by default, expanding only when the row is hovered
  or keyboard-focused, so the path gets the full width. The per-host
  `hostHue`/`hostColor` helper and its
  test were removed (no remaining callers). Replayed requests in list mode
  now render as an indented, tinted block (`--surface-2` with an inset edge)
  so the replay thread is easy to distinguish from the original.
- **Session row layout by view**: list mode is two lines — line 1 is the
  pure URL (`scheme://host + path?query`) across the full width; line 2
  carries the tunnel/WS/GraphQL badge, `method + status`, tags and
  replay count on the left, with size / duration / originating-app / time
  fading in on the right on hover (in normal flow, no overlay). The favorite
  star stays in the left gutter. Tree mode groups sessions under a lowercase
  `scheme://host` label, and each child session is a single indented line
  showing `method + status` followed by `path + query`. The front-end maps
  the backend-split `request.query` field (`TrafficRecord.query`).
- **Animated splash progress mark**: the inline splash replaced its plain
  brand dot and CSS spinner with an inline SVG adapted from the app radar
  icon — a simplified radar dish with pulsing signal waves inside a circular
  progress ring. The ring starts as an indeterminate rotating gradient arc
  and switches to a determinate gradient fill (driven by a `--progress` CSS
  variable) with a live percentage and stage label ("正在启动" → "正在加载会话"
  → "启动完成") as the shell mounts and the first session list settles. The
  animation is fully disabled under `prefers-reduced-motion`.
- **HTTPS decryption is now opt-in**: `ssl_proxying_enabled` defaults to
  off. Plain HTTP is still inspected as soon as the system proxy points at
  Qianlier, but while HTTPS inspection is off every `CONNECT` tunnel is
  relayed untouched (passthrough), so browsers no longer fail with untrusted
  certificate errors before the root CA is installed. Enabling inspection
  surfaces an install-the-CA banner when the root certificate is not trusted.
- **PCAP mode renamed to Capture**: the packet-capture mode, route,
  navigation label, i18n keys, service module (`service/capture.rs`,
  `commands/capture.rs`), and store actions now use the Capture naming.
  Serialized values (`network_mode = "capture"`, `TrafficRecord::Capture`,
  proxy `TrafficSource::Capture`, route id `capture`) accept legacy `"pcap"`
  inputs through serde aliases so existing settings and session caches keep
  loading; the libpcap dependency and `.pcap` file format wording are
  unchanged.
- **Detail pane mirrors the prototype block-flow layout**: a `.detail-mount`
  wrapper reproduces the prototype's unstyled mount, so every pane keeps its
  natural height (HTML sandbox iframe stays 150px, image viewer and WS frames
  size to content) instead of being stretched; the wrapper owns vertical
  scrolling so long content stays reachable in the desktop shell.
- **Design corpus aligned byte-for-byte**: the 17 sessions, four full bodies
  (9.3 KB JSON, 37.8 KB JS, 7.3 KB SSE, 15 KB text), store SVG/CSS assets and
  spilled-body previews now match the delivered prototype exactly, including
  the GitHub release `[object Object]` quirk and the copyright wording.

- **System proxy is an independent switch**: enabling/disabling the macOS system
  proxy no longer starts or stops the proxy service. Enabling only validates the
  local listener is reachable; stopping the proxy (or exiting) leaves macOS
  proxy settings untouched. The removed `auto_set_system_proxy` setting reflects
  this; docs (`architecture`, `ipc-protocol`, `settings-capabilities`) updated.
- **Code-split route views**: `App.svelte` statically imported every route
  (workbench, capture, settings, breakpoints, rewrite, scripts, devices). Routes
  are now dynamically imported; the entry JS chunk dropped from ~288 KB to
  ~153 KB (gzip 97 KB → 56 KB), and the 82 KB workbench view loads as its own
  chunk on demand.

### Fixed

- **Tray icon missing and too small**: the tray was built with
  `Image::new(..)` passing PNG-encoded bytes where raw RGBA pixels are
  required (and a 32×32 claim for a 512×512 asset), so the image could not be
  decoded and the tray showed a blank icon; the small colored app icon was
  also below the standard menu-bar size. It now uses a dedicated monochrome
  **template** glyph — a simplified radar matching the brand — rendered at
  the standard 22pt menu-bar height (44px Retina, new `tray-icon.svg` source
  plus 1x/2x/3x exports). Black + alpha lets macOS auto-tint it for light/dark
  mode; the PNG is decoded via `Image::from_bytes` (the `image-png` Tauri
  feature is enabled) and decode errors are surfaced instead of silent blanks.
- **Tree host labels no longer overlap row content**: the sticky host label
  was shrinking to its content width in Chromium (a `<button>` sizing quirk),
  so scrolling rows — including favorite stars and paths — showed through
  underneath it. Labels now explicitly span the full pane width.
- **CONNECT tunnels vanished from the session list when the client rejected
  the MITM certificate**: the CONNECT record was emitted only *after* a
  successful client TLS handshake, so when the client aborted negotiation
  because it did not trust the proxy CA (`CertificateUnknown`), the logs
  showed `proxy.request.received method=CONNECT` but no session reached the
  UI. The tunnel record is now sent *before* the TLS handshake with a stable
  per-tunnel id; a handshake failure re-emits the same id flagged as not
  decrypted (525 SSL Handshake Failed + the rustls error), and a blind relay
  is marked as tunnel-without-decryption. The frontend upserts by id, so the
  row updates in place and the host/URL are always visible even when content
  cannot be parsed. A new `connect_record_on_tls_failure_test` drives a
  CONNECT with a client that trusts no CA and asserts the record still
  appears.
- **No HTTPS sessions appeared after enabling the system proxy**: the system
  proxy pointed the Secure Web (HTTPS) slot at the internal direct-HTTPS
  listener (`https_port`, 8443) instead of the plaintext proxy port (8080).
  Browsers reach HTTPS through an explicit `CONNECT` to the proxy port — the
  proxy port itself is never TLS — so probing and real CONNECT traffic sent to
  8443 was never parsed or recorded (connections opened and closed with no
  request bytes). Both the Web and Secure Web slots now bind to the single
  proxy listener; endpoint readiness and managed/external matching use that
  one port, and the obsolete `AppliedProxyEndpoint.https_port` field was
  removed.
- **Starting the HTTP proxy could launch the Capture agent ("Capture requires
  a selected device")**: `start_proxy` and `start_capture` relied solely on
  the separately-persisted network mode rather than binding the command to
  its agent, so a stale mode made the proxy start button run Capture without a
  device. Each start command now atomically binds the service to its own mode
  (`start_proxy` → Proxy, `start_capture` → Capture), persists it, and only
  then connects; the two agents remain mutually exclusive and mode switching
  while a service is active is still rejected. Added service-level tests for
  mode binding and capture-option cleanup.
- **HTTPS interception failed for HTTP/2-only clients**: the MITM TLS
  acceptor advertised only `http/1.1` in ALPN and the decrypted tunnel was
  served by an HTTP/1-only hyper connection. Browsers silently downgraded,
  but strict h2 clients (gRPC, Go's http2 transport, and many native apps)
  aborted the TLS handshake, so those HTTPS sessions could never be
  intercepted. The acceptor now offers both `h2` and `http/1.1` and the
  tunnel serves the negotiated protocol via hyper-util's auto connection
  builder (upgrades remain enabled for WebSocket-over-CONNECT). A new
  `mitm_http2_test` drives a CONNECT tunnel with an h2-only client and
  asserts the handshake selects `h2` and the request is served.
- **Replay ("重放") never executed in the desktop app**: the replay dialog's
  form sent header overrides as `{name: "value"}` strings while the IPC
  contract required arrays, so every "edit and replay" failed at serde
  deserialization before the request left the app. `ReplayRequestInput` now
  accepts either shape; the new record carries `metadata.replay_of`/list
  `replayOf` and the frontend nests it under the origin thread (with
  top-level retention for detail lookup), selects the new child, and dedups
  the IPC result against the traffic-event relay. Replaying a child
  re-anchors to the root request, the `WS` pseudo-method replays as `GET`,
  and the response status text is populated. The detail header also guards
  a missing cached detail instead of silently failing to open the dialog.
- **Context menu lacked replay/compare/note actions**: right-clicking a
  session now selects it first (matching the prototype) and the menu exposes
  Replay, Add to compare, Add note, Focus host, and Export HAR with
  bilingual labels; ⌘N focuses the Notes tab.
- **System proxy switch blocked the UI**: `get/enable/disable_system_proxy`
  ran synchronously on the main thread while shelling out to `networksetup`
  repeatedly, freezing the switch and detail view. They are now async and run
  on a blocking thread.
- **Capture/session grouping uppercased hosts**: sessions aggregated by domain
  now normalize the host to lower case in both the store tree builder and the
  pane grouping, so `Example.com` and `example.com` collapse correctly.
- **Re-clicking "Install & trust" showed a raw "item already exists" error**
  when the cert was in the keychain but its trust settings were missing; the
  installer now detects that state and returns "set it to Always Trust"
  guidance instead. Exporting the cert no longer fails with a missing-file
  error before the CA was ever generated — it provisions the CA first.

- **Spilled SSE/JS/text previews were blank**: sessions with a null response
  body were not falling back to the captured preview head, so the unloaded
  viewer showed only a dash. The projection now resolves null bodies to the
  spilled preview and renders the truncated hint.
- **HTML sandbox preview lost the hero image**: media-only sessions no longer
  inline a response body, so the asset lookup returned null; it now resolves to
  the captured store SVG.


### Added

- **Both-phase breakpoints**: a breakpoint rule can now match both the request
  and the response phase (`phase: "both"`), mirroring the design's three-way
  stage control. `BreakpointPhase::Both` is wired through the proxy matcher,
  the Tauri settings DTO, and the launch-config mapping, with a unit test.

### Changed

- **Browser preview now renders the design-baseline sessions**: preview/non-Tauri
  mode seeds the workbench from the delivered prototype's 17-session corpus
  (`src/lib/fixtures/design`) — realistic hosts/status classes, rich request
  and response headers/bodies, waterfall timings, a 7-frame WebSocket session
  and an introspected GraphQL operation — instead of the generic verification
  scenarios. The replay-verified `fixtures.rs`/`scenarios.json` corpus remains
  the backend source of truth and the Tauri fallback.
  The same design corpus now drives the Breakpoints, Rewrite, Scripts, Devices,
  and PCAP routes in browser preview (rules/scripts/devices/packet fixtures
  under `src/lib/fixtures/design`), all gated behind `!isTauri()` so the desktop
  build keeps showing real services, settings, and devices. See
  `docs/design-fidelity.md` for the alignment standard.
- **Route visuals aligned to the delivered prototype**: Breakpoints (three-way
  request/response/both stage, hit counts, waiting queue), Rewrite (pipeline
  order, typed badges, arrow `from → to` flows for map and header rewrites,
  DNS and preview throttle rows), Scripts (288px list with hit counts and
  enable switch, event segment, method chips, code editor, hits/test console),
  Devices (three device cards, real gateway/QR branch), and PCAP (toolbar
  chips, packet table with metrics, decode tree and hex linked to selection).
  The status bar is route-aware and mirrors each prototype footer.
- **Browser-preview settings load and localize on demand**: `loadSettings` is
  now actually invoked on startup, browser updates stay in memory, and a
  `reseedPreview(lang)` action re-projects bilingual design-corpus names when
  the language changes.

### Fixed

- **Rewrite map rows rendered an empty arrow**: a stray control byte in the
  rule projection dropped the `from`/`to` fields the table reads, so map and
  header-rewrite rows showed only "→". Map and rewrite rows now share the
  prototype's `from → to` flow with both texts populated.
- **Status bar groups spread across the window**: a legacy
  `justify-content: space-between` rule in `app.css` (whose
  `.statusbar-left/right/separator` classes no longer exist) forced the
  route footer's groups to the far left and right. It is removed; groups now
  sit consecutively as in the prototype, with only explicit `.sb-right`
  groups pushed to the trailing edge.
- **Scripts route controls and footer**: the enable toggle rendered both a
  bare checkbox and a switch, the request/response segment stretched to full
  width, and the app showed a proxy status bar even though the prototype's
  Scripts page has none. The switch now wraps its input, the segment is
  compact, and the shell collapses the status-bar row on that route.
- **GraphQL sessions missing from the session tree**: `buildTree` moved
  GraphQL records into `opGroups`, which the session pane never rendered, so
  such records appeared in list view but vanished in tree view. Records now
  always render as rows under their host while `opGroups` stays available.
- **Mobile demo style leaked onto the desktop app**: `AndroidTunnelDemo`
  declared `:global(html, body, #app) { background: #f3f4f6 !important }`,
  which Svelte bundles unconditionally because the component is statically
  imported, so even desktop routes inherited the forced light-gray backdrop
  (visible as a light PCAP packet-list area). The forced global override is
  removed; the mobile shell keeps its own light `color-scheme` and background.
- **Empty-table placeholder stacked one glyph per column**: `.empty-state`
  uses `display:grid`, which on a `<td>` shrinks the cell to fit-content and
  renders "暂无…规则" vertically on the breakpoint/rewrite/pcap tables. A
  `td.empty-state` rule now keeps table-cell layout and centers the message.
- **Workbench layout stacked vertically**: the workspace grid in
  `WorkbenchRoute` used `clamp(MIN, var(--sessions-w), MAX)` where `MIN/MAX`
  are JS constants unknown to CSS, so the declaration was dropped and the
  sessions list and detail pane collapsed into a single column. It now uses
  literal bounds (`clamp(240px, …, 480px)`), restoring the designed horizontal
  sessions | divider | detail layout.
- **Duplicate window controls in the title bar**: the prototype's decorative
  macOS traffic lights were rendered on top of the native ones (Tauri
  `titleBarStyle: Overlay`). They are now hidden under `html.tauri`, which also
  reserves left padding for the native controls; browser preview keeps them.
- **Overlapping/double-bordered inputs in Settings (and route modals)**: the
  legacy `app.css` styled `.field` itself as a 30px bordered box while the new
  base styles put the border on the inner `input`, producing nested frames and
  clipped text. `.field` is now a neutral borderless wrapper with a single
  30px bordered control inside.
- **Hard-coded values in toolbar and settings**: the capture toolbar endpoint
  was a fixed `127.0.0.1:8080` regardless of the configured proxy port (now
  derived from `settings.http_port`), and the Settings about block hard-coded
  version `0.0.1` (now read from Tauri `getVersion()`, with a build-time
  fallback in browser preview).
- **Fake upload byte count in the status bar**: the ↑ figure was guessed as
  15% of response size because no real request-byte counter exists. It is
  removed; the status bar now shows only the real downstream total (↓).
- **PCAP split collapsed the packet list**: the capture/decoder and
  tree/hex split ratios were emitted as `1fr` against `ratio*100fr`, so the
  packet table was squeezed to a ~15px sliver. The tracks now use
  complementary `(1-r)fr / rfr` units.
- **Visible flash when switching sessions**: every detail tab reset to a
  "Loading…" placeholder before re-resolving the (often already local)
  detail. A bounded session detail cache (`getCachedTrafficDetail`,
  `invalidateTrafficDetail`) now renders revisited records synchronously; only
  the first open shows the loading state. Note edits invalidate the cache.

### Added

- **Real LAN address for device setup**: a new `get_local_lan_ip` IPC command
  detects the machine's primary LAN IPv4 via an unconnected UDP route lookup
  (no traffic sent, no new dependency). The Devices route Wi-Fi/cert guidance
  and QR code now use the detected address and show a "detecting…" placeholder
  instead of a hard-coded `192.168.1.24` that pointed nowhere.

### Changed

- The detail pane's legacy request header is restyled to the prototype
  `.rechead` (soft method tag by verb, two-tone URL, monospace meta chips,
  28px bordered action buttons) via CSS overrides, without touching the replay
  modal logic it hosts.

### Added

- **PCAP and Settings routes redesign (Phase 2 finish)**: the packet-capture
  destination now matches `pcap.html` — dedicated interface/BPF toolbar, a
  five-cell metric strip, a packet table and a draggable decoder with the
  protocol-layer tree and synced hex highlighting, all driven by the real
  `list_devices` / `serviceStore.startPcap` / Pcap records (promiscuous mode
  is shown as always-on since the backend hard-codes it; PCAP file export and
  live-rate/dropped counters are honestly marked unavailable). Settings is
  rebuilt to `settings.html`: language/theme are wired to the real i18n and
  theme stores, proxy port/upstream/system-proxy and HTTPS/body/persistence
  toggles persist through the settings store, the CA row keeps the working
  export action, and shortcuts/about are presented read-only. The legacy
  monolithic `SettingsPage`, `Toolbar`, and `PcapPanel` components are
  removed; every prototype destination is now implemented.

- **Inspector routes redesign (Phase 2)**: Rewrite Rules, Scripts and Device
  Tunnel destinations now match their delivered prototypes. Rewrite Rules
  edits the real `map_rules` / `rewrite_rules` / `dns_spoof_rules` settings
  (Map Remote/Local, Rewrite header pairs, DNS Spoof) with a pipeline header
  and type filter; the prototype's Throttle type is shown in the pipeline but
  marked unsupported (no backend). Device Tunnel polls the real tunnel
  gateway, lists paired devices with live stats, can start/stop the gateway,
  revoke devices, shows Wi-Fi/CA/emulator setup guides with a real cert QR and
  reuses the pairing dialog. Scripts renders the designed editor as an
  explicit read-only preview because the JS sandbox is not implemented yet.

- **Breakpoints route redesign (Phase 2 start)**: the Breakpoints destination is
  now a full rules page matching the delivered `breakpoints.html` — searchable
  rule table with per-row enable, a create/edit modal (method, URL pattern,
  request/response stage), live "waiting" queue driven by real
  `breakpoint-hit` events with abort/proceed actions, and an enabled-rule
  summary. Rules persist through the existing settings store (no fixture data).

- **Proxy workbench redesign (Phase 1)** following the delivered
  `qianlier-workbench.html` reference: a new capture toolbar (endpoint pill,
  import/export HAR, devices, an inline macOS system-proxy switch, and a
  prominent start/stop control), the three-pane `.workspace` with a
  draggable sessions column, the redesigned session rows (method color
  coding, host/path, status buckets, tunnel/GQL badges, tree grouping),
  filter chips, and the redesigned record detail with the five-tab bar.
  All surfaces bind to the existing live traffic store — no fixture UI.
  The UI layout contract (`scripts/verify-ui-layout.mjs`) now locks the new
  design tokens and workbench selectors.

- New design-system shell foundation (per the delivered Web-Prototype /
  `svelte-implementation-blueprint`): oklch dark/light design tokens, a
  zh-CN/en i18n store with a title-bar language toggle, a persisted theme
  store, and the seven-destination left navigation rail (Proxy, PCAP,
  Breakpoints, Rewrite, Scripts, Devices, Settings). A shared confirmation
  dialog and toast replace ad-hoc affordances in migrated surfaces.

- Optional **Auto-manage with proxy** for the macOS system proxy
  (`auto_set_system_proxy`, default off): starting capture best-effort sets the
  primary network service's (Wi-Fi/Ethernet) HTTP/HTTPS proxy to the local
  listener, and stopping capture or quitting the app restores the prior state.
  Auto-enable failure only warns and never blocks capture; the explicit
  enable/restore controls remain independent.

### Fixed

- Enabling the macOS system proxy now keeps local development traffic from
  looping back through the proxy: the user's existing proxy bypass domains are
  preserved and merged with loopback entries (`127.0.0.1`, `localhost`, `::1`,
  `*.local`, `169.254/16`), and the original list is restored verbatim on
  disable/exit. The bypass merge is applied while building the recovery
  snapshot so the restore consistency check still matches.

### Changed

- Capture memory is now byte-bounded for long sessions: the authoritative
  `TrafficStore` is split into a hot tier (full records, 5000-count **and**
  256 MiB retained-byte budget) and a cold tier of body-less summaries; the
  per-body capture limit dropped from 10 MiB to 2 MiB, and in-flight
  request/response bodies larger than 16 MiB are forwarded streaming instead
  of being fully buffered (`ResponseRecord.body_omitted` surfaces this in the
  UI). See `docs/memory-budget.md`.
- New **disk body cache** (`body_spill_enabled`, default on): records leaving
  the hot window keep a cold summary in memory while their full payload (incl.
  bodies) is spilled to `body_spill.db` in the app config directory; opening an
  old record pages that single row back on demand. Disk rows are pruned by a
  50k cap and 7-day retention and cleared when the option is turned off.
- When disk storage is disabled the proxy no longer builds an in-memory SQLite
  database or serializes/inserts every record on the hot path; `TrafficStorage`
  carries no connection and short-circuits all reads/writes.
- Frontend list keeps a defensive 5000-row window of body-less summaries,
  matching the backend hot cap; detail bodies remain on-demand only.

### Added

- DNS spoofing is fully wired: rules configured in Settings &rarr; DNS are
  persisted with `DaoSettings.dns_spoof_rules`, injected through
  `ProxyPolicyConfig.dns_spoof_rules`, and applied by the proxy handler when
  connecting upstream (previously the engine only loaded a standalone JSON
  file with no UI).
- HAR 1.2 session export/import: the Toolbar can export the current proxy
  traffic as a HAR file and import HAR files back into the session via new
  `export_traffic_har` / `import_traffic_har` commands backed by the proxy
  HAR engine.
- Connection-level WebSocket model: `TrafficRecord` now carries an ordered
  `ws_frames` stream (in addition to the single representative `ws_frame`),
  aggregated by a new `WsConnectionTracker`, and the WebSocket tab renders a
  per-connection frame timeline. Wiring the tracker into the live upgraded
  relay still requires intercepting the post-101 byte stream and is tracked
  in the roadmap.
- Mobile pairing QR code: the device dialog renders a QR encoding the LAN
  host, gateway port, and pairing code.
- One-click CA trust on macOS: `install_ca_trust` adds and trusts the MITM
  root CA in the System keychain (admin prompt), surfaced as "Trust in
  Keychain" in Settings; other platforms get manual guidance.
- macOS release packaging: hardened-runtime entitlements, Info.plist, DMG
  bundle config, and a tag-triggered signed/notarized GitHub release workflow
  that falls back to an unsigned draft build without Apple secrets.
- Working native menu + window shortcuts: the File/Capture/View menus now carry
  accelerators and forward events to the frontend (focus/clear search, clear
  sessions, export HAR, toggle tree/list, replay, start/stop, switch proxy/PCAP
  mode); the in-app keyboard bridge handles the same keys.
- Pairing brute-force protection: the tunnel gateway rejects pairing
  confirmation after 20 failed attempts within a 60-second window.
- Frontend unit tests with vitest covering traffic-store filtering, pattern
  matching, and tree grouping (`pnpm test`); wired into CI and the
  verification ladder.
- CI frontend job (type-check, tests, build, layout contract) and a cargo-deny
  security/license gate.
- `ts-rs` auto-generation of TypeScript IPC bindings: tunnel command DTOs now
  generate `src/lib/types/generated/tunnel.ts`, with a drift gate
  (`scripts/verify_ts_bindings.sh`) enforced in CI.
- Local git hooks under `.githooks/` (pre-commit fast gates, commit-msg
  Conventional Commits, pre-push full ladder) and `docs/workflow-solo.md`
  describing the trunk-based solo workflow.

### Changed

- All persisted state now uses each platform's native data directory:
  `~/Library/Application Support/qianlier` on macOS, `~/.config/qianlier` on
  Linux, `%APPDATA%/qianlier` on Windows. State from older locations is
  migrated once on startup.
- Paired tunnel devices are now persisted (`devices.json` in the app data
  directory); previously the session manager kept them only in memory.
- The proxy engine's default storage no longer writes a database relative to
  the process working directory; disk storage is opt-in with an explicit path.

### Fixed

- The session store was initially written under `~/.config/zed/` (a vendored
  Zed crate's directory); it now resolves and migrates into the Qianlier data
  directory, and the vendored `crates/paths` crate (GPL-3.0) is removed.
- ~46 `std::sync` lock `unwrap()` calls in the tunnel gateway now recover from
  poison with a warning instead of propagating panics.

### Removed

- The pre-migration legacy `app/` tree (GPUI-era sources) and the unused
  vendored `crates/paths` crate.
- The proxy crate's broken, unused `cache` cargo feature (did not compile,
  enabled by no workspace member) and the unreferenced disk `CacheConfig` /
  `crates/proxy/src/infra` module; `cache.rs` in-memory `CacheConfig` is now
  the single cache configuration type.

[Unreleased]: https://github.com/fancy2110/qianlier/compare/v0.3.0...HEAD
[0.3.0]: https://github.com/fancy2110/qianlier/releases/tag/v0.3.0
[0.2.0]: https://github.com/fancy2110/qianlier/releases/tag/v0.2.0
[0.1.0]: https://github.com/fancy2110/qianlier/releases/tag/v0.1.0
