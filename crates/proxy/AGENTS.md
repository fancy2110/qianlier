# Proxy Engine Rules

Apply these rules to `crates/proxy/`.

- Keep this crate independent of Tauri, windowing, and frontend concepts.
- Preserve both CONNECT modes: passthrough without SSL proxying and MITM with a generated host certificate.
- Verify upstream TLS certificates; do not add insecure production fallbacks.
- Record response status, headers, content type, length, timing, and body/truncation metadata before emitting a completed traffic record.
- Body capture must obey `capture_body` and `max_body_capture_size`; binary data must remain distinguishable from decoded text.
- Bound caches, storage, connection concurrency, and relay queues.
- Add regression tests at the lowest owning layer. Forwarding and record-completeness changes require `cargo test -p proxy --test proxy_server_tests`.
- Use `docs/https-mitm-design.md` and `docs/proxy-test-endpoints.md` as the current protocol and live-verification references.
