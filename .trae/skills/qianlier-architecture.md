# Qianlier Architecture Skill

Use this skill when changing Qianlier's Rust/Tauri backend, Svelte frontend, IPC protocol, or project documentation.

## Active Architecture

- Active app: `src/` plus `src-tauri/`.
- Legacy references: `app/qianlier/` and `demo/`.
- Design reference: `design-preview.html`.
- Architecture source of truth: `docs/architecture.md`.
- IPC source of truth: `docs/ipc-protocol.md`.

## Rust / Tauri Rules

- Keep Tauri commands as adapters. Business behavior belongs in `service`, `model`, or `settings`.
- Every command returns `Result<T, String>` until a typed command error DTO is introduced.
- Do not silently discard fallible operations. Handle broadcast send errors with `debug!` when no subscribers is acceptable.
- Use `Service` as the single runtime coordinator for mode, active agent, status, relay task, traffic broadcast, and dropped events.
- Keep capability permissions minimal in `src-tauri/capabilities/`; do not grant shell or filesystem permissions unless a frontend API needs them.
- When adding a command, update `src-tauri/src/lib.rs`, TypeScript caller types, and `docs/ipc-protocol.md`.

## Svelte / Zustand Rules

- Components may call store actions via `store.getState().action()`.
- Reactive reads must use `$state` plus `store.subscribe(...)`.
- Every component-level subscription must be released with `onDestroy`, or returned from `onMount`.
- Do not use `$derived(store.getState().field)`.
- Avoid direct `store.setState(...)` in components. Add a store action when a new state mutation is needed.
- Run `pnpm check` and `pnpm build` after frontend state or component changes.

## Documentation Rules

- Keep only stable, current design in `docs/`.
- Keep `.trae/documents/` for working plans and audits.
- Archive obsolete plans instead of letting them become competing sources of truth.
- Update `README.md` only for user-facing setup/status changes.
- Update `docs/architecture.md` for module/data-flow changes.
- Update `docs/ipc-protocol.md` for command/event/DTO changes.

## Verification

Use the smallest verification set that proves the change:

- Rust backend: `cargo check -p qianlier`.
- Rust logic: targeted `cargo test -p qianlier <test_name>`.
- Frontend: `pnpm check` and `pnpm build`.
- Visual work: run local app and compare against `design-preview.html`.
