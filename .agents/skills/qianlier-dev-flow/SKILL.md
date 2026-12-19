---
name: qianlier-dev-flow
description: Execute multi-file Qianlier engineering work from repository discovery through implementation, verification, documentation, and focused commits. Use for feature work, refactors, bug fixes, cleanup, or reviews that cross frontend, Tauri, proxy, tests, or docs.
---

# Qianlier Development Flow

Use this workflow to keep cross-boundary work evidence-driven and independently verifiable.

## Workflow

1. Read `AGENTS.md`, the nearest nested rules, `docs/README.md`, and the owning code/tests.
2. Inspect `git status`; preserve unrelated modifications and untracked files.
3. Trace the native GPUI view through Workspace events, backend commands, service/model and protocol crates as applicable.
4. Split work into dependency-ordered tasks. Each task must have one behavioral outcome and an explicit verification command.
5. Implement in the owning layer. Update the relevant Rust contracts and normative documents together. Preserve the legacy frontend DTO snapshot.
6. Run focused checks first, then the cross-boundary ladder from `references/verification.md`.
7. Review the diff for generated files, stale references, silent error handling, and accidental legacy-code edits.
8. Commit only the completed task paths. Never stage unrelated worktree changes.

## Routing

- Load `$qianlier-tauri-rust` for commands, events, `AppState`, service lifecycle, native APIs, or Rust DTOs.
- Load `$qianlier-svelte-ui` for Svelte components, Zustand stores, Tailwind/CSS or historical preview validation.
- Load `$qianlier-proxy-debug` for startup, CONNECT, TLS, forwarding, response completeness, body decoding, or live endpoint verification.

## Completion Standard

A task is complete only when code, tests, types, docs, and user-visible behavior agree. Report any check that could not run and why.
