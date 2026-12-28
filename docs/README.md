# Documentation Index

This directory contains current product documentation. Code and tests win when a document disagrees with implementation; update the affected document in the same change.

Follow the [native host and legacy differences](gpui-migration.md#host-differences).
The
native command and service directories are in `backend/src/`. Read the
[IPC reference](ipc-protocol.md) at the boundary marked for each host.

## Normative Documents

| Document | Owner | Update trigger |
|---|---|---|
| [Architecture](architecture.md) | application architecture | module, dependency, or runtime flow changes |
| [Network analysis](network-analysis.md) | native inspector and proxy | timing, statistics, DNS and load-test semantics or limits |
| [Native and legacy IPC contracts](ipc-protocol.md) | Rust host and archived WebView API | command, event, DTO, or error changes |
| [Persistence Policy](persistence-policy.md) | session data lifecycle | storage format, retention, or privacy changes |
| [Memory Budget](memory-budget.md) | traffic memory/retention limits | capture window, body caps, buffering, or cache bounds |
| [Settings Capability Matrix](settings-capabilities.md) | settings truthfulness | setting visibility or runtime ownership changes |
| [Devices and VPN](gpui-devices.md) | pairing, live tunnel sessions and VPN diagnostics | gateway lifecycle, authorization or device UI changes |
| [Standalone system integration](gpui-system.md) | menus, notifications, tray and window placement | host action or lifecycle changes |
| [HTTPS MITM Design](https-mitm-design.md) | proxy/TLS behavior | CONNECT, certificate, TLS, or body capture changes |
| [Verification Workflow](verification-workflow.md) | test/fixture strategy | verification tiers, scenario corpus, or fixture generation changes |
| [Design Fidelity Standard](design-fidelity.md) | retained Svelte preview | design tokens, preview mock corpus, i18n, or route visuals change |
| [Icon and Status Semantics](design/icons.md) | desktop icons and shared status model | icon resources/licensing, status classification, text-to-icon audit, narrow budgets |

## Desktop migration

Start with the [native desktop entry point](../README.md) and [mount and ownership map](gpui-migration.md).
The Rust workspace is authoritative for native package boundaries. WebView,
Android and historical packaging instructions apply to their respective
hosts only. See the [verification workflow](verification-workflow.md) for
separate desktop, retained frontend and device evidence.

## Operations

| Document | Purpose |
|---|---|
| [Model Context Inventory](model-context-inventory.md) | AI/model context entry points, stale context warnings, and maintenance rules |
| [Proxy Test Endpoints](proxy-test-endpoints.md) | external response-format verification matrix |
| [Android Tunnel Validation](android-tunnel-validation.md) | lightweight Android-to-desktop transport verification |
| [iOS Tunnel Feasibility](ios-tunnel-feasibility.md) | iOS Network Extension feasibility, entitlements, and phased plan (C3 research) |
| [Runtime Logging](runtime-logging.md) | tracing targets, key runtime events, and stability/performance diagnosis workflow |
| [Startup Performance](startup-performance.md) | paired release measurements and interaction evidence |
| [Solo Workflow](workflow-solo.md) | one integration branch and PR per release, Git hooks, changelog discipline, AI session rituals |
| [Roadmap](roadmap.md) | execution plan: industry feature matrix, verified current state, prioritized work batches |
| [Release](release.md) | manual native validation matrix, signing requirements and blocked installer formats |
| [Network Extension](network-extension.md) | macOS `NEFilterPacketProvider` system Capture: two-step activation, UDS frame protocol, signing/bundle-id traps |

## Design Backlog

| Document | Purpose |
|---|---|
| [Tunnel Gateway Implementation Plan](tunnel-gateway-implementation-plan.md) | executable plan for remote device gateway, tunnel relay, and proxy/MITM integration |
| [Native Interaction Tasks](native-interaction-review-tasks.md) | Tauri-native UX backlog; check implementation before executing old items |
| [UI Layout Review](ui-layout-review.md) | measured desktop layout backlog based on `design-preview.html` |

## Lifecycle Rules

- Keep architecture facts out of planning documents; link to `architecture.md` instead.
- Completed task plans are deleted after their durable decisions move into a normative document.
- Do not keep generated review reports or dated implementation transcripts in the repository.
- `design-preview.html` is a reference prototype, not a runtime or contract source.
