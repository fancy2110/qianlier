# Qianlier Agent Rules

Qianlier is a macOS-first GPUI Kit traffic inspector. The active product is `desktop/` + `backend/`. A pre-migration legacy `app/` tree was removed from the repository; do not reintroduce or depend on it.

## Source Of Truth

1. Current code and tests
2. The nearest `AGENTS.md`
3. Normative documents indexed by `docs/README.md`
4. `design-preview.html` for visual intent only

Do not treat dated plans or screenshots as current architecture.

## Boundaries

- `desktop/`: GPUI Kit views, native menus, lifecycle and desktop integration. Run `cargo run --locked -p qianlier-desktop` for development.
- `backend/`: shared Rust commands, application state, services and traffic models. Keep the backend independent of the host UI.
- `crates/proxy/`, `crates/tunnel-core/`, `crates/tunnel-gateway/`: reusable engines and protocols.
- `crates/{util,collections,util_macros}` and `tooling/perf`: shared workspace support.
- `src/`: retained WebView preview and historical DTOs. `src-tauri/` and mobile tooling remain outside the desktop workspace. Use a separate checkout of `6c10f6a` for historical rollback. Do not ship the old bundle.

Keep commands thin. Put lifecycle behavior in `backend/src/service`, traffic DTOs and sessions in `backend/src/model`, configuration paths in `backend/src/settings.rs` and protocol behavior in `crates/proxy`.

## General Rules

- Preserve unrelated worktree changes.
- Avoid `unwrap()`, `expect()`, `unsafe`, and silently discarded fallible results in production Rust.
- Use typed Rust calls and workspace events for native interactions. Preserve frozen legacy TypeScript snapshots. See `docs/ipc-protocol.md` and `docs/verification-workflow.md`.
- Keep GPUI state in the owning view. Apply asynchronous updates only to the matching selection and revision.
- Delete obsolete code instead of retaining commented implementations or compatibility shims without an active caller.
- Update the owning normative document when an architecture, IPC, persistence, or security contract changes.

## Solo Development Workflow

Use one short-lived integration branch and one PR targeting `main` per release.
Never push directly to `main`. Keep unrelated work out of the tree. Make small,
single-purpose Conventional Commits and run focused checks for each goal.

- Batch push the ready candidate. Reuse the release PR for review fixes.
  Record scope, verification and remaining gaps in the PR. Require the full
  local ladder and green CI on the same candidate SHA before merging through
  the PR with a merge commit pinned to that SHA. See
  [Solo Workflow](docs/workflow-solo.md) for rollback and release boundaries.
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
cargo build --locked -p qianlier-desktop
cargo check --locked --workspace --all-targets
cargo test --workspace
cargo clippy --lib -p qianlier
cargo fmt --all -- --check
pnpm check
pnpm build:web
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
| Native desktop | `desktop/` | `cargo build --locked -p qianlier-desktop` and desktop + narrow screenshots |
| Backend commands / services / persistence | `backend/src/` | `cargo test -p qianlier` |
| Historical Svelte UI / stores | `src/` | `pnpm check`, `pnpm test` (vitest), `pnpm check:layout`; screenshot at desktop + narrow width |
| All of the above offline | — | `./scripts/verify_all.sh` |

Frontend store pure logic has unit tests under `src/lib/**/*.test.ts` (vitest,
`pnpm test`); the store modules import Tauri APIs at module scope, so export pure
helpers rather than importing the live store in tests.
