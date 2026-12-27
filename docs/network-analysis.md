# Native network analysis

## Observation contract

Proxy sessions open **Timing** for a single record or **API stats** for the
current session scope. **DNS lookup** and **Load test** are explicit tools in
the same inspector, opened from the navigation rail's Tools section. The
Capture packet route has no HTTP timing model.

The optional `TimingRecord.network` stores monotonic microsecond offsets.
Only `start_time` anchors an observation to the wall clock. A missing interval
contributes no sample. An observed interval shorter than a microsecond renders
as “<0.001 ms”. The waterfall uses a shared scale. Rows may overlap.

| Observation | Start and end | Limits |
| --- | --- | --- |
| HTTP total | Proxy handling after request metadata setup through response preparation or stream close | Excludes browser rendering and downstream acknowledgement |
| Proxy wait | Awaited request and response decisions and configured throttle sleeps | Only the recorded, sequential pauses enter the wait aggregate. No estimate for pool queueing |
| DNS | Hyper system resolver invocation to completion, including scheduling | Up to 32 returned IPs. Resolver caches, packet timing and TTL are opaque. Literal IPs skip DNS |
| TCP | Start of the HTTP connector for a literal IP, otherwise resolver completion, through the connected stream | Includes address selection and racing attempts. Peer comes from the socket |
| TLS | Connected stream through verified upstream TLS connector completion | Includes negotiation and verification |
| Write | First successful HTTP/1 write call to last successful write return, above TLS | Excludes time before the first successful poll. Kernel delivery is unknown |
| First read | Last write return to first upstream HTTP/1 read with data | May include interim responses. Skip ambiguous early reads and multiplexed socket I/O |
| To headers | Dispatch through parsed response headers | Overlaps setup, write and first read. Neither interval isolates server work |
| Download | First response body poll through observed completion | Includes read backpressure. An empty or incomplete body has no rate |
| CONNECT | Client TLS accept for allowlisted MITM, or opaque upstream dial including any implicit resolution | Separate metrics, exclude relay lifetime. Decrypted child HTTP requests have their own scope |
| Replay | Replay client dispatch through parsed headers and body completion | May decode content. Exclude its bytes from upstream transfer totals |

Only the initiating exchange using the selected connection receives setup
spans. Pool reuse or HTTP/2 sharing retains the connected IP without attributing
setup again. Losing speculative dials have no successful request sample.
Forwarding keeps its pool, verifier and resolver. Setup and transport errors
are classified when observable. A pending stream is updated by ID at close.

HTTP body meters count completed data frames before content decoding, excluding
headers, frame overhead and TLS. Upload counts bytes consumed by the upstream
client. They do not establish receipt by the server. Early responses can leave
upload unknown. Display rates use measured nonempty body bytes and nonzero
write or download intervals. The retained representation may reflect rewrites,
a capture limit or omission. Decode only a complete selected response, with
identity or a single gzip coding, off the UI thread. Gzip input is capped at
2 MiB and output at 8 MiB. Missing, malformed or unsupported data stays unknown.

Server-Timing comes from upstream response headers. Retain at most 16 simple
metric names of up to 64 ASCII characters with finite nonnegative durations in
milliseconds. Omit descriptions. Durations can overlap each other and client
observations. They do not establish CPU or database causes.

## API statistics

Compute from filtered hot and cold summaries on a background task, before the
5,000-session display limit. Use the matching revision only. Select all or
1 minute, 5 minutes, 1 hour or 24 hours ending at the latest matched start.
Compare with the immediately preceding equal interval. The UTC window stays
fixed across dimension drill-down. Click **Filter** to add a dimension and
**Remove filter** to undo. **Slowest** opens the selected phase maximum by
stored ID. Returning to **API stats** from the sidebar preserves the choices.

API groups use the method, lowercase hostname, effective port and literal
path without query or fragment. Remove matrix parameters per segment. Absolute HTTP(S)
request targets take precedence over Host. Relative targets use the captured
host and protocol. Missing HTTP and HTTPS ports default to 80 and 443.
Unknown ports stay unknown. IPv6 addresses use brackets in API keys.
Host groups still merge ports. Port is also a separate dimension.
Userinfo is removed but paths can contain identifiers. Source separates replay, tunnel and proxy traffic
and recognizes the HAR import tag. Protocol uses the captured client version.
Use the dedicated CONNECT stages to exclude HTTP requests from tunnel analysis.
Pending streams, upgrades and WS frames are excluded from API groups.

Count valid samples separately from all group rows. Means use integer
microseconds and percentiles use nearest rank. Failure rate counts transport
errors and HTTP status ≥400 once per known outcome. Upload and download sums
have independent coverage counts. A legacy total is usable when present.
Missing phases stay missing. The largest observed phase mean is a lead with
its own sample count. It excludes total and overlapping time to headers.
Check conditional 304s, unencoded text of at least 16 KiB and responses of at
least 1 MiB for optimization opportunities. These thresholds do not infer
savings or local cache hits.

## Explicit tools

**DNS lookup** accepts one ASCII domain including A-labels, with an optional
trailing dot. Invalid names (including whitespace or ports) are rejected before resolver dispatch, with feedback in the field. A successful empty result is distinct from a resolver failure or timeout. Selecting a domain in Timing explicitly starts the same query.
List up to 64 unique IPv4 and IPv6 results. The 5-second timeout ends the
wait. A system call can finish later. Editing the name, clearing or leaving
the view invalidates older replies. No history updates or DNS configuration
changes occur.

**Load test** requires a reviewed single canonical HTTP(S) URL with a loopback,
RFC1918 or IPv6 unique-local literal, plus explicit authorization for the
read-only endpoint. Only test an endpoint you own or have permission to test.
Use a separate direct HTTP/1 client with GET, no captured headers, cookies,
userinfo, query, fragment, redirects or automatic decompression. Keep results
in the view. The tool never inserts sessions.

| Plan | Requests per second | Max concurrent | Request budget |
| --- | --- | --- | --- |
| Default | 1 | 1 | 4 |
| Stepped | 1, 2, 4 | 1, 2, 4 | 4, 8, 16 |

Space starts without catch-up bursts. Drain one level before the next. Limit
each response to 2 MiB, each request to 3 seconds and a run to 30 seconds.
Stop when at least one third of completed requests fail after at least three
completions in a level. Count non-2xx, oversized bodies, transport failures
and timeouts as errors. Percentiles use successful completions. Throughput
counts all completions over actual elapsed time including the last pacing
interval. Partial runs distinguish starts from completions. Stop, view exit,
receiver closure and run drop cancel outstanding work. The worker shuts down
its task set. Error protection has one local result and one history entry.
A history link targets only the matching live report generation. Editing,
switching panels or clearing makes the old link unavailable. A level with
zero successes has no latency percentiles. Small samples include client and network time and cannot
establish capacity or a server-side cause.
