# Qianlier Agent Rules

Qianlier is a macOS-first Tauri 2 traffic inspector. The active product is `src/` + `src-tauri/`. A pre-migration legacy `app/` tree was removed from the repository; do not reintroduce or depend on it.

## Source Of Truth

1. Current code and tests
2. The nearest `AGENTS.md`
3. Normative documents indexed by `docs/README.md`
4. `design-preview.html` for visual intent only

Do not treat dated plans or screenshots as current architecture.

## Boundaries

- `src/`: Svelte 5 UI, Zustand vanilla stores, TypeScript IPC mirrors.
- `src-tauri/`: Tauri commands, application state, service orchestration, native integrations.
- `crates/proxy/`: reusable HTTP/HTTPS proxy engine with no Tauri dependency.
- `crates/{util,collections,util_macros}` and `tooling/perf`: shared support for active workspace members. Per-user filesystem locations are resolved by `crate::settings::config_dir()` in `src-tauri` (`dirs::config_dir()/qianlier`).

Keep IPC commands thin. Put application lifecycle behavior in `src-tauri/src/service`, traffic DTO/session behavior in `src-tauri/src/model`, and protocol behavior in `crates/proxy`.

## General Rules

- Preserve unrelated worktree changes.
- Avoid `unwrap()`, `expect()`, `unsafe`, and silently discarded fallible results in production Rust.
- Keep Rust and TypeScript IPC types synchronized in the same change. New
  command/event DTOs derive `ts_rs::TS` into `src/lib/types/generated/` (see
  `docs/ipc-protocol.md` → TypeScript bindings); hand-write only the front-end
  aliases that consume them. Drift is gated by `scripts/verify_ts_bindings.sh`.
- Use store actions instead of component-level `setState()`.
- Delete obsolete code instead of retaining commented implementations or compatibility shims without an active caller.
- Update the owning normative document when an architecture, IPC, persistence, or security contract changes.

## Solo Development Workflow

This is a one-developer trunk-based project: commit directly to `main` as
small, single-purpose Conventional Commits (no feature branches). The working
tree must never accumulate unrelated multi-task changes — see
`docs/workflow-solo.md`.

- Gates are enforced by git hooks in `.githooks/` (`git config core.hooksPath
  .githooks`): pre-commit runs fast whitespace/fmt checks, commit-msg enforces
  Conventional Commits, pre-push runs the full verification ladder.
- Update `CHANGELOG.md` (Unreleased section) in the same commit for any
  user- or architecture-visible change.
- AI sessions follow the `/start` and `/stop` prompt rituals: report
  `git status` first, never stage files outside the task, and end with either
  a commit or an explicit list of leftover WIP files.

## Verification

Choose the smallest relevant checks, then broaden for cross-boundary changes:

```bash
cargo check --workspace --all-targets
cargo test --workspace
cargo clippy --lib -p qianlier
cargo fmt --all -- --check
pnpm check
pnpm build
pnpm check:layout
```

Or run the layered offline suite in one shot:

```bash
./scripts/verify_all.sh
```

Proxy runtime changes also require focused proxy tests and offline traffic replay
via `cargo run -p trafficgen -- verify`; when a running app is available, also run
`./scripts/verify_proxy.sh 8080 8443`.

Deterministic traffic lives in one place: `crates/proxy/src/fixtures.rs`. Add
scenarios there, then run `./scripts/verify_fixtures.sh --write` to regenerate the
frontend export. Never hand-write mock traffic in `mock.rs` or the Svelte stores.
See `docs/verification-workflow.md`.

## Task Routing

| Task area | Owning code | Fastest verification |
|---|---|---|
| Proxy protocol (CONNECT, TLS, rewrite, map, breakpoint) | `crates/proxy/` | `cargo test -p proxy`; fixtures + `cargo run -p trafficgen -- verify` |
| Deterministic mock scenario | `crates/proxy/src/fixtures.rs` | `./scripts/verify_fixtures.sh --write` |
| Tunnel gateway / pairing / relay | `crates/tunnel-gateway/`, `crates/tunnel-core/` | `cargo test -p tunnel-gateway -p tunnel-core`; `./scripts/verify_tunnel.sh` (needs app) |
| Android tunnel | `crates/tauri-plugin-tunnel/` | `./scripts/verify_android_tunnel.sh` (needs device) |
| Tauri commands / services / persistence | `src-tauri/src/` | `cargo test -p qianlier` |
| Svelte UI / stores | `src/` | `pnpm check`, `pnpm test` (vitest), `pnpm check:layout`; screenshot at desktop + narrow width |
| All of the above offline | — | `./scripts/verify_all.sh` |

Frontend store pure logic has unit tests under `src/lib/**/*.test.ts` (vitest,
`pnpm test`); the store modules import Tauri APIs at module scope, so export pure
helpers rather than importing the live store in tests.
