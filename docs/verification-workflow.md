# Verification workflow

Install Rust/Cargo 1.99.1 with rustfmt and Clippy, Python 3.9+, platform
dependencies and the retained frontend toolchain in the [README](../README.md).
Cache dependencies with `cargo fetch --locked` and `pnpm install --frozen-lockfile`
before offline work. All-target dependency inspection may need additional
platform crates. Use a clean isolated checkout, separate account and synthetic data.
Record SHA, status, OS, architecture, tool versions and command exit codes.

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
  Kit dev test support and all-target locked dependency trees. Only Kit
  0.10.0 and pre/pre-wgpu 0.3.12 are accepted. Neither tree may embed Tauri,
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
- The retained frontend uses `pnpm check`, `pnpm test`, `pnpm build` and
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
  stream SYN and explicit PASS. It cannot verify desktop pairing or relay.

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

When a gap here becomes testable, add a scenario or a tier rather than reverting
to manual observation.
