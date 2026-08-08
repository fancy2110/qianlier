# Qianlier Agent Rules

Qianlier is a macOS-first Tauri 2 traffic inspector. The active product is `src/` + `src-tauri/`; `app/qianlier/` is outside the workspace and must not be used as an implementation source.

## Source Of Truth

1. Current code and tests
2. The nearest `AGENTS.md`
3. Normative documents indexed by `docs/README.md`
4. `design-preview.html` for visual intent only

Do not treat dated plans, screenshots, or the legacy `app/` tree as current architecture.

## Boundaries

- `src/`: Svelte 5 UI, Zustand vanilla stores, TypeScript IPC mirrors.
- `src-tauri/`: Tauri commands, application state, service orchestration, native integrations.
- `crates/proxy/`: reusable HTTP/HTTPS proxy engine with no Tauri dependency.
- `crates/{paths,util,collections,util_macros}` and `tooling/perf`: shared support for active workspace members.

Keep IPC commands thin. Put application lifecycle behavior in `src-tauri/src/service`, traffic DTO/session behavior in `src-tauri/src/model`, and protocol behavior in `crates/proxy`.

## General Rules

- Preserve unrelated worktree changes. Do not edit `app/qianlier/` unless the user explicitly requests migration cleanup there.
- Avoid `unwrap()`, `expect()`, `unsafe`, and silently discarded fallible results in production Rust.
- Keep Rust and TypeScript IPC types synchronized in the same change.
- Use store actions instead of component-level `setState()`.
- Delete obsolete code instead of retaining commented implementations or compatibility shims without an active caller.
- Update the owning normative document when an architecture, IPC, persistence, or security contract changes.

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
