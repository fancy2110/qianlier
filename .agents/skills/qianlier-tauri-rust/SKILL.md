---
name: qianlier-tauri-rust
description: Implement and review Qianlier Tauri 2 commands, events, AppState, settings, service lifecycle, PCAP/native integration, and Rust-TypeScript IPC contracts. Use for files under src-tauri or cross-boundary native behavior.
---

# Qianlier Tauri Rust

## Procedure

1. Read `src-tauri/AGENTS.md`, `docs/architecture.md`, and `docs/ipc-protocol.md`.
2. Trace the command from registration in `src/lib.rs` through `commands/`, `AppState`, and the owning service/model.
3. Keep the command thin; move behavior to the owning module and minimize mutex scope.
4. Model lifecycle transitions and errors explicitly. Ensure failures reach the frontend.
5. Update TypeScript mirrors and IPC documentation with every payload or enum change.
6. Add focused tests for state transitions, persistence, serialization, or native adaptation.
7. Run the Rust and cross-boundary checks in `references/backend-checklist.md`.

## Design Rules

- Prefer Tauri plugins/native APIs for dialogs, clipboard, notifications, opener, shortcuts, window state, tray, and menus when they improve desktop behavior.
- Grant only the capability permissions used by the main window.
- Do not expose proxy-engine internals when a stable application DTO is sufficient.
- Do not hold a state lock while awaiting network requests.
- Avoid platform shell commands when a typed Rust or Tauri API exists.
