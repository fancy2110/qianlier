---
name: qianlier-svelte-ui
description: Implement and review Qianlier Svelte 5 components, Zustand vanilla stores, Tailwind CSS 4 tokens, desktop inspector layouts, and visual interactions. Use for frontend behavior, panel overflow, session/detail presentation, settings UI, or responsive validation.
---

# Qianlier Svelte UI

## Procedure

1. Read `src/AGENTS.md`, the relevant component/store, `src/app.css`, and `docs/ui-layout-review.md` when layout is involved.
2. Trace data ownership before editing: backend DTO, typed store, component subscription, derived view.
3. Implement complete interaction states: idle, loading, success, empty, disabled, and error where applicable.
4. Preserve desktop density and stable geometry. Fix containment at the owning flex/grid boundary, not with arbitrary clipping.
5. Use semantic controls and the existing icon system. Keep labels practical and concise.
6. Run static checks, production build, layout assertions, and browser screenshots using `references/visual-validation.md`.

## Svelte And Store Rules

- Initialize component `$state` from a store snapshot, subscribe, and unsubscribe in `onDestroy`.
- Use `$derived` only for values based on reactive Svelte state.
- Put reusable IPC behavior in store actions and catch failures.
- Guard asynchronous detail requests against stale completion.
- Keep Rust and TypeScript DTO changes in one task.
