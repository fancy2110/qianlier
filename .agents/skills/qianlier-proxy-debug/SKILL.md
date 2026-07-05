---
name: qianlier-proxy-debug
description: Diagnose and fix Qianlier proxy startup, HTTP forwarding, HTTPS CONNECT/MITM, upstream TLS, traffic recording, response headers, and body capture/rendering. Use when sessions stay Starting, return 5xx, omit response detail, or fail JSON/XML/image/text/binary verification.
---

# Qianlier Proxy Debug

## Diagnostic Order

1. Reproduce with a focused integration test or one endpoint before changing code.
2. Identify the failing boundary: listener startup, CONNECT tunnel, TLS termination, upstream request, response collection, record emission, Tauri relay, Zustand ingestion, or detail rendering.
3. Inspect the completed `proxy::TrafficRecord`; do not assume a frontend rendering issue until response/body presence is proven at the proxy boundary.
4. Fix the lowest owning layer and add a regression test there.
5. Run the matrix in `references/proxy-data-flow.md`, then the live verifier when the app is running.

## Invariants

- A completed request records response status and headers even when body capture is disabled.
- Captured bodies retain content kind, original size, captured size, and truncation state.
- CONNECT passthrough and MITM are separate flows and must both work.
- Upstream TLS verification remains enabled.
- One failing public endpoint is not proof of a proxy defect; compare direct and proxied results and use multiple providers.
- Session emission occurs after response detail is attached, or a later update event must use the same stable record id.
