# Qianlier Codex Context

This file is the short model-context entry point. When it disagrees with code,
tests, `AGENTS.md`, or documents indexed by `docs/README.md`, those sources win.

## Current Project Shape

- Product: macOS-first Tauri 2 traffic inspector with an Android tunnel
  validation path.
- Frontend: Svelte 5, Zustand vanilla stores, Tailwind CSS 4, Vite 6.
- Backend: Rust 2024 workspace, Tauri commands, service orchestration, and
  reusable proxy/tunnel crates.
- Active app paths: `src/`, `src-tauri/`, `crates/proxy/`,
  `crates/tunnel-core/`, `crates/tunnel-gateway/`,
  `crates/tauri-plugin-tunnel/`, and shared support crates.
- Visual intent: `design-preview.html` only. It is not a runtime contract.

## Source Priority

1. Current code and tests.
2. `AGENTS.md` and nearest nested `AGENTS.md`.
3. Normative documents indexed by `docs/README.md`.
4. `.agents/skills/` task workflows and references.
5. `.trae/` compatibility files and historical task pools.

Do not infer current behavior from the legacy `app/qianlier/` tree or dated
plans. Use `docs/model-context-inventory.md` before relying on any historical
context file.

## Current Runtime Facts

- Primary desktop modes are Proxy and PCAP. VPN desktop commands are
  compatibility APIs that report unsupported capture; VPN UI is a read-only
  system tunnel monitor.
- Android tunnel validation is separate from the desktop proxy runtime. The
  desktop gateway is represented by tunnel crates and the Devices surface.
- Proxy startup uses `ProxyLaunchConfig::try_from(&DaoSettings)` for runtime
  config and a `ProxyPolicyConfig` snapshot for Rewrite, Breakpoint, Map,
  Throttle, and No-Cache behavior.
- Traffic records flow through Tauri events into frontend stores. Dropped
  traffic telemetry is emitted through `traffic-dropped`.
- Proxy detail supports structured JSON viewing through
  `src/lib/workers/jsonStructure.worker.ts`, with Pretty, Raw, and Hex fallbacks.
- Notes persistence and editable replay commands exist; HAR export remains
  frontend-only and should either gain a native contract or be documented as UI
  local export.
- Vite dev watch intentionally ignores non-frontend paths so `.trae`, `.agents`,
  docs, Rust, and generated files do not trigger frontend reloads.

## Skill Routing

- Use `$qianlier-dev-flow` for multi-file implementation, cleanup, or review.
- Use `$qianlier-tauri-rust` for IPC, service lifecycle, native APIs, settings,
  Rust DTOs, or workspace changes.
- Use `$qianlier-svelte-ui` for Svelte, stores, CSS, layout, or visual
  validation.
- Use `$qianlier-proxy-debug` for startup, CONNECT/TLS, forwarding, body capture,
  traffic recording, or response rendering failures.
