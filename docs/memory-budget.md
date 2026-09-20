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
       -> TrafficStore (Rust, owned)    hot + cold tiers, single source of truth
       -> Tauri event "traffic-record"
            -> trafficStore (frontend)  summaries only
```

- `TrafficStore` is the authoritative store with two resident tiers:
  - **Hot tier** — full records, newest first, bounded by both byte budget and
    count. Search/filter/HAR/detail that hit the hot window need no disk IO.
  - **Cold tier** — body-less `TrafficListRecord` summaries for records that
    left the hot window. Full payloads (including bodies) are spilled to a
    local SQLite cache and paged back on detail open.
- The frontend list keeps **summary rows only**; bodies and headers are fetched
  on demand with `get_traffic_detail` and are never part of the steady-state
  list.
- `get_traffic_records` returns hot projections followed by cold summaries;
  `get_traffic_detail` returns one full record, reading the spill cache when
  the id is cold.

## 2. Steady-state budget

| Pool | Budget | Bound |
| --- | --- | --- |
| `TrafficStore` **hot** full records (Rust) | 256 MB | byte budget **and** count cap |
| `TrafficStore` **cold** summaries (Rust) | ~30 MB | `MAX_COLD_RECORDS = 50_000` body-less rows |
| Spilled full bodies on disk | bounded | `body_spill.db`, 7-day retention + 50k row cap |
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

1. Insert newest at front of the hot tier.
2. Track a rolling approximate byte size of hot proxy records (computed **before**
   moving the record into its `Arc`).
3. While the hot tier exceeds the byte budget **or** the count cap, pop from
   the tail (oldest).
4. Each evicted proxy record:
   - With body spill enabled — the full record is upserted into
     `body_spill.db`, a body-less summary is pushed to the cold tier, and the
     cold list is capped at `MAX_COLD_RECORDS` (dropping a cold summary also
     deletes its spilled row, leaving no orphans).
   - With body spill disabled — the record is dropped outright (hot-only).
   - Capture/VPN raw packets are never spilled; they stay hot-only and are dropped
     on eviction.
5. Eviction never blocks the capture loop; size is computed from stored
   metadata (captured body sizes + header/string lengths) with no
   re-serialization.

Defaults:

- Hot: `MAX_RECORDS = 5000`, `MAX_TRAFFIC_MEMORY_BYTES = 256 MiB`.
- Cold: `MAX_COLD_RECORDS = 50_000` resident summaries.
- Disk spill: `body_spill.db` in the app config directory, retention
  `DEFAULT_RETENTION_DAYS = 7`, pruned on open and by the cold cap.
- `MAX_BODY_CAPTURE_SIZE = 2 MiB` (down from 10 MiB).

Body spill is controlled by the `body_spill_enabled` setting (default on) and
is independent of the opt-in engine persistence (`storage_enabled &&
full_persistence`). Disabling it clears both the cold tier and the disk rows.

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

- The body spill cache (`body_spill.db`) is a **session-level disk cache**, not
  a durable capture log: it extends the browsable history past the hot window
  while keeping resident memory bounded. It is pruned by age/count and cleared
  on `clear_traffic` or when the setting is turned off.
- Engine disk capture (`storage_enabled && full_persistence`) uses the separate
  SQLite store and is opt-in/off by default. These two disk paths must not be
  conflated.
- Detail open of a cold record does exactly one primary-key read from the spill
  cache; lists, filtering, and tree building never touch disk.
- When `full_persistence` is on, persisting must be incremental/debounced.
  Re-serialising and rewriting the entire session on every insert is forbidden
  (see the persistence policy).

## 6. What must not regress

- List rendering, filtering, and tree building operate on summaries (hot
  projected + cold) and stay O(n) over the visible window with no body decoding
  and no disk IO.
- Opening one detail is one bounded `get_traffic_detail` call (one PK read when
  cold).
- Hot byte/count bounds and cold spill round-trip/prune are covered by unit
  tests that insert oversize records and assert the bounds and body paging.
