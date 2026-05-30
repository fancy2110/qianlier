# Qianlier Codex Context

This file initializes Codex development context from `.trae` materials. It is a compact entry point; source-of-truth ordering is:

1. `AGENTS.md`
2. Current repository code
3. `docs/qianlier-technical-design.md`
4. `docs/ai-implementation-orchestrator-prompt.md`
5. `.trae/verification_report.md`
6. `.trae/specs/*`
7. `.trae/ROADMAP.md` and historical `.trae/documents/*`

Important caveat: `.trae/ROADMAP.md` contains optimistic historical status. Prefer `.trae/verification_report.md` when task completion status conflicts with the roadmap.

## Project Shape

Qianlier is a Rust 2024 GPUI desktop network inspector. The target product is a Charles-like proxy/debugging tool.

Main runtime:

```text
main.rs
  -> Qianlier::init(cx)
  -> boot_tasks
  -> create_new_window_with_size
  -> Root<Home>
       -> AppTitleBar
       -> ToolBar
       -> TrafficPanel
       -> ContentPanel
       -> StatusBar
```

Capture runtime:

```text
ToolBar
  -> Service::connect / Service::disconnect
  -> Service
       -> NetAgent trait object
       -> ProxyService / PcapService / VpnService
       -> broadcast TrafficRecord / DeviceEvent
  -> TrafficStore
  -> UI observes TrafficStore
```

## Key Files

- App entry: `app/qianlier/src/main.rs`
- App init/window: `app/qianlier/src/lib.rs`
- Boot DAG: `app/qianlier/src/boot_tasks.rs`
- Main layout: `app/qianlier/src/home.rs`
- Toolbar: `app/qianlier/src/ui/toolbar.rs`
- Traffic sidebar: `app/qianlier/src/ui/session_list_panel.rs`
- Detail tabs: `app/qianlier/src/ui/content/*`
- Status bar: `app/qianlier/src/ui/status_bar.rs`
- Service protocol: `app/qianlier/src/service/agent.rs`
- Service global: `app/qianlier/src/service/mod.rs`
- Agents: `app/qianlier/src/service/proxy.rs`, `pcap.rs`, `vpn.rs`
- Store/model: `app/qianlier/src/model/traffic.rs`
- Proxy engine: `crates/proxy`
- Settings: `crates/settings`
- UI prototype: `design-preview.html`

## Development Priorities

Codex should work in this order unless the user requests otherwise:

1. Service state and error propagation
2. Traffic ingestion decoupled from `TrafficPanel`
3. Selection state normalization
4. Filter model consolidation
5. Tree identity fix
6. User feedback foundation
7. Proxy reliability
8. PCAP stop semantics
9. Clipboard/HAR/Replay feedback
10. PCAP parsing
11. Non-proxy detail tabs
12. Sensitive-data redaction
13. Persistence policy
14. Settings/runtime synchronization
15. GPUI visual alignment with `design-preview.html`
16. Regression tests and full acceptance

Use `docs/ai-implementation-orchestrator-prompt.md` as the executable task orchestration prompt.

## Implementation Rules

- Prefer existing modules and local patterns.
- UI layer renders and forwards events; business/network logic belongs in service/model/crate layers.
- Use GPUI new APIs only: `Entity<T>`, `App`, `Context<T>`, explicit `Window`.
- Never introduce old GPUI types: `Model`, `View`, `AppContext`, `ModelContext`, `WindowContext`, `ViewContext`.
- Avoid `unwrap()`, avoid panic-prone indexing, and do not silently discard fallible errors.
- Use full variable names.
- Do not create `mod.rs`.
- Do not turn `design-preview.html` into production UI. It is a review artifact.

## Validation Ladder

Prefer the smallest meaningful verification first:

```text
cargo check -p qianlier
cargo test -p qianlier <specific-test>
cargo test -p qianlier
cargo test -p util
./script/clippy
cargo fmt --all -- --check
cargo test --workspace
```

`AGENTS.md` says to use `./script/clippy` instead of raw `cargo clippy`. If `.trae/project_rules.md` asks for raw `cargo clippy`, follow `AGENTS.md`.

If a validation failure is pre-existing, record it as baseline and do not broaden the task just to fix unrelated failures.

## Trae Materials Learned

- `.trae/project_rules.md`: architecture, verification commands, anti-patterns, event-driven GPUI patterns.
- `.trae/skills/rust.md`: Rust error handling, ownership, dependency conventions.
- `.trae/skills/gpui.md`: Entity creation, rendering, subscriptions, async GPUI usage, component patterns.
- `.trae/skills/async.md`: Tokio runtime, cancellation, GPUI async task lifecycle.
- `.trae/skills/network.md`: Proxy/PCAP/TLS architecture and network debugging commands.
- `.trae/specs/ui-redesign-align/spec.md`: toolbar/detail/sidebar/status visual alignment requirements.
- `.trae/specs/session-panel-align/spec.md`: sidebar list/tree alignment requirements.
- `.trae/specs/qianlier-full-implementation/*`: module plan and checklist for service reliability, data architecture, PCAP quality, safety, visual polish, infrastructure.
- `.trae/verification_report.md`: audit of which roadmap items are real versus overstated.
