# HTTPS MITM Design

Status: implemented and covered by proxy integration tests.

## Flow

1. The client sends `CONNECT host:port` to the HTTP proxy listener.
2. When SSL proxying is disabled (the default; `ssl_proxying_enabled=false`),
   Qianlier opens a TCP tunnel and relays bytes without inspection, so clients
   that do not trust the root CA keep working without certificate errors.
3. When SSL proxying is enabled, `RootCa` signs or retrieves a cached host
   certificate. The host application proactively verifies that the root CA is
   trusted (`security verify-cert` on macOS) and surfaces an install-the-CA
   notice before clients hit handshake failures; handshake-time
   `ClientCertificateUntrusted` notices remain as a backstop.
4. Qianlier terminates the client TLS session, parses the decrypted HTTP request, and creates an upstream TLS connection using platform certificate verification.
5. Request and response metadata are always recorded. Bodies are recorded only when `capture_body` is enabled and are bounded by `max_body_capture_size`.
6. The completed `proxy::TrafficRecord` is emitted through the proxy runtime, Tauri service relay, and `traffic-record` event.
7. The HTTP listener also answers requests addressed to itself: `GET /cert`
   returns the existing root CA as `application/x-x509-ca-cert` (iOS/Android
   then offer to install it), and any other self-addressed path returns a
   landing page. This is how a phone whose manual HTTP proxy points at the Mac
   installs the CA. The route is matched against the connection's concrete
   local address (`stream.local_addr()`), never the `0.0.0.0` bind address, and
   is excluded from the captured session list. No CA is generated for this
   route — it only serves a certificate the user already created.

## Ownership

| Concern | Module |
|---|---|
| Root CA and host certificate cache | `crates/proxy/src/ca.rs` |
| CONNECT routing and request handling | `crates/proxy/src/handler.rs` |
| Client TLS termination and passthrough tunnel | `crates/proxy/src/tunnel.rs` |
| Upstream HTTP/TLS forwarding | `crates/proxy/src/forwarder.rs` |
| Response recording and body capture | `crates/proxy/src/record.rs` and handler flow |
| Desktop runtime lifecycle | `src-tauri/src/service/proxy.rs` |

The proxy crate must remain independent of Tauri. Desktop-specific certificate actions and IPC belong in `src-tauri`.

## Security Rules

- Never disable upstream certificate verification in production code.
- Generated leaf certificates must be scoped to the requested host and cached with a bounded capacity.
- Body capture is opt-in, size-bounded, and must preserve truncation metadata.
- Sensitive headers must pass through the redaction utilities before logging or export.
- CONNECT and upstream failures must become explicit proxy responses and structured logs, not silent connection drops.

## Verification

```bash
cargo test -p proxy
cargo test -p proxy --test proxy_server_tests
./scripts/verify_proxy.sh 8080 8443
```

Integration coverage includes CONNECT passthrough, HTTP forwarding, request/response recording, body-disabled metadata, serialization, startup, shutdown, concurrent records, and the local `/cert` endpoint. The shell verifier adds real JSON, XML, image, text, and binary endpoints.
