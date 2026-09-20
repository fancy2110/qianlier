# Design Fidelity Standard

This document defines how the running Svelte/Tauri app stays an exact
implementation of the `Web-Prototype` design package, and how future iterations
must extend the UI without drifting from it. The prototype is the visual and
copy truth; this document is the process that keeps the app aligned with it.

## Scope

- Applies to every route under `src/lib/components/workbench/` and the shared
  shell (`titlebar`, `nav rail`, `toolbar`, `status bar`, dialogs).
- Governs visual styling, bilingual copy, and the design-baseline mock data used
  by the browser preview. It does not change real proxy/capture behavior in Tauri.

## 1. Tokens, never raw values

All color, spacing, radius, and typography derive from CSS custom properties in
`src/lib/styles/tokens.css`. The token file mirrors
`Web-Prototype/assets/app.css` and ships both the dark and light themes.

- Use `var(--token)`. Do not introduce raw hex, `oklch()`, or hard-coded px for
  values that already have a token (surface, border, text, accent, status colors,
  radius, chrome heights).
- Layout-only px (column widths, icon geometry) is acceptable; color px is not.
- When the prototype changes a token, change `tokens.css` once and let consumers
  inherit it. Do not patch individual components.

## 2. Two fixture layers, one boundary

There are two distinct sources of deterministic data. Keep them separate.

| Layer | Location | Consumers | How it changes |
|---|---|---|---|
| Design baseline | `src/lib/fixtures/design/` | browser preview only — exact prototype corpus (rules, scripts, devices, capture packets, sessions) | hand-curated to match the prototype; edited directly |
| Traffic scenario corpus | `crates/proxy/src/fixtures.rs` → `src/lib/fixtures/scenarios.json` → `scenarios.ts` | backend replay, offline verification, proxy/mock sessions | add a scenario in `fixtures.rs`, then `./scripts/verify_fixtures.sh --write` |

Rules:

- The design corpus mirrors the prototype's inline `RULES`/scripts/devices/packets
  tables verbatim, including ordering, counts, hits, and timestamps. It is the
  alignment baseline, so it is allowed to be hand-written.
- Never hand-write proxy traffic records or regenerate `scenarios.json` by hand;
  that path stays backend-generated (see `verification-workflow.md`).
- Never inject Capture design packets into `trafficStore`; packet capture and proxy
  sessions are separate domains. Capture preview data lives only in the capture route.

## 3. Preview data must be `isTauri()`-gated

Design-baseline values exist only to make the browser preview match the
prototype. The real app must never display fabricated state.

- Seed every preview-only value behind `!isTauri()` (or a `preview` const derived
  from it). In Tauri, load real persisted settings, real services, real devices.
- It is correct to show "unavailable" or an empty/real state in Tauri rather than
  a prototype number. Truthfulness beats pixel-match in the desktop build.
- Edits in browser preview are in-memory only; they never call a backend.

The settings store demonstrates the pattern: `previewSettings()`/`localize()`
seed the corpus in the browser, `loadSettings()` invokes `get_settings` in
Tauri, and `reseedPreview(lang)` re-projects bilingual names on language switch.

## 4. i18n: same keys, both languages, no raw key leaks

`src/lib/i18n/strings.ts` holds `zh-CN` and `en` tables. The prototype's
per-page dictionaries are the source for keys and copy.

- Every key must exist in both tables. A missing key renders the literal key
  string, which is a visible defect.
- Parameterized strings use named placeholders (`{n}`, `{host}`) passed through
  `i18n.t(key, params)`.
- Dynamic keys (for example `i18n.t("nav." + id)`) must have every possible
  suffix defined.
- When a prototype page shows an untranslated key (a prototype bug), translate it
  correctly in the app; do not reproduce the bug.
- Bilingual design-corpus names are stored per language and resolved through the
  shared `designName(id, fallback, lang)` helper, not duplicated in components.

## 5. Store and component contracts

- Use Zustand vanilla store actions for cross-component state; do not call
  component-level `setState` for shared data.
- A late-mounted route component must initialize local `$state` from
  `store.getState()`. A vanilla `subscribe()` callback does not fire with the
  current state on subscribe, so subscription alone leaves the first render
  empty.
- Keep route-local, preview-only UI state in runes (`$state`/`$derived`) inside
  the route; promote it to a store only when the status bar or another route needs
  it (as with `deviceStatus` and `captureStatus`).
- Keep IPC DTOs in sync with Rust via generated `ts_rs` bindings; do not widen a
  field on only one side.

## 6. Pixel-alignment loop

1. Run the dev server and capture each route headlessly at `1440×900`
   (deviceScaleFactor 2), dark theme, zh-CN.
2. Capture the matching `Web-Prototype/*.html` page under the same viewport.
3. Compare: chrome, spacing, counts and ordering, badges/icons, empty states, and
   the route-specific status bar. Routes without a prototype footer (Scripts)
   must not render one.
4. Repeat at the narrow breakpoints (900px and 760px) for routes that define
   media queries, and spot-check English on the most copy-dense page.
5. The status bar is route-aware: read each prototype footer's exact groups and
   separators and reuse the shared `.sb-group`/`.sb-sep`/`.sb-right` classes;
   only trailing groups use `.sb-right` (`margin-left:auto`).
6. Match the prototype's element nesting, not just its CSS. The workbench
   detail column renders into an unstyled block wrapper (the app keeps the
   class `.detail-mount`); because that wrapper breaks the flex stretch chain,
   every pane keeps its *natural* content height (the HTML sandbox iframe stays
   at its 150px intrinsic height, the image viewer and WS frames size to
   content) rather than filling the column. Preserve that wrapper and its
   block flow; the wrapper owns vertical scrolling, which is the desktop-shell
   equivalent of the prototype's page-level scroll. Do not "fix" short panes by
   re-introducing a flex fill. Verify heights with DOM measurement, not only
   screenshots, when a pane looks unexpectedly short.

## 7. Verification gates

Run the smallest relevant gate, then broaden for cross-boundary work.

- Frontend-only: `pnpm check`, `pnpm test`, `pnpm check:layout`, `pnpm build`.
- Adding/changing a Rust enum, command, or DTO: `cargo check --workspace`,
  `cargo test -p proxy -p qianlier`, `cargo clippy --lib -p qianlier`,
  `cargo fmt --all -- --check`, and `./scripts/verify_ts_bindings.sh` when the
  TypeScript surface moves.
- Full offline ladder: `./scripts/verify_all.sh`.
- Traffic/proxy behavior also needs the fixtures/replay steps in
  `verification-workflow.md`.

Some proxy tests bind a TCP port or round-trip a file to disk and fail inside a
restricted sandbox; run them with normal filesystem/network permissions before
concluding they are real failures.

## 8. Delivering an iteration

Follow `workflow-solo.md`: small single-purpose Conventional Commits on `main`,
`CHANGELOG.md` updated in the same commit for anything user- or
architecture-visible, and no unrelated files staged. A typical fidelity change is
one of:

- `feat(ui): ...` for a new/updated route or design corpus,
- `fix(ui): ...` for a visual/copy regression,
- `feat(proxy): ...` for a backend capability the UI exposes,
- `docs: ...` for this standard or other normative docs.
