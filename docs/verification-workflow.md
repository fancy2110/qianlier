# Verification Workflow

Qianlier's capture behavior used to be observable only by launching the app and
browsing with a real client. That made the most important property of the product
— "traffic is captured and rendered correctly" — untestable in CI and unavailable
to an agent. This document defines the offline verification loop that replaces it.

## Principles

- Capture behavior is asserted, not eyeballed. Every delivery format, status
  class, and ingress path has a named scenario with an explicit expectation.
- Offline by default. Tiers 1-3 need no running app, no paired device, no
  internet, and no human. They are reproducible and safe to run in CI.
- One corpus, many consumers. Backend seeding, offline replay, and frontend
  browser-mode mock all derive from the same scenario definitions.

## Tiers

| Tier | Command | Needs |
|---|---|---|
| 1 | `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `pnpm check` | nothing |
| 2 | `cargo test --workspace`, `pnpm check:layout` | nothing |
| 3 | `./scripts/verify_fixtures.sh`, `cargo run -p trafficgen -- verify` | nothing |
| 4 | `./scripts/verify_proxy.sh 8080 8443` | running app + internet |
| 5 | `./scripts/verify_tunnel.sh`, `./scripts/verify_android_tunnel.sh` | emulator/device |

`./scripts/verify_all.sh` runs tiers 1-3 in cost order and prints one summary.
Use `--tier N` to stop early. Tiers 4-5 stay manual because they depend on
external upstreams and physical devices; they validate the environment, not the
capture contract.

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
3. Run `cargo run -p trafficgen -- verify` and confirm the new scenario passes.

Never hand-edit `src/lib/fixtures/scenarios.json` and never add ad-hoc records to
`mock.rs` or the frontend store. `scripts/verify_fixtures.sh` fails the build when
the generated export drifts from the Rust corpus, and CI runs it on every push.

## Offline Traffic Driver

`trafficgen` owns the pieces that previously required a person:

- a local origin server that answers from the corpus, keyed by `(method, path)`
- a synthetic client that speaks absolute-form proxy requests and `CONNECT`
- a real in-process `ProxyRuntime` with body capture enabled

```bash
cargo run -p trafficgen -- verify                 # replay and assert everything
cargo run -p trafficgen -- verify --filter json   # scenarios matching a substring
cargo run -p trafficgen -- list                   # scenario keys and intents
cargo run -p trafficgen -- export-fixtures        # corpus as JSON
```

Each scenario is asserted for record identity, method, status, body capture
presence and size, content type, and declared response headers. A scenario whose
ingress is not yet implemented is reported as `SKIP` rather than passing
silently — tunnel ingress is currently skipped because feeding tunnel streams
into the proxy handler is incomplete (Issue 3.3 in
`tunnel-gateway-implementation-plan.md`).

## What This Does Not Cover

- Real upstream behavior: TLS quirks, redirects, and CDN responses still need
  `verify_proxy.sh` against a running app.
- Visual rendering: `pnpm check:layout` asserts layout contracts in source, not
  pixels. Screenshots remain a manual step for UI changes.
- Device transport: Android `VpnService` and gateway pairing need an emulator.

When a gap here becomes testable, add a scenario or a tier rather than reverting
to manual observation.
