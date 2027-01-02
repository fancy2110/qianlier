---
name: qianlier-dev-flow
description: Plan, implement, and review multi-file Qianlier changes across the native GPUI Kit desktop, shared Rust backend, proxy, tests, and documentation. Use for cross-layer features, fixes, refactors, and verification.
---

# Qianlier Development Flow

Use this workflow to keep cross-boundary work evidence-driven and independently verifiable.

## Workflow

1. Read `AGENTS.md`, the nearest nested rules, `docs/README.md`, and the owning code/tests.
2. Inspect `git status`; preserve unrelated modifications and untracked files.
3. Trace the native GPUI view through Workspace events, backend commands, service/model and protocol crates as applicable.
4. Split work into dependency-ordered tasks. Each task must have one behavioral outcome and an explicit verification command.
5. Implement in the owning layer. Update the relevant Rust contracts and normative documents together. Preserve the legacy frontend DTO snapshot.
6. Choose checks for the affected layer using the [verification matrix](references/verification.md).
7. Review the diff for generated files, stale references, silent error handling, and accidental legacy-code edits.
8. Commit only the completed task paths. Never stage unrelated worktree changes.

## Routing

- Use `$qianlier-gpui-rust` by default for the native desktop and shared backend (`desktop/` and `backend/`). It covers Workspace views and events, focus, keyboard, menus, notifications, typed Rust commands, services and models.
- Use `$qianlier-proxy-debug` for proxy startup, CONNECT, TLS, forwarding, response completeness, body decoding, or live endpoint verification. Trace native delivery from the traffic store to the view with `$qianlier-gpui-rust`.
- Use `$qianlier-svelte-ui` only for the retained WebView preview under `src/`.
- Use `$qianlier-tauri-legacy-rust` only for work explicitly targeting the legacy host under `src-tauri/`.

## Completion Standard

A task is complete only when code, tests, types, docs, and user-visible behavior agree. Report any check that could not run and why.
