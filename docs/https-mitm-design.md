# HTTPS MITM Design

Status: implemented and covered by proxy integration tests.

[Native request scripts](ipc-protocol.md#native-request-scripts) cannot
select hosts for decryption or act on CONNECT. HTTPS source scripts require
a decrypted request and recheck the live host list before execution. If
the host was removed since CONNECT, a selected script rejects the request.
A different destination uses a new empty request and cannot downgrade TLS.

## Flow

[Connection observations](network-analysis.md) separate client TLS on the
parent CONNECT from upstream TLS on a selected new socket. A passthrough
dial stays opaque. No diagnostic lookup runs on capture.

1. The client sends `CONNECT host:port` to the HTTP proxy listener.
2. Snapshot the explicit `ssl_proxying_hosts` list at CONNECT. The historical
   `ssl_proxying_enabled` field grants no access. Normalize exact ASCII DNS
   names (including A-labels), case, one trailing dot, IP literals and optional
   numeric ports. Authorization covers the host across ports. No wildcards,
   parent-domain inheritance, URL extraction or SNI-only promotion. Empty
   lists and unlisted hosts take the opaque TCP path without reading a hello.
   Passthrough session rows and details offer one-click allowlist entry through
   the same dedicated update path; IPv6 literals are disabled because they
   cannot match SNI, and existing sessions stay unchanged.
3. A nonempty valid start list provisions the signing cache. Adding the first
   host without a cache requires restarting the proxy. With a cache, edits
   apply to subsequent CONNECTs only. For eligible connections, pre-read at
   most 64 KiB for up to five seconds with the Rustls ClientHello parser.
   Require matching SNI even with legacy `sni_consistency=false`. Replay all
   buffered bytes once. Missing or conflicting SNI, incomplete or invalid
   input, a missing cache or certificate setup failure mean opaque relay.
   A typical IP-only client sends no SNI and therefore passes through. When an
   allowlisted CONNECT falls back to opaque relay, its record carries
   `X-Qianlier-Failure-Stage` (`sni-check` or `tls-setup`),
   `X-Qianlier-Sni-Match` (`missing`, `mismatch`, `invalid`, `timeout`,
   `too-large`) and, when parsed, the bounded `X-Qianlier-Alpn-Offered` list.
4. Once TLS acceptance begins, a failure ends the connection. The 10-second
   handshake limit and peer alerts produce a local 525 diagnostic on the
   original CONNECT ID with `X-Qianlier-Failure-Stage: client-tls`, a bounded
   `X-Qianlier-Tls-Error` and a stable `X-Qianlier-Tls-Reason` enum
   (`UnknownCA`, `UnknownIssuer`, `CertificateUnknown`, `BadCertificate`,
   `UnknownCertificate`, `SelfSignedCertificate`, `CertificateExpired`,
   `CertificateRevoked`, `UnsupportedCertificate`, `NoApplicationProtocol`,
   `PeerReset`, `UnexpectedEof`, `Timeout`, `Other`). Only certificate
   rejection reasons produce `ClientCertificateUntrusted` notices; resets,
   EOF, timeouts, ALPN mismatch and malformed input stay traffic diagnostics.
   A successful handshake marks that same row as inspected and records
   `X-Qianlier-Sni-Match: matched`, `X-Qianlier-Alpn-Offered` and the selected
   `X-Qianlier-Alpn` (`h2`, `http/1.1` or `none`), plus the negotiated TLS
   version and cipher suite in metadata. HTTP/2 over TLS is served only when
   ALPN negotiated `h2`; otherwise the connection uses HTTP/1.1 (RFC 9113
   §3.2) and an h2 preface is not auto-upgraded. Inner requests have their own
   IDs and share the CONNECT connection ID. Reject conflicting HTTP Host or
   authority, nested CONNECT and non-HTTPS schemes with 421 before recording
   or forwarding. Normal HTTPS upstream connections use platform certificate
   verification. CONNECT rows preserve the destination port and have no HTTP
   path. The proxy already answered 200 before tunnel setup. A failed opaque
   dial retains that status and records `upstream-connect` and the I/O error
   kind. A 525 describes client TLS failure, never an upstream HTTP response.
5. Request and response metadata are always recorded. Bodies are recorded only when `capture_body` is enabled and are bounded by `max_body_capture_size`.
6. The proxy runtime sends each completed `proxy::TrafficRecord` through the service relay to the application traffic store.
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
| Native runtime lifecycle | `backend/src/service/proxy.rs` |
| Status and login keychain changes | `backend/src/commands/ca.rs` |
| User actions and public export | `desktop/src/routes/settings/certificate.rs` |

## Native certificate panel

Opening Certificates or checking trust uses the readonly public reader and
`get_ca_status`. On macOS,
an existing public certificate is checked with `security verify-cert`.
A missing certificate leaves the directory untouched. Other platforms
require manual verification. The proxy crate remains independent of the UI.

Install, remove trust and replace root each require explicit confirmation.
Installation can generate a missing root. It targets the current user's login
keychain and verifies trust before reporting success. Removal checks that
the certificate no longer verifies. Replacement requires a stopped service,
removes old trust before deleting the local pair and leaves the new root
untrusted. A failed operation displays its error and requires a fresh check.

Settings export reads only an existing regular `root-ca.pem` at
`RootCa::default_cert_path()`. The shared `read_public_cert` reader
accepts a single X.509 PEM up to 64 KiB, rejects mixed content and refuses
Unix symbolic links and files with multiple hard links. Recheck the displayed
bytes before a trust action and again after the user chooses an export path.
A changed or invalid source cannot be exported. Only the revalidated bytes
go to the new user-selected file. Cancelling does no file work. This path never loads the private key, calls
`load_or_create` or uses `copy_cert_to_downloads`, which can provision a root.
X.509 parsing does not establish trust, validity dates or private-key ownership.

First-use generation takes an advisory lock at
`~/.qianlier/ca/.ca-init.lock`. Each file uses a temporary sibling and rename.
A surviving half-pair is quarantined on the next load.

## Security Rules

- Never disable upstream certificate verification in production code.
- Generated leaf certificates must be scoped to the requested host, carry a
  `serverAuth` extended key usage and `digitalSignature` key usage, stay
  within the 398-day validity ceiling, and be cached with a bounded capacity.
  The host cache re-signs a leaf within one day of expiry. Existing root CAs
  are reused across restarts; rotating a root follows the explicit reset flow
  and signs new leaves from the new root on the next start.
- Diagnostic headers are bounded and non-sensitive: only stage, reason enum,
  SNI match result, offered/selected ALPN labels and a truncated TLS error
  string. Never record private keys, raw ClientHello bytes, request bodies or
  full query strings in diagnostics.
- Body capture follows the configured switch and size limit and must preserve truncation metadata.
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

Integration coverage includes CONNECT passthrough, HTTP forwarding, request/response recording, body-disabled metadata, serialization, startup, shutdown, concurrent records, the local `/cert` endpoint, same-ID CONNECT TLS failure diagnostics and notice isolation, the client ALPN matrix, cross-host 421, upstream certificate rejection and HTTP-layer interruption. The shell verifier adds real JSON, XML, image, text, and binary endpoints.
