# Model Context Inventory

This document classifies repository files that are likely to be read by AI
agents. It exists to keep durable context small, current, and explicit.

## Current Entry Points

| File | Status | Use |
|---|---|---|
| `AGENTS.md` | Current | Highest-priority coding and verification rules. |
| `.codex/qianlier-context.md` | Current | Short model bootstrap and latest project summary. |
| `docs/README.md` | Current | Index of normative product documents and live backlog documents. |
| `.agents/skills/` | Current | Task-triggered workflows for development, UI, Tauri/Rust, and proxy debugging. |
| `docs/architecture.md` | Current | Active architecture, runtime ownership, and known product gaps. |
| `docs/ipc-protocol.md` | Current | Frontend/backend command, event, and DTO boundary. |
| `docs/settings-capabilities.md` | Current | Truth table for editable settings and restart-required fields. |

## Historical Or Compatibility Context

| File | Status | Outdated or risky information |
|---|---|---|
| `.trae/project_rules.md` | Compatibility only | Delegates to `AGENTS.md`, `.agents/skills/`, and `docs/README.md`. Use only as a Trae entry point. |
| `.trae/documents/feature-gap-analysis.md` | Historical task pool | Several FG items have since been implemented. It is useful for audit history, not as a current backlog without re-validation. |
| `.trae/documents/ui-review-plan.md` | Historical task plan | Describes an earlier UI cleanup batch. Re-check current Svelte components and `docs/ui-layout-review.md` before acting. |
| `docs/native-interaction-review-tasks.md` | Backlog with completed items | Keep only unchecked items as candidates; checked items and old examples may no longer describe gaps. |
| `docs/ui-layout-review.md` | Design backlog | Still useful for layout principles, but implementation details must be re-measured against current UI. |
| `docs/tunnel-gateway-implementation-plan.md` | Active design backlog under change | Contains phased tunnel work and may be edited by ongoing tunnel tasks. Verify against current tunnel crates and dirty worktree changes. |
| `design-preview.html` | Visual reference only | Do not copy implementation details or treat it as architecture. |
| `app/qianlier/` | Legacy outside active product | Do not use as implementation source unless a user explicitly asks for migration cleanup. |

## Information Already Superseded

- VPN desktop capture is not an active running mode. The app has read-only VPN
  monitoring and compatibility start/stop commands that return unsupported.
- Settings-to-proxy runtime mapping is no longer hand-scattered in service
  startup; `ProxyLaunchConfig::try_from(&DaoSettings)` is the mapping boundary.
- Rewrite, Breakpoint, Map, Throttle, and No-Cache are no longer merely saved UI
  fields; they are converted into a proxy policy snapshot on startup.
- Dropped traffic is no longer frontend-only placeholder state; the backend
  emits `traffic-dropped`.
- Notes persistence is implemented through `update_traffic_notes`.
- Editable request replay is implemented through `replay_request` overrides.
- JSON body work is not limited to plain Pretty/Raw/Hex text views; structured
  JSON parsing and search run in a worker.
- Vite dev reload should be driven by `src/`, `public/`, and `index.html`, not
  `.trae`, `.agents`, docs, Rust sources, or generated files.
- Session list direction intentionally favors compact URL/status scanning. Do
  not reintroduce Method/Time columns from older plans without a new product
  decision.

## Maintenance Rules

- When a historical task is completed, move durable decisions into the owning
  normative document and mark or delete stale plan text.
- Keep `.codex/qianlier-context.md` short; put longer audits in this inventory.
- Do not add dated implementation transcripts or generated review dumps to the
  repository.
- Before executing any `.trae` task pool item, re-check code, tests, and
  normative docs, then update the task text or create a fresh issue-sized plan.
