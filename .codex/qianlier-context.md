# Qianlier Codex Context

This file is the short model-context entry point. When it disagrees with code,
tests, `AGENTS.md`, or documents indexed by `docs/README.md`, those sources win.

## Current Project Shape

- Run `cargo run --locked -p qianlier-desktop` for the macOS-first GPUI Kit desktop.
- `desktop/` owns the host. `backend/` owns shared Rust commands, state, models and services. Protocols stay in the proxy and tunnel crates.
- Keep `src/` for historical frontend compatibility. `src-tauri/` is outside the active workspace. Use [release guidance](../docs/release.md) before considering rollback.
- See [native architecture](../docs/architecture.md) and [the migration map](../docs/gpui-migration.md) for current product boundaries.

## Source Priority

1. Current code and tests.
2. `AGENTS.md` and nearest nested `AGENTS.md`.
3. Normative documents indexed by `docs/README.md`.
4. `.agents/skills/` task workflows and references.
5. `.trae/` compatibility files and historical task pools.

Do not infer current behavior from dated plans. Use
`docs/model-context-inventory.md` before relying on any historical context file.

## Development

Use GPUI Kit conventions for native work. Svelte and Tauri instructions apply only to the historical clients. Follow [verification guidance](../docs/verification-workflow.md) for native checks and retained preview gates.
