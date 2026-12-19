# Startup performance

Measure process launch to interaction in production builds on the same machine.
The old WebView measurement of roughly 770–782 ms is historical context only.
The initial comparison target is a native median no slower than the measured
legacy median. Investigate regressions with traces before making a release decision.

## Paired cold runs (F2)

1. Use separate clean worktrees and dedicated accounts or resettable copies
   of the same isolated configuration. Record SHA, architecture, OS, locale,
   window dimensions, storage flags, fixture count, power and cache conditions.
   Check proxy recovery and port release before each run. Never time compilation.
2. Use a production `6c10f6a` bundle with embedded assets (`tauri/custom-protocol`)
   and the [locked native release](release.md). The standalone native executable
   needs no Vite server. Run five cold launches per build under identical
   conditions. Record the cache reset method and label warm runs separately.
3. Use a common monotonic origin at process exec. Save the process start time
   and per-launch trace with the first presented window frame, backend/service
   ready, first successful list interaction and asynchronous recovery completion.
   Correlate Instruments and a screen recording with application markers.
   The old `startup.*` and WebView splash marks apply only to the old binary.
   For GPUI, `Backend::open` schedules recovery independently. A window request,
   a render call or service creation cannot prove presentation or interaction.
   Record missing timestamps as blocked and request host instrumentation.
4. Record elapsed milliseconds from exec. Include failed launches, blank frames,
   hangs and retries in the report. Keep the ten successful samples and their
   source logs identifiable. Do not substitute an empty recovery marker with
   the first-frame time.

Use this CSV header with `track` equal to `legacy` or `native` and `run`
numbered 1 through 5 per track.

```csv
track,run,first_frame_ms,service_ready_ms,interactive_ms,recovery_done_ms
```

`python3 -B scripts/verify_performance.py startup /path/to/metrics.csv` checks
the sample counts and positive finite durations and prints each median.
The calculator does not collect timings or judge subjective responsiveness.
Report individual samples and unexplained slow phases alongside the medians.
