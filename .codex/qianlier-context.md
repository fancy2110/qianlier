# Qianlier Codex Context

This repository uses the current Codex project layout:

- `AGENTS.md` and nested `AGENTS.md` files contain durable coding constraints.
- `.agents/skills/` contains task-triggered workflows and focused references.
- `docs/README.md` indexes normative documents and design backlog.

The active app is Tauri 2 + Svelte 5 + Zustand + Tailwind CSS 4. Read `src/` and `src-tauri/`; do not infer current behavior from the legacy `app/qianlier/` tree or historical `.trae` material.

Use `$qianlier-dev-flow` for multi-file work, `$qianlier-tauri-rust` for IPC/service work, `$qianlier-svelte-ui` for frontend/layout work, and `$qianlier-proxy-debug` for forwarding, TLS, or body-capture failures.
