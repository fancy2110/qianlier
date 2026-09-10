# Memory Budget & Retention Policy

Target: a capture session that runs for days stays **under 1 GB resident
memory**, with a practical steady-state target of **~512 MB**, without making
common operations (search, select, scroll, detail) feel slower.

This document is the normative contract for anything that retains traffic
data, buffers bytes on the hot path, or grows keyed by traffic volume. Update
it together with the code when the limits change.

## 1. Where traffic memory lives

```
proxy handler
  -> unbounded mpsc (engine)            transient, back-to-back
  -> per-record TrafficStorage::save    SQLite; no-op when storage disabled
  -> unbounded mpsc
  -> broadcast(1024) in the app
  -> setup relay task
       -> TrafficStore (Rust, owned)    the single source of truth
       -> Tauri event "traffic-record"
            -> trafficStore (frontend)  summaries only
```

- `TrafficStore` keeps the authoritative records.
- The frontend list keeps **summary rows only**; bodies and headers are fetched
  on demand with `get_traffic_detail` and are never part of the steady-state
  list.
- `get_traffic_records` projects a body-less `TrafficListRecord`;
  `get_traffic_detail` returns one full record.

## 2. Steady-state budget

| Pool | Budget | Bound |
| --- | --- | --- |
| `TrafficStore` retained records (Rust) | 256 MB | byte budget **and** count cap |
| Single request/response captured body | 2 MB default | `max_body_capture_size` |
| Frontend summary list | ~128 MB | same count cap as Rust, summary rows |
| On-demand detail payloads | transient | one/few records, dropped on close |
| Cert cache | 256 host certs | LRU |
| HTTP response cache (if re-enabled) | bounded | LRU with byte cap, never a raw `HashMap` |
| Channels / in-flight streams | bounded | connection/stream caps, timeouts |
| Runtime, SQLite, TLS, misc | ~100 MB | existing caps |

Headroom to 512 MB comes from the fact that most bodies are far below the
2 MB cap and that list summaries are small. The byte budget, not the count cap,
is the real guarantee: count alone (the old behaviour) cannot bound memory when
a handful of responses are multi-megabyte.

## 3. Retention rules

`TrafficStore` eviction on insert:

1. Insert newest at front.
2. Track a rolling approximate byte size of retained proxy records.
3. While the total exceeds the byte budget **or** the count exceeds the cap,
   drop from the tail (oldest).
4. Eviction never blocks the capture loop; size is computed from stored
   metadata (captured body sizes + header/string lengths) with no re-serialization.

Defaults (overridable in code; user-facing settings may follow):

- `MAX_RECORDS = 5000`
- `MAX_TRAFFIC_MEMORY_BYTES = 256 MiB`
- `MAX_BODY_CAPTURE_SIZE = 2 MiB` (down from 10 MiB)

Bodies larger than the capture size are truncated and flagged
`BodyRecord.truncated = true`; the original `size` is preserved so the UI can
show "showing first N of M".

## 4. Hot-path buffering rules

- Request/response bodies captured for inspection are capped by
  `max_body_capture_size`; larger bodies are forwarded but only the prefix is
  retained.
- Forwarding itself stays streaming. Avoid `body.collect()` of the *full*
  response on paths where size is unknown/unbounded; where a buffered body is
  required (rewrites/breakpoints), the buffer is bounded by the capture size.
- Storage disabled means **no per-record work**: no SQLite inserts and no JSON
  serialization. The engine forwards records straight through.
- Traffic channels use bounded capacity where practical; an unbounded channel
  is acceptable only between tasks that run back-to-back with no await gap that
  could let it grow.

## 5. Disk is for retention, not for hot reads

- Disk capture (`storage_enabled && full_persistence`) uses the existing SQLite
  store; it is opt-in and off by default.
- The default session keeps the byte-bounded in-memory window. Extending the
  window beyond memory (spill old record *bodies* to disk, keep summaries in
  memory, page a body back on detail open) is a follow-up; it must not change
  the steady-state budget.
- When `full_persistence` is on, persisting must be incremental/debounced.
  Re-serialising and rewriting the entire session on every insert is forbidden
  (see the persistence policy).

## 6. What must not regress

- List rendering, filtering, and tree building operate on summaries and stay
  O(n) over the retained window with no body decoding.
- Opening one detail is one bounded `get_traffic_detail` call.
- All caps are covered by unit tests that insert oversize records and assert
  the byte/count bounds hold.
