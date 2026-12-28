# Settings capability matrix

The native Settings route edits a window-local draft. Connection and Bodies & disk
share **Save all**. Reload discards both drafts and reads the current backend
snapshot. Changing the page, language, theme or route keeps the draft.

The storage form groups next-start options separately from changes that
take effect on save. The shared action bar stays visible while scrolling.
The CA and System proxy pages use their own commands and confirmations.

## Write and activation contract

`Workspace::patch_settings` runs on the host runtime. The editor passes only
changed fields and checks their previous values against the latest locked
snapshot. A different edit to the same field requires reload. Rules, mode,
hosts, hidden fields and untouched optional ports survive other writes.
`backend/src/commands/settings.rs` validates the merged launch configuration
and replaces the settings file before publishing changes. A failed save
keeps the input available for correction or retry. A successful
`WorkspaceEvent::SettingsSaved` refreshes clean fields and reports whether
the running proxy differs from the saved snapshot. Stop and start the proxy
to pick up a different launch configuration.

| Control or owner | Persisted field | Effect and timing |
| --- | --- | --- |
| Workspace language and theme buttons | Outside `DaoSettings` | Immediate locale change in the current workspace and Kit theme change in the app. The standalone host saves both in `desktop-appearance.json` and restores them before the first frame. Embedded mounts keep host defaults. |
| Network mode | `network_mode` | Proxy or Capture via `set_network_mode`. Saves immediately and updates the stopped service. Active services reject a change. Starting a service is a separate action. |
| HTTP port | `http_port` | Next listener start. Default 8080. Also the plaintext endpoint used by the system proxy. |
| HTTPS port | `https_port` | Next listener start. Default 8443. Separate listener, unused by system proxy selection. Ports must differ and be in 1–65535. |
| Keep connections alive | `keepalive` | Next start. HTTP/1 keep-alive and HTTP/2 keep-alive probes. |
| Client limit | `max_clients` | Next start. Listener admission limit. |
| HTTP/2 streams | `max_concurrent_streams` | Next start. Maximum concurrent streams per connection. |
| Proxy timeout in seconds | `proxy_idle_timeout_secs` | Next start. Header timeout and HTTP/2 keep-alive timing. |
| Upstream keepalive in seconds | `upstream_idle_timeout_secs` | Next start. TCP keepalive for outbound connections. |
| Legacy global HTTPS flag | `ssl_proxying_enabled` | Hidden and ignored on load. It never grants access. |
| Settings, Proxy host rows, passthrough session rows and request details | `ssl_proxying_hosts` | Dedicated `update_host` saves exact host names, normalized for case, port and one trailing dot and deduplicated. Only new CONNECTs with matching SNI are eligible; existing sessions keep their mode. An empty list passes everything through. A proxy started without a signing cache requires a restart for the first host. The passthrough session entry disables IPv6 literals because TLS SNI cannot carry them. |
| Capture bodies | `capture_body` | Next start. Controls request and response body recording. Metadata remains available. |
| Body limit in bytes | `max_body_capture_size` | Next start. Truncates recorded bodies when capture is enabled. |
| Save full sessions | `full_persistence` | Changes subsequent application store writes immediately. The proxy database reevaluates this gate on its next start. Disabling does not erase existing session files. |
| Cache evicted bodies | `body_spill_enabled` | Immediately opens the cold tier or attempts to clear spilled records and drops the tier. Its own limits are independent. The current backend also compares this flag for restart notices and only logs spill I/O failures. |
| Use the proxy database | `storage_enabled` | Next start. Requires `full_persistence` as well. |
| Database retention in days | `storage_retention_days` | Next start. Used by database cleanup after listeners finish. |
| Breakpoints | `breakpoints_enabled`, `breakpoint_rules` | Rules route. Next start combines the global and individual enabled states. |
| Scripts | `request_scripts` | Manual use reads the saved revision. Automatic changes, including disabling and deletion, apply on the next start. See [request scripts](ipc-protocol.md#native-request-scripts). |
| Rewrite, Map and DNS | `rewrite_rules`, `map_rules`, `dns_spoof_rules` | Rules route. Next start builds the rewrite, mapping and outbound DNS policies. |
| Throttle and cache controls | `throttle_enabled`, `throttle_profile`, `no_cache_enabled` | Rules route. Next start builds handler policy. An enabled profile must be recognized. |

The numeric inputs accept positive integers of the persisted type. Timeout
inputs reserve room for the keepalive increment. The rules buttons navigate
to the dedicated editors. Settings never rewrites those lists.

## macOS system proxy

The Proxy toolbar switch, bottom-right service picker and Settings share
one controller. The picker opens upward. Selecting an alternative reads
diagnostics without enabling it. The checked row is read-only. While a service is managed or a recovery
snapshot is stale, both selectors stay locked.
External conflicts prevent takeover but allow choosing a different service. A network service
selection takes precedence, then the recovery service, then the enabled
primary IPv4 or IPv6 service. If no primary service is available the manager
suggests an enabled adapter. Confirm the named service and port on the
toolbar or select a service explicitly in Settings before enabling it.
The switch reflects verified ownership and readiness at the live HTTP port.

Each selection runs `system_proxy_snapshot` off the UI thread. Only the
latest response can authorize a write. Changes to service status and
window activation refresh this snapshot. While active, the visible panel
also refreshes periodically. Writes lock out repeat actions. Failure triggers
read-back and leaves the error inline. Retry refreshes diagnostics. Restore
checks the journal and current settings again before writing.

Both Web and Secure Web point at `127.0.0.1:http_port`. HTTPS clients send
CONNECT to that plaintext listener. Only that endpoint must be reachable.
The bottom-left address is for local clients. The default listener binds
to `0.0.0.0`. While stopped, the footer shows the configured HTTP port.
While running, it uses the launch port and marks pending changes separately.
Enabling does not start the proxy. The command holds the service lock through the native write and requires
the running proxy’s own HTTP port to match the selected snapshot. A saved
port change takes effect on restart. A reachable unrelated port, a stopped
service or Capture mode cannot authorize enabling. Restore remains available.

`SystemProxyManager` rejects enabled external proxies, authenticated proxies,
PAC, SOCKS and automatic proxy discovery on the chosen service. It persists a private
`system_proxy_recovery.json` before changing preferences, checks the original
state again, preserves external bypass entries, adds loopback exclusions and
verifies the applied state. It only rolls back known values. The panel shows
`external_conflict`, competing modes, readiness and `recovery_stale`. An error
with no usable read-back requires a refresh before another write.
Write failures and authorization denials are reported inline as well as in
notifications. The sandboxed App Store build cannot change macOS network
settings and is rejected explicitly; use the Developer ID build or configure
the macOS network proxy manually.

Explicit restore, stopping Proxy, leaving Proxy mode, startup recovery
and host shutdown use the same manager. A failed restore blocks manual stop
or mode change and preserves the snapshot. A stale snapshot alone does
not block the first stop attempt. After a failed restore, the toolbar,
menu and tray withhold Stop until read-back confirms recovery. Only the host owns shutdown.
It attempts restoration even if the UI has closed. A successful restore
clears the journal so subsequent calls skip OS writes. A delayed startup
recovery cannot undo a new takeover. Restore verifies the service, both slots and
the environment when recorded. Legacy snapshots lack that last comparison and keep the current bypass list.
A prepared or already restored snapshot needs no OS write. A third-party
change blocks restore and retains the snapshot. The underlying macOS commands
cannot atomically compare and change settings.

## Preserved without editable controls

The proxy requires matching SNI regardless of the preserved `sni_consistency`
value. The database does not enforce `storage_max_records`. The storage
validator still requires a positive record limit when the database is enabled.
Preserve both values. The separate spill cache has its own row and age caps.

The following compatibility fields have no active consumer and remain hidden:
`proxy_protocol`, URL and host allowlists and blocklists, `reverse_proxy_enabled`,
`upstream_servers`, `load_balance_strategy`, `sticky_cookie_name`, `routing_rules`,
health-check and static-file-server fields, and `default_internet_proxy_enabled`.
