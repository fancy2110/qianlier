# Contributing to Qianlier

Qianlier is a Tauri 2 desktop application with a Svelte 5 frontend and a Rust proxy runtime. Keep pull requests focused, review generated code, and include verification appropriate to the changed boundary.

## Setup

Requirements:

- macOS 14 or newer
- stable Rust toolchain
- Node.js 18 or newer
- pnpm
- libpcap development/runtime support

```bash
pnpm install
cargo tauri dev
```

## Required Checks

Run the checks that cover your change. Cross-boundary changes should run all of them.

```bash
cargo check --workspace --all-targets
cargo test --workspace
cargo clippy --lib -p qianlier
cargo fmt --all -- --check
pnpm check
pnpm build
```

Proxy behavior changes should also run `./scripts/verify_proxy.sh 8080 8443` against a running app. Layout changes should run `pnpm check:layout` and be inspected at desktop and narrow-window sizes.

## Code Boundaries

- `src/`: Svelte components, Zustand stores, and TypeScript IPC mirrors.
- `src-tauri/src/commands/`: thin Tauri IPC adapters.
- `src-tauri/src/service/`: runtime lifecycle and capture orchestration.
- `src-tauri/src/model/`: application DTOs and session state.
- `crates/proxy/`: reusable HTTP/HTTPS proxy engine; it must not depend on Tauri or Svelte.

Follow the nearest `AGENTS.md` for directory-specific rules. Update Rust and TypeScript DTOs together whenever an IPC payload changes.

## Pull Requests

- Keep one behavioral purpose per commit or PR.
- Do not commit generated output, runtime databases, logs, `node_modules`, or `target`.
- Describe user-visible behavior and tests performed.
- Call out compatibility, persistence, security, and migration implications.
