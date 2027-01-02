---
name: qianlier-tauri-legacy-rust
description: Use only for maintenance explicitly targeting the legacy Qianlier Tauri host under src-tauri/. Covers historical command registration, WebView IPC, plugin permissions, and native adapters.
---

# Qianlier Tauri Rust (legacy src-tauri only)

The [root Cargo workspace](../../../Cargo.toml) excludes `src-tauri/`. Use `$qianlier-gpui-rust` for the active desktop and shared backend. The retained [Tauri entry point](../../../src-tauri/src/lib.rs) declares historical desktop modules that are absent from this tree. Use a separate `6c10f6a` checkout for historical rollback as described in [host differences](../../../docs/gpui-migration.md#host-differences).

## Procedure

1. Read [legacy rules](../../../src-tauri/AGENTS.md), the [host manifest](../../../src-tauri/Cargo.toml) and the historical sections of the [IPC reference](../../../docs/ipc-protocol.md#command-rules).
2. Check the platform gate and `tauri::generate_handler!` registration in `src-tauri/src/lib.rs`. In a complete historical checkout, trace the command through `AppState` and the owning service or model.
3. Keep the command thin and minimize mutex scope.
4. Model lifecycle transitions and errors explicitly. Ensure failures reach the frontend.
5. For historical payload changes, update TypeScript mirrors and IPC documentation in the corresponding host revision. Preserve the current tree's frozen `src/lib/types/generated/` snapshots.
6. Add focused tests for state transitions, persistence, serialization, or native adaptation.
7. Follow the [legacy backend checklist](references/backend-checklist.md) and report unavailable host coverage.

## Design Rules

- Prefer Tauri plugins/native APIs for dialogs, clipboard, notifications, opener, shortcuts, window state, tray, and menus when they improve desktop behavior.
- Grant only the capability permissions used by the main window.
- Do not expose proxy-engine internals when a stable application DTO is sufficient.
- Do not hold a state lock while awaiting network requests.
- Avoid platform shell commands when a typed Rust or Tauri API exists.
