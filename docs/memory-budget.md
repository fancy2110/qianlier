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
  -> Backend relay task
       -> TrafficStore (Rust, owned)    hot + cold tiers, single source of truth
       -> revision watch
            -> GPUI inspector           summary rows and selected detail
```

- `TrafficStore` is the authoritative store with two resident tiers:
  - **Hot tier** — full records, newest first, bounded by both byte budget and
    count. Search/filter/HAR/detail that hit the hot window need no disk IO.
  - **Cold tier** — body-less `TrafficListRecord` summaries for records that
    left the hot window. Full payloads (including bodies) are spilled to a
    local SQLite cache and paged back on detail open.
- `desktop/src/inspector.rs` projects compatibility DTOs into `Row` values
  without retaining raw packet vectors, headers, bodies or WebSocket payloads.
  The compatibility DTO itself can carry raw data, so measure transient copies.
  Filters count all matches and select at most 5000 matching records before
  tree grouping. Group headers and terminal CONNECT buckets have no record
  payload and do not consume the 5000-session display quota; bucket counts are
  distinct IDs in the displayed window. Only the open filter dimension builds
  a choice list, using IDs and labels from both tiers.
  Window-local named scopes keep the selected IDs without holding records.
  `uniform_list` virtualizes row elements. Detail is loaded by stored ID
  through `TrafficStore::get_by_id`, with one spill read for a cold ID.

## 2. Steady-state budget

[Timing](network-analysis.md) charges detail allocations to the record and
adds a fixed measurement projection with 11 optional durations to each native
summary. An open streaming response can retain one additional copy of the
provisional record until close. Open statistics use one selected duration per
valid sample and two buckets per group. The selected gzip decoder streams
to a sink with a 2 MiB input and 8 MiB output limit. Load tests stream and
discard bodies and keep at most 28 successful durations.

| Pool | Budget | Bound |
| --- | --- | --- |
| `TrafficStore` **hot** full records (Rust) | 256 MB | byte budget **and** count cap |
| `TrafficStore` **cold** summaries (Rust) | ~30 MB | `MAX_COLD_RECORDS = 50_000` body-less rows |
| Spilled full bodies on disk | bounded | `body_spill.db`, 7-day retention + 50k row cap |
| Single request/response captured body | 2 MB default | `max_body_capture_size` |
| Native summary list | ~128 MB | 5000 matching rows plus group headers |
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

1. Insert newest at front of the hot tier. Replace a hot Proxy ID in place.
   On restore, keep the first full entry for each ID in newest-first file
   order and apply limits after configuring spill. Reuse an existing cold
   copy on repeat restore to preserve newer annotations. A fresh arrival of
   a cold ID removes its old session summary and becomes hot. After restore
   and eviction, shrink excess hot vector capacity toward `MAX_RECORDS + 1`.
   This releases oversized storage reused from the deserialized rows and
   leaves room for insertion before eviction at the count limit.
2. Track a rolling approximate byte size of hot records, including packet allocations (computed **before**
   moving the record into its `Arc`).
3. While the hot tier exceeds the byte budget **or** the count cap, pop from
   the tail (oldest). The single newest record survives even if oversized.
4. Each evicted proxy record:
   - With body spill enabled — the full record is upserted into
     `body_spill.db`, a body-less summary is pushed to the cold tier, and the
     cold list is capped at `MAX_COLD_RECORDS` (dropping a cold summary also
     deletes its spilled row, leaving no orphans).
   - With body spill disabled — the record is dropped outright (hot-only).
   - Capture/VPN raw packets are never spilled; they stay hot-only and are dropped
     on eviction.
5. The estimate includes retained body data and header/string lengths.
   It excludes cold indexes, temporary deserialization buffers and external
   references. A spill write can take time and can fail. Eviction still
   enforces both limits if the cache is unavailable.

Defaults:

- Hot: `MAX_RECORDS = 5000`, `MAX_TRAFFIC_MEMORY_BYTES = 256 MiB`.
- Cold: `MAX_COLD_RECORDS = 50_000` resident summaries.
- Disk spill: `body_spill.db` in the app config directory, retention
  `DEFAULT_RETENTION_DAYS = 7`, pruned on open and by the cold cap.
- `MAX_BODY_CAPTURE_SIZE = 2 MiB` (down from 10 MiB).

Body spill is controlled by the `body_spill_enabled` setting (default on) and
is independent of the opt-in engine persistence (`storage_enabled &&
full_persistence`). Disabling it drops the cold index and invalidates pending
history reads for removed records even if deleting the disk rows fails.
Surviving hot records keep their revisions.

For buffered HTTP bodies, `BodyRecord::from_bytes` retains up to the capture
limit, marks a shorter capture as truncated and records the original byte
length in `size`. The forwarding buffer limit is separate (16 MiB). For
ordinary forwarding, a larger known-length body streams directly. An
unknown-length body crossing that limit streams its buffered prefix, the
crossing chunk and the remainder. Neither case keeps a complete inspection
copy. The response records `body_omitted`. The request uses
`RequestRecord::body_omitted()` to distinguish unretained uploads from
complete empty captures. The serialized marker is an empty body with the
truncated flag. Size zero on that marker means unknown. Legacy missing
bodies with a positive declared length or transfer encoding also fail the
completeness check. Legacy missing bodies without those clues cannot be
distinguished from empty uploads.

A header or status rewrite leaves response bytes intact. An explicit
`SetBody` rule substitutes the configured bytes before the response
breakpoint. The editor receives the complete UTF-8 text only when buffered,
at most 2 MiB and text-compatible (a missing content type is permitted).
A complete empty response is editable. Binary, invalid UTF-8, oversized
and streaming responses can only be forwarded unchanged or aborted. A stream
over 16 MiB can resume before EOF, including after approval. The inspection
copy then omits the response body.

### Native body previews

The selected request or response admits 2 MiB of input, at most three
content codings and 2 MiB of output per decoding stage and after charset
conversion. For larger captures only the first 2 MiB are available in Hex
and its search, and body copy is disabled.

The source index stops at 150,000 display segments of at most 2048 UTF-8
bytes each. An oversized grapheme stops layout with a visible warning.
The focused detail shares logical lines with its background layout job.
Width and font changes rebuild the index using the measured body viewport.
Only visible segments are shaped, including when soft wrapping is off.
Search and copy operate independently of these display breaks.
XML indentation is limited to 64 levels and 65,536 events. JSON retains
the separate pretty-print limit of 8 MiB.

Raster dimensions are limited to 4096 per axis. Pixel buffers use a 32 MiB
budget with space reserved for conversion or animation compositing, and
at most 120 frames. Frame delays have a 20 ms floor. SVG uses at most
256 KiB of XML, 2048 nodes, 24 ancestor levels, 16,384 path segments and
a 768-pixel output edge. Rasterizer and codec internals can allocate
additional scratch space.

Only a selected conditional 304 triggers a history search. It checks
shared hot records, then up to four cold candidates in storage order with
the same URL and device. Only a fifth qualifying summary is inspected to
report remaining candidates. Missing or unreadable details consume slots. Existing source-app ID/name projections eliminate
only candidates that cannot match the current source app; missing projected
values remain conservative when they do not prove a conflict. Cold detail
reads are sequential and the full matcher remains authoritative. The
inspector retains the matched ID, lookup counts and evidence flags,
without retaining the historical body. Explicit activation reopens the
detail and permits one additional read if its revision has changed. A mismatch visible only in full detail can still place the sole
valid response beyond the four-candidate limit.

### HAR, replay and connection buffers

- HAR input and serialized output each have a 64 MiB limit including JSON
  escaping and Base64. The file reader probes one additional byte. Import
  and export allow 5,000 entries, and an explicit export selection accepts
  at most 5,000 IDs before deduplication. Each header or query collection
  allows 1,024 items. Checked text fields allow 64 KiB each. Each decoded
  request or response body allows 16 MiB. Import further applies
  `capture_body` and `max_body_capture_size` (default 2 MiB).
- Import validates all entries together before insertion. Input, decoded
  records and parsing buffers can coexist. Export holds hot references,
  reads selected cold records one at a time and encodes outside the store
  lock. The file cap alone cannot bound peak RSS.
- Replay keeps at most the configured response prefix while counting chunks
  through EOF. This limit bounds retained payload, not total network bytes
  or elapsed time. The user can cancel an open stream.
- Each window can retain one in-memory request editor per visited source,
  including the editable body and undo history. These copies add to the hot
  store budget. Leaving releases preview tasks and source/result references.
  Losing the source, clearing the dataset or closing the window evicts the
  draft. Native replay children can include credentials, so automatic snapshots
  and cold spill exclude them. Evicted results expire. Explicit HAR exports
  are separate user actions and can include sensitive traffic.
- HTTPS inspection probes at most 64 KiB of ClientHello for up to five
  seconds. WebSocket capture allows 1,024 frames, 64 KiB per frame and
  total payload up to the smaller of 2 MiB and the configured body limit.
  Hitting a limit stops capture and marks the result incomplete while
  forwarding continues. These limits exclude frame metadata and copies.
- Capture retains up to 16 KiB per packet. Path grouping uses at most
  five directory levels within the first 512 path bytes, excluding query
  and fragment, and keeps any remaining path on the leaf. Tree grouping is a
  display-only projection: each session keeps its own ID, fold keys contain no
  row index, count, latest time or first member ID, and clearing or switching
  datasets releases fold and arrival state while keeping the path preference.

### Native preview limits

JSON inspection checks the whole document before paging. The limits are
2 MiB, 200,000 nodes and 128 levels. The parser can reject a document
earlier at its recursion limit. Pages contain 100 entries and search
retains at most 1,000 matches. Image input is capped at 2 MiB. The decoder
is configured for at most 4096 pixels per side and a 32 MiB allocation
budget. This does not bound all texture copies or process memory.
The inspector releases its temporary hot snapshot before grouping and
filtering. The selected packet has a separate detail lifetime. Clear
invalidates both pending refresh and detail work.

## 4. Hot-path buffering rules

- Request/response bodies captured for inspection are capped by
  `max_body_capture_size`; larger bodies are forwarded but only the prefix is
  retained.
- Forwarding itself stays streaming. Avoid `body.collect()` of the *full*
  response on paths where size is unknown/unbounded; where a buffered body is
  required (rewrites/breakpoints), the forwarding buffer limit is 16 MiB.
- Storage disabled means **no per-record work**: no SQLite inserts and no JSON
  serialization. The engine forwards records straight through.
- Traffic channels use bounded capacity where practical; an unbounded channel
  is acceptable only between tasks that run back-to-back with no await gap that
  could let it grow.

## 5. Disk is for retention, not for hot reads

- The body spill cache (`body_spill.db`) is a **session-level disk cache**, not
  a durable capture log: it extends the browsable history past the hot window
  while keeping resident memory bounded. It is pruned by age/count. An
  explicit clear requires deletion to commit while the cache is enabled.
  Turning the setting off attempts deletion and can leave rows on disk.
- Engine disk capture (`storage_enabled && full_persistence`) uses the separate
  SQLite store and is opt-in/off by default. These two disk paths must not be
  conflated.
- Detail open of a cold record does exactly one primary-key read from the spill
  cache; lists, filtering, and tree building never touch disk.
- Session snapshots serialize borrowed hot Proxy rows in order through a
  128 KiB write buffer. The writer flushes a private temporary file in the
  session directory before atomically replacing `session_store.json`. A write,
  flush or replacement failure leaves the previous snapshot in place.
  This does not guarantee durability after power loss.
- With `full_persistence` enabled, each nonempty validated HAR import writes
  one snapshot under the store lock. Count and byte limits and spill still
  apply after each entry. Individual live inserts, hot annotations and clears
  still write a full snapshot synchronously. Incremental persistence for live
  traffic remains a separate goal. Measure bytes rewritten and lock time
  separately from peak memory.

## 6. What must not regress

- Filtering scans summaries from both tiers without decoding bodies or
  reading disk. Sorting can cost O(n log n) before the display cap.
  Grouping uses the capped projection and rendering uses the viewport.
- Opening one detail is one bounded `get_by_id` call (one PK read when
  cold).
- Hot byte/count bounds and cold spill round-trip/prune are covered by unit
  tests that insert oversize records and assert the bounds and body paging.

## Native load and retention evidence (F1)

Generate a reproducible input in a **new** scratch directory with
`./scripts/verify_fixtures.sh` followed by
`python3 -B scripts/verify_performance.py session "$DIR/session_store.json"`.
The generator cycles the exported Rust HTTP text fixtures and adds searchable
row IDs. The file is for isolated test accounts only. It never changes app
settings or overwrites an existing session. Use a separate copy per build
with full persistence enabled before launch. Confirm 5000 loaded hot rows
and detail IDs `f1-5000` to `f1-0001` before measuring.

Record empty release RSS first. For three rounds scroll end-to-end, select
and check both ends, search and switch tree/list. Record the visible range,
rendered element count, first and last IDs, missed frames and intervention
times on video. Add controlled records past eviction, clear and repeat.
Check bounded viewport prefetch and correct selection as data changes.
Record the window size, scale, language, CPU, peak and steady RSS, spill
and persistence settings and duration. With PID set to the measured process,
sample from another terminal and use Instruments to inspect retained objects
and main-thread stalls.

```bash
while kill -0 "$PID" 2>/dev/null
do
  date -u '+%FT%TZ'
  ps -p "$PID" -o pid=,rss=,%cpu=,etime=
  sleep 1
done > rss-kib.log
```

Compare the roughly 512 MB steady target and the under-1 GB multi-day limit
separately. A short sample cannot establish long-run stability.

## Request scripts

At most four executions including dry runs may be active. Each uses a
fresh QuickJS runtime on a blocking worker with a 12 MiB heap limit,
256 KiB stack limit and 100 ms interrupt budget. The caller stops waiting
after 200 ms. The permit stays with the worker until it exits. Execution
is synchronous and creating promises invalidates the result.
Limits are 16 KiB of source, 8 KiB per URL, 256 headers totaling 32 KiB,
64 KiB of editable body and 384 KiB of serialized output. Body access also
respects the configured capture limit for incoming buffered data. Streaming
uploads are never collected just for scripts. A preview displays up to
1,024 characters per side including at most 256 characters of body text.
