# Contributing to Qianlier

Qianlier uses GPUI Kit and a shared Rust backend. See the [README](README.md) for startup precautions and the [migration map](docs/gpui-migration.md) for host boundaries.

## Setup

Use Rust/Cargo 1.100.1, Xcode with the macOS SDK and libpcap. The native app starts independently of Node and the historical WebView.

```bash
export MACOSX_DEPLOYMENT_TARGET=15.0
cargo run --locked -p qianlier-desktop
cargo build --locked --release -p qianlier-desktop
```

## Verification

Follow the [verification workflow](docs/verification-workflow.md). The pre-push hook runs all three tiers, including the retained frontend. Use Node 22.13+, pnpm 11.21.0 and `pnpm install --frozen-lockfile` for that path. The preview uses `pnpm dev:web` and `pnpm build:web`. Inspect native layouts at desktop and narrow widths.

## Code boundaries

- `desktop/` owns the GPUI inspector, views and native integrations.
- `backend/src/{commands,service,model}` owns commands, lifecycle and session data.
- `crates/proxy/` and the tunnel crates own reusable protocol behavior.
- Keep the legacy TypeScript snapshot frozen. Use a separate historical checkout for Tauri rollback. See [release policy](docs/release.md).

Follow the nearest `AGENTS.md` for directory-specific rules.

## Pull Requests

- Keep one behavioral purpose per commit. Use the [release integration branch and PR](docs/workflow-solo.md) for all changes in that release. Never push directly to `main`.
- Do not commit generated output, runtime databases, logs, `node_modules`, or `target`.
- Describe user-visible behavior and tests performed.
- Call out compatibility, persistence, security, and migration implications.
