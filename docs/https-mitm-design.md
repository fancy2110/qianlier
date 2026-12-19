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
3a. First-use generation is serialised by an advisory `flock`
    (`~/.qianlier/ca/.ca-init.lock`) and writes via temp-file + rename, so
    concurrent callers can never produce two CAs or a half-written pair; a
    partial pair is quarantined as `.partial-<ts>` instead of overwritten.
    `get_ca_status` never generates the CA — only the install/export commands
    do. `uninstall_ca_trust` drops user trust settings and deletes the keychain
    item; `reset_root_ca` removes trust, rotates the on-disk pair, and refuses
    while the proxy is running.
4. Qianlier terminates the client TLS session, parses the decrypted HTTP request, and creates an upstream TLS connection using platform certificate verification.
5. Request and response metadata are always recorded. Bodies are recorded only when `capture_body` is enabled and are bounded by `max_body_capture_size`.
6. The completed `proxy::TrafficRecord` is emitted through the proxy runtime, Tauri service relay, and `traffic-record` event.
7. The HTTP listener also answers requests addressed to itself: `GET /cert`
   returns the existing root CA as `application/x-x509-ca-cert` (iOS/Android
   then offer to install it), and any other self-addressed path returns a
   landing page. This is how a phone whose manual HTTP proxy points at the Mac
   installs the CA. The certificate file is read per request, so a CA created
   after the proxy started is served without a restart. The route is matched
   against the connection's concrete local address (`stream.local_addr()`),
   never the `0.0.0.0` bind address, and is excluded from the captured session
   list. No CA is generated for this route — a missing file yields a setup
   hint instead. `proxy::ca::read_public_cert` opens the file once and accepts
   one X.509 PEM up to 64 KiB. The reader rejects mixed content, malformed DER,
   symlinks at the file name and non-regular files. On Unix it also checks
   that the opened file has exactly one hard link. Invalid or unreadable
   files yield a generic 403. Only the verified bytes are returned. All certificate
   responses set `Cache-Control: no-store`, including setup and error pages. Format checks do not establish trust or key ownership.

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
- The private key is created with 0600 permissions; the keychain install stays user-scoped (login keychain), never the root-only System keychain.
- Trust covers Security-framework clients (Safari, Chrome, WKWebView). OpenSSL-based CLI tools (curl, git, npm, pip) do not read the keychain and need the exported PEM via `NODE_EXTRA_CA_CERTS` / `SSL_CERT_FILE`; the cert guide must state this instead of implying system-wide trust.

## Verification

```bash
cargo test -p proxy
cargo test -p proxy --test proxy_server_tests
./scripts/verify_proxy.sh 8080 8443
```

Integration coverage includes CONNECT passthrough, HTTP forwarding, request/response recording, body-disabled metadata, serialization, startup, shutdown, concurrent records, and the local `/cert` endpoint. The shell verifier adds real JSON, XML, image, text, and binary endpoints.
