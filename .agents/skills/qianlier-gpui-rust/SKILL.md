---
name: qianlier-gpui-rust
description: Implement and review Qianlier's native GPUI Kit desktop and shared Rust backend. Use for Workspace views and events, focus, keyboard shortcuts, menus, notifications, typed commands, service lifecycle, and traffic models in desktop/ and backend/.
---

# Qianlier GPUI Rust

Start with the owning view and its nearby tests. Source paths below are relative to the repository root.

## Locate the state owner

- [The standalone host](../../../desktop/src/main.rs) initializes GPUI Kit and owns the Tokio runtime, shared `Arc<Backend>` and one-time shutdown. [The library](../../../desktop/src/lib.rs) mounts an `Entity<Workspace>` in the host's Kit Root. Reuse the backend across windows. See the [mount contract](../../../docs/gpui-migration.md#mount-contract).
- Follow `Workspace::render` into `desktop/src/routes/` or `desktop/src/inspector.rs`. Keep drafts, retained input entities, focus handles and subscriptions with the view that owns them. Use stable record IDs for repeated elements. Avoid starting tasks or moving focus unconditionally during rendering.

## Trace commands and events

- Route native intents through [`Workspace::dispatch`](../../../desktop/src/host.rs) with a typed `DesktopCommand`. Share the owning method and its guards across menu, shortcut and toolbar callers.
- Use `cx.notify()` to refresh a changed view. Emit a typed `WorkspaceEvent` with `cx.emit` for the host. Follow the retained `cx.subscribe` and `cx.observe` handlers in [the system adapter](../../../desktop/src/system/mod.rs).
- `Workspace::listen` uses `Backend::revision` to coalesce traffic refreshes. Trace status, notices, drops and breakpoints through [events.rs](../../../desktop/src/events.rs) even when traffic is idle. Apply background results through the GPUI context only while the view, dataset, record and relevant selection or request revision still match.

## Check keyboard and notification behavior

- Retain each `FocusHandle` across renders and attach it to the intended control. See [MenuFocus](../../../desktop/src/ui.rs) for trigger handles and programmatic focus targets. Check Tab and Shift+Tab order, visible focus rings and scrolling in the containing viewport.
- In [the menu adapter](../../../desktop/src/system/menu.rs), bind keys before installing native menus. Keep enabled state, binding lifetime and dispatch guards aligned when the active panel changes. For example, `Workspace::can_toggle_tree` applies to Proxy sessions even when empty. Returning from a network tool should restore exactly one binding.
- Let the active menu, modal or editor handle Escape first, including IME composition. Consume a handled key once. In [notification history](../../../desktop/src/notifications.rs), closing the layer returns focus to the bell and preserves active failures and recovery actions.
- For [report return](../../../desktop/src/inspector/network/mod.rs), track the entry ID and report generation. Restore the live action, the expired entry's title, or the history heading after eviction. Use the bell for empty history. A changed route, dataset or selection keeps its new focus. See [native system behavior](../../../docs/gpui-system.md).

## Keep the backend independent of GPUI

- Use typed Rust calls into `backend/src/commands/` with borrowed [AppState](../../../backend/src/state.rs). Keep commands thin. Put lifecycle and runtime transitions in `backend/src/service/`, traffic identity and retention in `backend/src/model/`, settings in `backend/src/settings.rs` and wire behavior in `crates/proxy/`.
- Release state locks before external I/O. Surface recoverable failures through the owning view and keep sensitive request data out of notices. Follow the [native contract](../../../docs/ipc-protocol.md#native-desktop) and preserve the frozen WebView DTOs.
- For interaction changes, inspect existing Kit coverage in `desktop/src/ui_tests.rs` and `desktop/src/inspector/interactions/`. Distinguish simulated input and focus assertions from native menu and IME evidence in the [verification workflow](../../../docs/verification-workflow.md).
