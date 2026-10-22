# Settings Capability Matrix

This matrix governs which persisted `DaoSettings` fields may appear as editable controls. A field is not user-facing until its behavior has an active runtime or persistence owner and a verification path.

| State | Meaning |
|---|---|
| Active | Takes effect immediately through an explicit owner. |
| Restart required | Persisted immediately and applied to the next proxy runtime snapshot. |
| Planned | Retained for compatibility but hidden from Settings until implemented. |

## Active

| Fields | Owner |
|---|---|
| `network_mode` | service mode selection; changes are rejected while active |
| `ssl_proxying_hosts` | per-host MITM allow-list; the session context menu persists a host through `set_ssl_proxying_for_host`, which hot-updates `crates/proxy/src/mitm_policy.rs` for a running proxy and drives row lock indicators |
| macOS system proxy service selection | `SystemProxyManager`; live HTTP/HTTPS endpoint readiness checks, PAC/SOCKS conflict detection, ordinary external HTTP/HTTPS snapshot/restore diagnostics, explicit enable, loopback bypass management, conflict-aware restore, and `external_conflict` / `recovery_stale` status. The switch is **independent** of proxy start/stop: enabling never starts the proxy (both local listener ports must already be reachable), and stopping the proxy never rewrites macOS settings. |

## Restart Required

| Fields | Runtime owner |
|---|---|
| `http_port`, `https_port`, `keepalive`, `max_clients`, `max_concurrent_streams` | proxy connection and capacity config |
| `proxy_idle_timeout_secs`, `upstream_idle_timeout_secs`, `sni_consistency` | proxy transport config |
| `capture_body`, `max_body_capture_size` | handler capture config |
| `storage_enabled`, `storage_retention_days`, `storage_max_records`, `full_persistence` | proxy traffic storage; `full_persistence` also updates the application store immediately |
| `body_spill_enabled` | application `TrafficStore` cold tier: spill evicted full records to `body_spill.db` while keeping summaries in memory |
| `ssl_proxying_enabled` | CONNECT/MITM startup mode |
| `rewrite_rules`, `breakpoints_enabled`, `breakpoint_rules`, `map_rules` | `ProxyPolicyConfig` engines |
| `throttle_enabled`, `throttle_profile`, `no_cache_enabled` | `ProxyPolicyConfig` handler behavior |
| `dns_spoof_rules` | `ProxyPolicyConfig` DNS spoof engine; rewrites the outbound connect target for matching hosts |

## Planned And Hidden

The following compatibility fields are not editable because no active proxy path consumes them: `proxy_protocol`, URL/host allowlists and blocklists, `reverse_proxy_enabled`, `upstream_servers`, `load_balance_strategy`, `sticky_cookie_name`, `routing_rules`, health-check fields, static-file-server fields, and `default_internet_proxy_enabled`. The Settings UI exposes only the fields above; an upstream-proxy text field that wrote `upstream_servers` without any consumer was removed.

When one of these capabilities is implemented, move it to the appropriate table in the same commit that adds runtime behavior and tests.
