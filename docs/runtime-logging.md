# Runtime Logging

Qianlier uses structured `tracing` logs on the desktop runtime. Logs are designed to identify runtime state, stability issues, and performance bottlenecks without recording request bodies or sensitive headers.

## Enable Logs

Desktop builds initialize a tracing subscriber before Tauri setup. Override verbosity with `RUST_LOG`:

```bash
RUST_LOG=info,qianlier=debug,tunnel_gateway=debug,proxy=debug cargo tauri dev
```

High-volume packet and byte-flow logs use `trace` and should be enabled only for focused debugging:

```bash
RUST_LOG=info,qianlier_tunnel=trace,qianlier_proxy=debug cargo tauri dev
```

## Targets

| Target | Purpose |
|---|---|
| `qianlier_runtime` | App setup, event relays, shutdown, traffic relay health. |
| `qianlier_startup` | Startup phase timings with `startup.backend.*` messages. |
| `qianlier_ipc` | Tauri command entry points and command-level failures. |
| `qianlier_service` | Capture service state, mode changes, agent lifecycle, dropped relay counts. |
| `qianlier_proxy` | Proxy listener, request handling, CONNECT MITM/passthrough, policy actions, records. |
| `qianlier_tunnel` | Desktop gateway lifecycle, pairing, device sessions, tunnel streams, TCP relay. |

## Key Events

### Runtime

- `runtime.start desktop`
- `runtime.setup.start`
- `runtime.setup.complete`
- `runtime.exit.requested`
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
