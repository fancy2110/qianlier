# Persistence Policy

Traffic details can contain credentials, personal data, and binary payloads. Qianlier therefore keeps sessions in memory by default and persists complete proxy records only after the user enables full persistence.

## Default

- `DaoSettings.full_persistence` defaults to `false`.
- Sessions, request bodies, response bodies, and PCAP/VPN payloads are not restored on the next launch.
- Runtime session count is bounded by `TrafficStore::MAX_RECORDS`.

## Full Persistence

When `full_persistence` is enabled:

- Proxy records are written to `session_store.json` under the platform Qianlier config directory.
- When traffic storage is also enabled, the active proxy engine writes its queryable `proxy_traffic.db` under the same config directory. Both stores are disabled for disk writes unless full persistence is enabled.
- Each record retains its complete serialized request, response, timing, and metadata detail.
- Writes occur when a record is added or the store is cleared.
- Startup restores only records with complete detail, preventing summary-only sessions from opening an empty inspector.

PCAP and VPN records are not persisted by this store.

## Contract

- Changing the setting updates both `DaoSettings` and the live `TrafficStore`.
- Disabling persistence stops subsequent writes; it does not implicitly delete an existing file.
- `clear_traffic` clears the persisted file when full persistence is active.
- Changes to the record schema require a compatibility or migration decision and a test.

## Verification

1. With persistence disabled, capture traffic, restart, and verify no prior detail is restored.
2. Enable full persistence, capture a text response, restart, and verify headers and body remain visible.
3. Clear traffic while persistence is enabled, restart, and verify the session stays empty.
