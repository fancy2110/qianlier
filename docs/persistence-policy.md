# Persistence Policy

Traffic details can contain credentials, personal data, and binary payloads. By default Qianlier does not restore sessions. The separate disk cache can still contain complete evicted Proxy records, including sensitive bodies.

## Default

[Timing details](network-analysis.md) can include the actual target, returned
addresses, peer IP, failure information and Server-Timing metrics. They inherit
the record's retention policy. Old records omit `timing.network`. The optional
engine SQLite store adds nullable `network_timing` JSON. Terminal stream updates
require a retained ID and preserve edits. Manual lookups and load reports are
ephemeral. HAR maps measured standard timings, with SSL included in connect
and -1 for unavailable required phases. It omits private timing extensions.

- `DaoSettings.full_persistence` defaults to `false`.
- Sessions, request bodies, response bodies, and Capture/VPN payloads are not restored on the next launch.
- Runtime hot session is bounded by `MAX_RECORDS` (5000) and a
  256 MiB estimate on insertion, same-ID Proxy replacement and full-session
  restore. The newest record may exceed the estimate only when it is alone.
  Evicted Proxy records can move to the disk cache.

## Disk Body Cache (cold tier)

Independent of full persistence, `DaoSettings.body_spill_enabled` defaults to
`true` and controls a session-level disk cache:

- Records leaving the hot window keep a body-less summary in memory. The full
  record (including bodies) is written to `body_spill.db` in the config
  directory. Opening an old record pages that single row back.
- The cache is pruned using a 50,000-row cap and a 7-day retention period.
  Rows are **not restored** as sessions on next launch. Clearing traffic with
  the cache enabled requires a successful delete transaction. Turning the
  option off drops the cold index even if deletion fails and rows remain on disk.
- Capture and VPN records stay hot-only.
- Desktop replay drafts, confirmations and generated results stay in memory.
  A replay child with a replay origin and the native replay client marker is
  excluded from both the spill cache and automatic session snapshots below.
  This includes credentials explicitly sent by the user and data echoed by
  the server. Eviction ends access to that child. A user-initiated HAR export
  can include hot replay children and must be treated as sensitive.
- See `docs/memory-budget.md` for the hot/cold contract.

## Data locations and migration

- The native host resolves application data via `backend/src/settings.rs` and caches `config_dir()` per process. Settings and paired devices are independent of full persistence.
  - macOS: `~/Library/Application Support/qianlier` (`dirs::data_dir()`)
  - Linux/other Unix: `$XDG_CONFIG_HOME/qianlier` or `~/.config/qianlier` (`dirs::config_dir()`)
  - Windows: `%APPDATA%/qianlier` (`dirs::config_dir()`)
  Treat unresolved platform directories as a deployment error. The current fallback to `.` risks writing to the working directory.
- The standalone window writes `desktop-appearance.json` in the same directory on a language or theme click. Only the English and dark mode flags are recorded. Changes take effect even if the write fails. Missing preferences leave Chinese and the Kit theme default in place. No WebView local storage is imported.
- The standalone window stores up to 100 explicitly saved Proxy filters and the five most recently used IDs in `desktop-filters.json`. The file is plaintext and can contain sensitive search text, names, tags and attribute values. No preview rows, unsaved drafts, undo state, device picker scope or favorites-only switch are persisted there. Updates use the same bounded temporary-file replacement as appearance preferences, with a 1 MiB limit. Missing files start empty. Unreadable files are protected from overwrite. Failed saves keep the editor open. Embedded workspaces keep plans in memory.
- `desktop-favorites.json` stores standalone favorite IDs separately (4 MiB limit). Clearing the shared traffic store leaves these preferences and saved filters intact. IDs cannot recover deleted records.
- `SessionManager::with_data_dir` stores paired devices in `devices.json`.
- macOS migration moves missing files from `~/.config/qianlier` without
  overwriting existing ones. Zed session lookup checks the native config
  location first and then `~/.config/zed/session_store.json`. Only migrate
  the session file. Missing pre-tunnel source fields default to Proxy.
  Invalid source values remain errors.

## Full persistence

- With `full_persistence` enabled, hot Proxy records are written to
  `session_store.json`. The active engine also writes `proxy_traffic.db` only
  if `storage_enabled` is enabled. Engine settings take effect at proxy start.
- Proxy-engine note writes require the process-local record identity captured
  with the selected record and the current traffic-store generation. The
  identity travels only in internal Rust relay messages; it is not serialized
  into either store. Imported, replayed, restored, disabled-storage and
  capacity-untracked records keep their existing in-memory/session-store note
  path and do not claim a matching engine database row by ID alone.
- A tracked explicit annotation save validates the captured generation and record
  identity at the in-memory commit point while holding that record's storage
  stripe. Its SQLite annotation update and `TrafficStore` update are one
  synchronous commit section: if Store validation fails, the SQLite transaction
  rolls back; after that section begins there is no async suspension point for
  cancellation to split those two writes. Full-session snapshot replacement
  remains the Store's existing best-effort side effect and is not a joint SQLite
  transaction. For a tracked save, snapshot persistence is deferred until the
  SQLite transaction commits; a commit failure rolls Store values back without
  writing transient values to `session_store.json`. The snapshot remains
  best-effort and is not atomic with SQLite. Replacing the service/storage
  handle does not authorize an old handle to update a different current Store
  record. Desktop adapters must
  invoke the generation-scoped backend save only from the explicit Save action;
  editing an unsaved draft does not persist it.
