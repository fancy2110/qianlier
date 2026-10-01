# Runtime Logging

Qianlier uses structured `tracing` logs on the desktop runtime. Logs are designed to identify runtime state, stability issues, and performance bottlenecks without recording request bodies or sensitive headers.

## Console vs File

Two tracing layers run side by side with independent level filters:

| Layer | Env variable | Default level |
|---|---|---|
| Console (stdout) | `RUST_LOG` | `info` for third-party targets, `debug` for `qianlier_*` targets |
| Daily rolling file | `QIANLIER_FILE_LOG` | `debug` (postmortem detail is always recorded) |

```bash
RUST_LOG=info,qianlier=debug,tunnel_gateway=debug,proxy=debug cargo tauri dev
QIANLIER_FILE_LOG=info cargo tauri dev   # quieter file
```

High-volume packet and byte-flow logs use `trace` and should be enabled only for focused debugging:

```bash
RUST_LOG=info,qianlier_tunnel=trace,qianlier_proxy=debug cargo tauri dev
```

## Log Files

Logs are written to the OS-conventional per-user directory:

| Platform | Path |
|---|---|
| macOS | `~/Library/Logs/qianlier/` |
| Windows | `%LOCALAPPDATA%\com.fancy2110.qianlier\logs\` |
| Linux | `${XDG_STATE_HOME:-~/.local/state}/qianlier/logs/` |

- Files are named `qianlier.log.YYYY-MM-DD` and roll automatically at local midnight.
- Rotated files older than **14 days** are pruned at startup.
- Writes are non-blocking; if the directory cannot be created, the app keeps running with console output alone.
- **Help → Open Logs** reveals the directory in Finder/Explorer. Help → Certificate Guide opens the CA directory.

Panics on any thread are logged as `runtime.panic` (payload, source location, backtrace) before the standard stderr output. Frontend uncaught errors and unhandled promise rejections are forwarded to the file under `qianlier_frontend` (throttled); ordinary `console.log` output is not.

## Targets

| Target | Purpose |
|---|---|
| `qianlier_runtime` | App setup, event relays, shutdown, traffic relay health, panics. |
| `qianlier_startup` | Startup phase timings with `startup.backend.*` messages. |
| `qianlier_ipc` | Tauri command entry points and command-level failures. |
| `qianlier_service` | Capture service state, mode changes, agent lifecycle, dropped relay counts. |
| `qianlier_proxy` | Proxy listener, request handling, CONNECT MITM/passthrough, policy actions, records. |
| `qianlier_system_proxy` | System proxy enable/restore, recovery snapshots, rollbacks. |
| `qianlier_nepacket` | Packet-filter system extension activation and the NE socket relay. |
| `qianlier_frontend` | Webview uncaught errors and unhandled promise rejections. |
| `qianlier_tunnel` | Desktop gateway lifecycle, pairing, device sessions, tunnel streams, TCP relay. |

## Key Events

### Runtime

- `runtime.start desktop`
- `runtime.setup.start`
- `runtime.setup.complete`
- `runtime.exit.requested`
- `runtime.panic`
- `runtime.build_failed`
- `app.init.start`
- `app.init.complete`
- `traffic_event_relay.started`
- `traffic_event_relay.stopped`
- `service_status_relay.started`

### Service

- `service.mode_changed`
- `service.connect.start`
- `service.agent.configure_failed`
- `service.agent.start_failed`
- `service.connect.complete`
- `service.disconnect.start`
- `service.disconnect.complete`

### Proxy

- `proxy.launch_config.ready`
- `proxy.service.start`
- `proxy.runtime.create`
- `proxy.server.listener_bound`
- `proxy.connection.accepted`
- `proxy.request.received`
- `proxy.request.complete`
- `proxy.request.failed`
- `proxy.connect.mitm.start`
- `proxy.connect.passthrough.start`
- `proxy.breakpoint.request_hit`
- `proxy.breakpoint.response_hit`
- `proxy.rewrite.request_applied`
- `proxy.map_remote.applied`
- `proxy.record.emit`

### System proxy

- `system_proxy.enable.start` / `system_proxy.enable.complete`
- `system_proxy.restore.start` / `system_proxy.restore.complete`
- `system_proxy.restore.external_change_detected`
- `system_proxy.recovery.start` / `system_proxy.recovery.complete`
- `system_proxy.recovery_read_failed` / `system_proxy.recovery_parse_failed`
- `system_proxy.apply_failed_rolling_back` / `system_proxy.rollback_failed`
- `system_proxy.networksetup_failed`

### Frontend

- `qianlier_frontend` error/warn events (`{message}` fields, source `webview` / `unhandledrejection`)

### Tunnel

- `tunnel.gateway.configured`
- `tunnel.gateway.bind_policy.updated`
- `tunnel.gateway.started`
- `tunnel.acceptor.tcp_accept`
- `tunnel.connection.tls_ok`
- `tunnel.device.claimed`
- `tunnel.device.rejected_unauthorized`
- `tunnel.session.registered`
- `tunnel.stream.open`
- `tunnel.tcp.connected`
- `tunnel.stream.data_upstream`
- `tunnel.stream.data_downstream`
- `tunnel.tcp.connect_failed`
- `tunnel.tcp.connect_timeout`
- `tunnel.tcp.upstream_idle_timeout`
- `tunnel.session.ended`

## Diagnosis Flow

For startup delays, filter `startup.` and compare `step_ms` or `total_ms`.

For capture startup failures, follow:

```text
ipc.command.start
  -> service.connect.start
  -> proxy.launch_config.ready or service.agent.configure_failed
  -> proxy.service.start
  -> proxy.server.listener_bound
  -> service.connect.complete
```

For HTTPS inspection issues, follow:

```text
proxy.connection.accepted
  -> proxy.request.received
  -> proxy.connect.mitm.start or proxy.connect.passthrough.start
  -> proxy.request.complete or proxy.request.failed
  -> proxy.record.emit
```

For Android-to-desktop tunnel issues, follow:

```text
tunnel.gateway.started
  -> tunnel.acceptor.tcp_accept
  -> tunnel.connection.tls_ok
  -> tunnel.device.claimed
  -> tunnel.session.registered
  -> tunnel.stream.open
  -> tunnel.tcp.connected
  -> tunnel.stream.data_upstream / tunnel.stream.data_downstream
```

If the chain stops before `tunnel.acceptor.tcp_accept`, the client did not reach the desktop listener. If it stops after `tunnel.connection.tls_ok`, inspect device claim and authorization. If it stops after `tunnel.stream.open`, inspect upstream TCP connect and relay logs.

## Privacy Rules

- Do not log request or response bodies.
- Do not log sensitive headers such as `Authorization`, `Cookie`, or `Proxy-Authorization`.
- Pairing logs must not print the full pairing code.
- Prefer stable IDs, target host/port, counters, elapsed time, and error categories.
