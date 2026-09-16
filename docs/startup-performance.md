# Startup Performance

This document captures the startup instrumentation, the current launch
budget, and the discipline for profiling cold starts. It is the source of
truth for the `startup.*` trace vocabulary; keep it in sync with
`src-tauri/src/setup.rs`, `src-tauri/src/startup_trace.rs`,
`src-tauri/src/commands/startup.rs`, and
`src/lib/utils/startupPerf.ts`.

## Correct launch modes (measure the real path)

Tauri selects its frontend URL at **compile time**, not from the cargo
profile:

- **Development**: launch with `pnpm tauri dev` (Tauri CLI builds with the
  dev profile and runs Vite at `devUrl` = `http://localhost:1420` for you).
  Running `target/debug/qianlier` directly works only while a dev server is
  already listening on port 1420; otherwise WebKit fails the provisional
  load with `-1004` (can't connect) and the window stays white forever.
- **Production**: the app is compiled with the `tauri/custom-protocol`
  feature, which embeds `dist/` and serves it from `tauri://localhost`.
  `cargo build --release` alone does **not** set that feature, so a
  `target/release/qianlier` built that way still points at
  `http://localhost:1420`. Use the Tauri CLI, or:

  ```bash
  pnpm build
  cd src-tauri && cargo build --release --features tauri/custom-protocol
  ```

  A genuine production binary contains the hashed asset names from `dist/`
  (e.g. `assets/index-*.js`) and does not reference `localhost:1420`.

White-screen reports must first be checked against this distinction before
being treated as a performance regression.

## Current budget (cold start, production binary, local measurement)

Measured on the author's machine by launching the embedded
`custom-protocol` release binary directly, with frontend marks relayed to the
unified process timeline (terminal output). Relative timings vary by
machine; the stage ratios are what matter.

```
since process exec
  ~160–230 ms  runtime start → setup start (exec, dynamic loader, AppKit)
  200–203 ms  backend settings → traffic store → service (init_app: ~2 ms)
  ~210 ms     setup_complete (tray, window, webview created)
  ~500 ms     webview_load_started (WebKit process warm-up)
  ~502 ms     navigation responseEnd / domInteractive
  ~505 ms     webview_load_finished (on_page_load)
  ~511 ms     first-contentful-paint
  559–564 ms  main entry → Svelte app module → mount complete
  ~575 ms     event listeners attached, session-list IPC dispatched
  ~581 ms     first session-list projected → splash fade begins
  ~770–782 ms splash removed (post-fade) → workbench interactive
```

Interpretation:

- Rust backend init is negligible (~2 ms inside setup; see
  `startup.backend.*` step timings).
- The dominant cost before first paint is WebKit/webview process cold start
  (~290 ms from setup complete to load started) plus HTML/JS evaluation.
- The entry chunk is small after route code-splitting (~153 KB raw / ~56 KB
  gzip); the workbench view (~82 KB) is its own lazy chunk.
- IPC relay latency for UI marks is ~1 ms; it does not perturb the timeline.

Earlier "10 s white screen" readings came from running a dev-configured
binary without a Vite server (`-1004` failure), not from a real cold start.

## Instrumentation

### Process-wide timeline

`src-tauri/src/startup_trace.rs` exposes `StartupTimeline`, a cheap
`Clone`-by-`Arc` recorder anchored once in `run()` before the Tauri builder
is created (`startup_timeline.anchor()`). It is `.manage()`d on the builder
(before build) so webview IPC can resolve it during `on_page_load`, and the
same instance is passed into `init_app`.

Three log families, all under the `qianlier_startup` target and mirrored to
stdout via `eprintln!` so cold launches are readable without the
subscriber:

- `startup.backend.<stage>` — `setup.rs` init steps; carries `step_ms`
  (since previous mark), `total_ms` (since backend init began), and
  `since_process_ms`.
- `startup.native.<stage>` — non-backend native milestones:
  `setup_start`, `setup_complete`, `webview_load_started`,
  `webview_load_finished`.
- `startup.ui.<stage>` — webview marks relayed over the `startup_stage`
  Tauri command (`src-tauri/src/commands/startup.rs`). Carries the original
  `ui_elapsed_ms` (webview `performance.now()`), the aligned
  `since_process_ms`, and `ipc_latency_ms`.

Clock alignment: webview marks send both a `performance.now()` value and a
`Date.now()` wall reading. On the first UI mark the backend computes an
offset mapping the webview monotonic clock onto the native
elapsed-since-process-start axis using paired wall-clock readings; later
marks reuse that offset.

`StartupTrace` (in `setup.rs`) remains the per-setup stopwatch that feeds
`startup.backend.*`, writing through the shared timeline.

### Frontend marks

`startupMark()` / `startupNow()` in
`src/lib/utils/startupPerf.ts` are webview-safe: in a Tauri window each mark
is both logged (`console.info("startup.ui.<stage>")`) and relayed to the
`startup_stage` command fire-and-forget (relay failures are swallowed, so
instrumentation can never break launch). Browser preview logs only.

`main.ts` calls `startupMarkNavigationTimeline()` after mount, which records
`nav_response_end`, `nav_dom_interactive`, `nav_dom_complete`,
`nav_load_event_end`, `paint_fp`, and `paint_fcp` using Navigation Timing
and Paint Timing APIs.

### Splash gate

`index.html` contains a zero-JS inline splash (`#app-splash`) styled with
the brand dark background so it can paint as soon as the HTML parses. The
window itself uses the same `backgroundColor` in `tauri.conf.json`, so the
pre-HTML window is dark instead of white.

`src/lib/utils/splash.ts` fades the splash only after both:

1. `markShellReady()` — the Svelte shell has mounted (`App.svelte`
   `onMount`), and
2. `markRecordsReady()` — the first session-list load has settled
   (`trafficStore.recordsLoaded`, including mock/fallback paths).

An 8s fallback timer (`armSplashFallback()` from `main.ts`) forces removal
if either signal never arrives; splash lifecycle emits
`splash_shell_ready`, `splash_records_ready`, `splash_fade_start`, and
`splash_removed`.

## Profiling checklist

1. Use the correct launch mode (above). When in doubt, verify the binary
   embeds assets (`strings target/release/qianlier | grep
   'assets/index-'`) and does not contain `localhost:1420`.
2. Cold-start the binary a few times; read `since_process_ms` for
   `webview_load_started`, `paint_fcp`, mount, and `splash_fade_start`.
3. For a stage slower than expected, add a finer `startupMark()` at the
   boundary and read the aligned `since_process_ms`/`ipc_latency_ms`
   output.
4. Prefer deferring non-critical work over parallelizing already-trivial
   work: backend setup is not the bottleneck, WebKit cold start and
   front-end evaluation are.
5. Keep route/component imports lazy unless they are needed on the initial
   workbench screen; watch the entry chunk size in `pnpm build` output.

## Future work

- Persist a startup trace summary (JSONL under the per-user data directory)
  so field reports can be analyzed without a terminal.
- Add an opt-in WebKit console bridge so `console.*` startup messages appear
  in the native log alongside the unified timeline.
- Evaluate showing a lightweight native window immediately and only
  constructing the webview after essential state is hydrated, if WebKit
  process warm-up ever regresses.