- Clearing the visible traffic store revokes its active engine database note
  owners without deleting `proxy_traffic.db` rows. The identity registry is
  bounded by `storage_max_records`; when it is full, new records are saved
  without a process-local note identity rather than evicting an identity for a
  still-present SQL row.
- Hot notes and tags are persisted with full sessions. Cold edits update
  the individual spill row. Neither makes cold history restorable.
- Each record retains its complete serialized request, response, timing, and metadata detail.
- Individual additions and clears write immediately. A HAR import validates
  the whole document, applies entries in file order and saves the final hot
  window once before releasing the store lock. Empty or invalid imports do
  not write a snapshot.
- If saving fails, the store logs a warning and retains the in-memory changes.
  The import count reflects accepted entries, including evictions. Restart
  uses the last successfully replaced snapshot. An interruption before
  replacement cannot restore a prefix of the batch. Spill writes remain
  independent of the session snapshot.
- With full persistence enabled, clear first syncs and keeps a private
  same-directory recovery snapshot. Each explicit clear uses a new exclusive
  file containing the then-current eligible hot records. Preparation or
  refresh failure stops before replacing the active snapshot. A failed empty
  snapshot replacement needs no rollback. Only the file owned by the current
  attempt is eligible for cleanup. A retained file is never reused, refreshed
  in place or removed by a subsequent clear. Separate tickets stay bound to
  the original publication epoch for the lifetime of this Store, even after
  a successful clear or a change to full persistence. Preserving a snapshot
  does not preserve the cold tier removed by a later successful clear.
- The enabled spill cache uses one SQLite delete transaction. If it fails
  after writing the empty snapshot, the Store attempts snapshot restoration.
  Even a successful rollback is a failed clear. A failed rollback leaves the
  main snapshot potentially empty and retains the copy for manual recovery.
  Startup never restores a recovery copy automatically. In all failure cases
  hot records, cold summaries and bodies, identities and generation remain live.
- A successful spill commit, or the last required snapshot write without
  spill, makes the clear irreversible. The Store retires the hot and cold
  tiers, advances generation and publication epoch and revokes note owners.
  A subsequent recovery-copy deletion failure is a committed clear with a
  warning. Do not repeat the clear to clean up that file. Disabling full
  persistence leaves prior recovery material alone. The JSON and SQLite
  changes have no joint crash transaction. Clear does not guarantee physical
  erasure or delete user exports.
- Startup restores only records with complete detail, preventing summary-only sessions from opening an empty inspector.

Capture and VPN records are not persisted by this store.

## Device authorization

The desktop gateway stores paired devices in `devices.json` under the same
configuration directory regardless of traffic persistence. The shared
`SessionManager` serializes pairing, revocation and retries. It writes a
same-directory temporary file, syncs its contents, replaces the registry
atomically and syncs the directory on Unix.

A failed save leaves the current authorization list in effect. Revocation
closes the device's connections and invalidates reconnect tokens even if
the file cannot be replaced. The old grant can return on restart until a
save succeeds. The pending flag lives in memory. A retry writes the latest
list, including subsequent pairings, and never repeats a revoke by device ID.

## System Proxy Recovery

For a selected macOS network service, `system_proxy_recovery.json` records
the original and applied Web and Secure Web proxy state, including the
PAC, SOCKS, auto-discovery and bypass environment. The writer preserves
existing bypass entries, adds managed local exceptions and restores the
original list on a matching snapshot. PAC, SOCKS and auto-discovery are
read for conflict detection. Stopping capture leaves network settings alone.

Normal exit and the next launch after an unclean exit attempt restoration.
Do not overwrite outside changes. Compare the environment as well as the
HTTP and HTTPS slots for current snapshots. Older snapshots without an
environment use the legacy slot comparison.

## Contract

- Changing the setting updates both `DaoSettings` and the live `TrafficStore`.
- Disabling persistence stops subsequent writes; it does not implicitly delete an existing file.
- `clear_traffic` returns a storage error instead of reporting success when
  clearing the full-persistence snapshot or temporary spill cache fails. It
  does not delete historical proxy-engine SQL rows; those rows are retained by
  policy and are not a source for the desktop session list or detail view.
- Changes to the record schema require a compatibility or migration decision and a test.
- Rewrite, Breakpoint, and Map rules are persisted inside `dao_settings.json` using stable rule IDs and the canonical DTO documented in `ipc-protocol.md`.
- Legacy rules using `pattern` are migrated to `url_pattern`. Legacy rewrite rules containing only the old placeholder `action` string are retained but disabled because that value did not describe an executable rewrite. Review and replace the action before enabling them.

## Verification

Run `python3 scripts/verify_native.py compat` on macOS or Linux. It requires
passing tests in both `compat_home` and `compat_storage`. Home tests re-exec a
fresh child and assert actual resolved paths before writing. XDG alone does
not isolate macOS. Use only disposable fixtures under `backend/tests/data/compat/`.
Check the following separately in an isolated application account.


1. With persistence disabled, capture traffic, restart, and verify no prior detail is restored.
2. Enable full persistence, capture a text response, restart, and verify headers and body remain visible.
3. Clear traffic while persistence is enabled, restart, and verify the session stays empty.

## Native request scripts

`DaoSettings.request_scripts` defaults to an empty list. The Scripts editor
writes up to 64 definitions through the atomic settings patch path. Each
stores id, name, optional method filter, URL pattern, source, automatic and
sensitive flags and optional destination origin. Source is plain text.
Never put credentials in source code, labels or paths. The editor never
copies a paused request, runtime output or fixture into settings. Previews
and drafts are window-local. Ordinary proxy recording and retention still
apply to traffic that triggers scripts.
