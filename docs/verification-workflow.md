# Verification workflow

Install Rust/Cargo 1.100.1 with rustfmt and Clippy, Python 3.9+, platform
dependencies and the retained frontend toolchain in the [README](../README.md).
Cache dependencies with `cargo fetch --locked` and `pnpm install --frozen-lockfile`
before offline work. All-target dependency inspection may need additional
platform crates. Use a clean isolated checkout, separate account and synthetic data.
Record SHA, status, OS, architecture, tool versions and command exit codes.

Run the CI dependency audit separately with `cargo deny --all-features --locked check`.
Record the cargo-deny version and RustSec database revision. The offline tiers
and pre-push hook omit this online check. The macOS CI job also rejects staged,
unstaged and untracked changes in the two lockfiles, frozen DTOs and fixtures.
It round-trips the Apple Silicon DMG, app tarball and compatibility ZIP without
uploading them. The manual [candidate build](release.md#macos-build) checks and
uploads those arm64 formats. Tier 1 exercises the release policies with synthetic
inputs in `scripts/release_test.py`. Those tests provide no Apple or GitHub
distribution evidence. Only the separate [draft mode](release.md#developer-id-draft)
uses Developer ID credentials and creates an unpublished release.

## Offline tiers

Run `./scripts/verify_all.sh` on macOS. The only option is `--tier 1`,
`--tier 2` or `--tier 3` for a cumulative run. A failed step fails the suite
even if later steps pass. A shorter run cannot certify omitted tiers.

| Tier | Required evidence |
|---|---|
| 1 | Verification regression tests, locked native graph, formatting, locked workspace check and strict all-target Clippy, frontend type check |
| 2 | Locked workspace tests, Kit listing and passing names, both compatibility suites, frozen DTOs, Vitest, frontend build and layout contract |
| 3 | Rust fixture drift, counted loopback replay, complete loopback validator handshake, locked native release build |

The ladder isolates HOME and XDG for Rust tests and replay. This cannot isolate
OS permissions or network listeners. Review actual bind addresses before
running a candidate. Each test proxy must explicitly supply loopback sockets
for every enabled HTTP and HTTPS port. Choosing a port with a loopback probe
alone can still lead to a wildcard listener. Verify collision failure and
release after shutdown. Backend unit-test configuration does not cover proxy
integration targets or trafficgen.

## Native and compatibility gates

- `python3 scripts/verify_native.py graph` checks package paths and binary,
  exact Kit 1.1.0 pins and locked dependency trees across all targets. Both
  production and test trees must select the default `gpui-pre` feature, which
  resolves to `gpui`, `gpui_platform`, `gpui_renderer_wgpu` and
  `gpui_renderer_d3d11` 0.3.0. Only the test tree enables `test-support` on
  Kit, GPUI and the backend. Neither desktop nor backend may embed Tauri,
  Wry or WebView. The backend cannot depend on GPUI.
- `python3 scripts/verify_native.py kit` compares source-level Kit test
  declarations with listed and actually passed tests. It uses `--show-output`
  to keep diagnostics separate from libtest status lines. Record the live
  diagnostic run with `cargo test --locked -p qianlier-desktop -- --nocapture`
  in the isolated acceptance environment as well. Use unique function
  names inside each source module. Keep the source and log together. Review
  interactions for navigation, focus, async selection, clear, tree/list,
  decisions, errors and large lists. An aggregate Rust count alone cannot
  prove these behaviors.
- `python3 scripts/verify_native.py compat` requires nonempty passing results
  for both isolated suites on macOS or Linux. Review [persistence](persistence-policy.md)
  and test `cargo test --locked -p qianlier --test capture_identity` separately.
- The retained frontend uses `pnpm check`, `pnpm test`, `pnpm build:web` and
  `pnpm check:layout`. Native builds use `python3 scripts/verify_native.py snapshot`
  for the exact legacy file set and Git blobs. A workspace ts-rs dependency
  invalidates this frozen policy. The separate `./scripts/verify_ts_bindings.sh`
  is for live IPC hosts. The repository pre-push hook runs all three tiers.
  Tier 2 uses `python3 scripts/verify_native.py bindings` to select the
  snapshot for the native backend or invoke real generation when a workspace
  member declares ts-rs. Incomplete metadata fails verification. The native
  dependency graph independently rejects mixed stacks. The live script must fail on a native-only backend. It requires
  export tests and newly generated files, compares the full tree using
  `/usr/bin/diff` and rejects dirty or untracked outputs.
- `./scripts/verify_tunnel.sh 127.0.0.1:19843` launches its own validator.
  It requires successful termination after TLS, matching device claim,
  stream SYN and explicit PASS. The client accepts a disposable self-signed
  certificate on loopback. Verify trust, desktop pairing, Noise interoperability
  and relay separately with an authorized device.

## Native shell and rules

On a clean candidate, record `git rev-parse HEAD`, `git status -sb`,
`git diff --check 6c10f6a...HEAD` and `git diff --stat 6c10f6a...HEAD`.
Run these focused checks inside an isolated HOME and XDG environment with
synthetic data after verifying the test listener configuration.

```bash
cargo fmt --all -- --check
cargo check --locked --workspace --all-targets
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked -p qianlier --lib service::tests::
python3 scripts/verify_native.py kit
QIANLIER_VERIFY_REAL_TIMEOUT=1 cargo test --locked -p qianlier-desktop --lib saved_rules_on_live_service -- --nocapture
```

The desktop dev dependency enables backend `test-support`. Its launch
mapping explicitly sets both Proxy listener addresses to loopback.
`Backend::for_ui_tests` also sets a loopback gateway. The rules test checks
the origin, HTTP, HTTPS and automatic gateway sockets together on macOS,
then checks listener release. Verify saved and restarted behavior separately.
The optional deadline run exercises the same test with a real one-minute
wait. Do not count it twice. Recorded WS frames require their own assertion.

These checks use Kit test windows. Record real foreground work separately
at 880×540, 1024×640, 1220×790 and 1280×720 across the seven destinations.
Measure the main window content in logical points. Check the default 1220×790,
the native 880×540 minimum, a previous 480×320 placement clamped on restore,
a valid larger placement and a removed display. Exercise live resizing and
fullscreen exit. Dialogs and auxiliary windows keep their own constraints.
Check splitter extremes or the compact details toggle, long URLs, scrolling,
Chinese composition, emoji, focus, both themes, preference reload, display
removal and shutdown. Use an authorized account for the README launch.
Production startup can restore system proxy settings and enabling a service
can open a LAN gateway. Packaging and CI evidence follow [release](release.md).

Before a full run, check upstream destinations as well as listener addresses.
`crates/proxy/tests/mitm_http2_test.rs` pre-signs the synthetic host and maps
`https://h2-mitm.test/` to a local HTTP origin on `127.0.0.1`. It verifies the
origin received the HTTP/2 GET and the recorded session retained its HTTPS URI.

## Scenario Corpus

`crates/proxy/src/fixtures.rs` is the single source of truth. A `TrafficScenario`
declares intent — ingress, method, host/path, status, body shape, expected
headers — without binding to a transport or a live upstream.

Three consumers derive from it:

- `tooling/trafficgen` replays each scenario through a real `ProxyRuntime` and
  asserts the emitted `TrafficRecord`.
- `crates/proxy/src/mock.rs` projects scenarios into records for debug-build UI
  seeding. It holds no traffic data of its own.
- `src/lib/fixtures/scenarios.json` is a generated export consumed by
  `src/lib/fixtures/scenarios.ts` for browser-mode mock data.

The corpus must stay deterministic: no clocks, no randomness, no network.

### Adding A Scenario

1. Add the `TrafficScenario` entry in `crates/proxy/src/fixtures.rs`.
2. Run `./scripts/verify_fixtures.sh --write` to regenerate the frontend export.
3. Run `python3 scripts/verify_native.py replay` and confirm the new scenario passes.

Never hand-edit `src/lib/fixtures/scenarios.json` and never add ad-hoc records to
`mock.rs` or the frontend store. `scripts/verify_fixtures.sh` fails the build when
the generated export drifts from the Rust corpus, and CI checks it on the configured branches.

## Offline Traffic Driver

`trafficgen` owns the pieces that previously required a person:

- a local origin server that answers from the corpus, keyed by `(method, path)`
- a synthetic client that speaks absolute-form proxy requests and `CONNECT`
- a real in-process `ProxyRuntime` with body capture enabled

```bash
cargo run --locked -p trafficgen -- verify                 # replay and assert everything
cargo run --locked -p trafficgen -- verify --filter json   # scenarios matching a substring
cargo run --locked -p trafficgen -- list                   # scenario keys and intents
cargo run --locked -p trafficgen -- export-fixtures        # corpus as JSON
```

Each scenario is asserted for record identity, method, status, body capture
presence and size, content type, and declared response headers. A scenario whose
ingress is not yet implemented is reported as `SKIP` rather than passing
silently — tunnel ingress is currently skipped because feeding tunnel streams
into the proxy handler is incomplete (Issue 3.3 in
`tunnel-gateway-implementation-plan.md`).

The gate requires exactly one summary, positive passes, zero failures and
per-key rows matching every fixture. Only declared tunnel cases may skip.
A filtered diagnostic run or an empty replay cannot certify the corpus.
Never regenerate fixtures during acceptance.

## Phone proxy verification

`./scripts/verify_phone_proxy.sh` simulates a phone that sets Qianlier as its
LAN HTTP/HTTPS proxy. It drives a running proxy through the non-loopback LAN
address (for example `192.168.3.209:8080`), not only `127.0.0.1`, and checks
both the response seen by the client and the session persisted by the backend.
The script is read-only for settings and never edits the system proxy. It needs
a running Qianlier instance whose data directory it can inspect, or pass
`--data-dir`; use an isolated HOME when starting the app for a test run.

Coverage:

| Protocol | Path | Data types and behaviors |
|---|---|---|
| HTTP | plain proxy request to the LAN listener | HTML, JSON, CSS, JS, plain text, XML, SVG, PNG, JPEG, static and animated GIF, binary, attachment download, gzip, redirect, form POST, SSE |
| HTTPS | `CONNECT` to a host outside the allowlist | tunnel passthrough; local test CA is presented, not the Qianlier CA; only the `CONNECT` record is stored |
| HTTPS | `CONNECT` to a host in `ssl_proxying_hosts` | MITM with HTTP/2 and HTTP/1.1; public origins such as `example.com`, `httpbin.org`, `httpbingo.org`, `www.baidu.com`; JSON, PNG, bytes, XML, SVG and text |
| Certificate | `GET http://<lan-ip>:<http-port>/cert` | root CA PEM, fingerprint and trust-chain explanation; `/cert` and `/` are intentionally not captured as sessions |

The script asserts status, headers, decoded body bytes (JSON parses, image
dimensions/CRC/frames, UTF-8 text, gzip size) and the matching
`session_store.json` record: client and server addresses, `inspection_mode`
(`http`, `https_mitm`, `tls_passthrough`), HTTP version and stored body
encoding (`Text` or `Base64`). The inspector UI renders those stored bodies as
JSON highlighting, image preview, HTML/source, text, gzip note, Hex dump or
stream events; see `desktop/src/inspector/body_view/`. A run prints one
PASS/FAIL row per check and exits non-zero on any failure. Options include
`--lan-ip`, `--http-port`, `--https-port`, `--data-dir`, `--ca-file`,
`--allowlist-host`, `--mitm-url`, `--no-mitm`, `--no-session-checks` and
`--keep-temp`.

HTTPS decryption only applies to hosts explicitly listed in
`ssl_proxying_hosts`; all other hosts are relayed as a CONNECT tunnel and shown
in the session list as passthrough without bodies. Passthrough rows and the
detail panel say the session was not decrypted and offer a one-click allowlist
entry that reuses `update_host` normalization and deduplication, disables IPv6
literals, reports restart requirements and leaves the existing session
unchanged; desktop UI tests cover these states. The phone must trust the
Qianlier root CA (download `/cert`) before a decrypted host will load. Run this
script against a candidate instance before a device test; the offline tiers do
not start the desktop app.

## Integration evidence

Retain per-check output outside the repository. Report failed, blocked and
pending work separately. Repeat the ladder on the final integrated SHA,
check `git diff --check 6c10f6a...HEAD` and `git diff --stat 6c10f6a...HEAD`,
and compare [memory](memory-budget.md), [startup](startup-performance.md) and
[bundle](release.md) evidence. Local success does not establish a CI result.

## What this does not cover

- Real upstream behavior: TLS quirks, redirects, and CDN responses still need
  `verify_proxy.sh` against a running app.
- Visual rendering: `pnpm check:layout` asserts layout contracts in source, not
  pixels. Screenshots remain a manual step for UI changes.
- Device transport: Android `VpnService` and gateway pairing need an emulator.
  `verify_phone_proxy.sh` covers the LAN HTTP proxy path with a simulated phone
  client, not a real device or VPN tunnel.

When a gap here becomes testable, add a scenario or a tier rather than reverting
to manual observation.

## Network analysis

Use isolated HOME and loopback listeners for the proxy server, MITM HTTP/2,
traffic limits, diagnostics and inspector network tests. Verify split first
read and response headers, reuse, streamed completion after clearing, gzip
and conditional 304, DNS result invalidation, load pacing and cancellation.
Exercise the [native tools](network-analysis.md) at 1220×790 and 880×540.
Use only a test-owned local origin for load tests.
