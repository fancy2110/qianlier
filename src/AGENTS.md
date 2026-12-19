# Frontend Rules

Apply these rules to `src/`.

- Use Svelte 5 runes: `$state`, `$derived`, `$effect`, and `$props`.
- For Zustand, initialize local `$state` from `store.getState()`, subscribe, and always unsubscribe in `onDestroy`.
- Never use `$derived(store.getState().value)` as a reactive subscription.
- Put Tauri `invoke` and `listen` calls in typed store/service modules when the behavior is shared. Catch command failures and expose a user-visible error state.
- Defend async selection/detail loading with a version token or cancellation so stale responses cannot replace newer state.
- Keep repeated desktop controls dense and dimensionally stable. Use the tokens in `src/app.css`; do not add arbitrary spacing values when an existing token fits.
- Preserve panel containment: flex/grid children that can shrink need `min-width: 0` or `min-height: 0`, and long URLs need explicit overflow behavior.
- Use Lucide or the existing icon convention for icon controls, with a title/tooltip for unfamiliar actions.
- Validate UI changes with `pnpm check`, `pnpm build:web`, `pnpm check:layout`, and browser screenshots at desktop and narrow supported widths.
