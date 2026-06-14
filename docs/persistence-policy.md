# Qianlier Persistence Policy

Qianlier persists traffic summaries by default and keeps full request or response bodies out of the main session store unless the user explicitly enables full body persistence.

## Default Summary Store

- File: `qianlier/session_store.json` under the platform config directory.
- Scope: proxy record id, method, host, path, status code, TLS flag, and start time.
- Excluded by default: request bodies, response bodies, binary payloads, and PCAP/VPN raw packet payloads.
- Purpose: restore the previous session list without retaining sensitive payload data.

## Full Body Persistence

The `DaoSettings.full_persistence` flag controls body persistence.

- Default: `false`.
- When enabled, proxy request and response body summaries are written as one JSON file per record under `qianlier/bodies/`.
- Each persisted body JSON is skipped when it exceeds 256 KB.
- Text bodies are capped at 128 KB before serialization.
- Binary and base64 bodies are represented as summaries rather than raw payload bytes.

## Runtime Sync

At startup, `TrafficStore` is initialized from `DaoSettings.full_persistence`. When settings are updated through the Tauri command layer, the same flag is immediately applied to the live `TrafficStore`, so subsequent persist operations follow the current user setting.

## Verification

- With `full_persistence = false`, capture proxy traffic and persist the store. The session summary file should exist, and no new body files should be required for restoring the session list.
- With `full_persistence = true`, capture proxy traffic with text bodies and persist the store. Body summary files should appear under `bodies/` and remain bounded by the configured limits.
