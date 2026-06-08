# Qianlier HTTPS MITM Proxy — Design Document

## 1. Audit Summary

### 1.1 Existing Infrastructure (✅ Complete)

| Component | File | Status |
|-----------|------|--------|
| Root CA generation (RSA2048 / ECDSA P256) | `crates/proxy/src/ca.rs:76-130` | ✅ |
| Per-host certificate signing | `crates/proxy/src/ca.rs:236-268` | ✅ |
| LRU certificate cache (default 256 entries) | `crates/proxy/src/ca.rs:271-308` | ✅ |
| PEM / DER / P12 export | `crates/proxy/src/ca.rs:151-198` | ✅ |
| macOS Keychain trust store install | `crates/proxy/src/ca.rs:201-234` | ✅ |
| CONNECT method detection & routing | `crates/proxy/src/handler.rs:87-89` | ✅ |
| Handler builder accepts `cert_cache` | `crates/proxy/src/handler.rs:558-559` | ✅ |
| TLS acceptor setup (rustls + ALPN h2+http1.1) | `crates/proxy/src/tunnel.rs:81-103` | ✅ |
| Server HTTP/1.1 + HTTP/2 (`auto::Builder`) | `crates/proxy/src/server.rs:167-191` | ✅ |
| CONNECT upgrade + TLS handshake | `crates/proxy/src/tunnel.rs:63-78` | ✅ |

### 1.2 Missing Pieces (❌ Must Build)

| Component | Priority | Effort |
|-----------|----------|--------|
| **MITM HTTP relay** — `tunnel_connection()` is a STUB | P0 | High |
| **CertCache wiring** — ProxyService doesn't pass it to handler | P0 | Low |
| **Help/证书安装 page** in Settings UI with QR code | P1 | Medium |
| **CLI test** — `curl -x http://localhost:PORT https://baidu.com -k` | P1 | Low |
| **tokio::spawn in GPUI** — `handle_connect_tunnel` uses it | P0 | Low |
| QR code generation for cert download | P1 | Medium |

---

## 2. Architecture

### 2.1 HTTPS MITM Flow

```
Client (browser/phone)                 Qianlier Proxy                  Upstream Server
       │                                    │                               │
       │  CONNECT www.example.com:443       │                               │
       │───────────────────────────────────>│                               │
       │                                    │                               │
       │                                    │ 1. CertCache.get_or_sign()    │
       │                                    │    → dynamic cert for host    │
       │                                    │                               │
       │  200 Connection Established        │                               │
       │<───────────────────────────────────│                               │
       │                                    │                               │
       │  TLS ClientHello (SNI=example.com) │                               │
       │───────────────────────────────────>│                               │
       │                                    │                               │
       │  TLS handshake (signed host cert)  │                               │
       │<──────────────────────────────────>│                               │
       │                                    │                               │
       │  ─── Decrypted HTTP/1.1 or HTTP/2 inside TLS ───                  │
       │                                    │                               │
       │  GET /api/data HTTP/1.1            │                               │
       │───────────────────────────────────>│                               │
       │                                    │ 2. Parse HTTP request         │
       │                                    │ 3. Record TrafficRecord       │
       │                                    │ 4. Forward to upstream        │
       │                                    │                               │
       │                                    │  GET /api/data HTTP/1.1       │
       │                                    │──────────────────────────────>│
       │                                    │                               │
       │                                    │  200 OK {json}                │
       │                                    │<──────────────────────────────│
       │                                    │                               │
       │                                    │ 5. Record response            │
       │                                    │ 6. Send TrafficRecord to UI   │
       │                                    │                               │
       │  200 OK {json}                     │                               │
       │<───────────────────────────────────│                               │
```

### 2.2 Module Map

```
┌─────────────────────────────────────────────────────┐
│                 app/qianlier                         │
│  ┌──────────┐  ┌───────────┐  ┌──────────────────┐  │
│  │ TitleBar │  │  Settings │  │  Help / Cert Page │  │
│  │ + Help   │  │  Window   │  │ (new)             │  │
│  └──────────┘  └───────────┘  └──────────────────┘  │
│       │                                          │    │
│  ┌────▼──────────────────────────────────────┐   │    │
│  │           ProxyService                     │   │    │
│  │  ┌─────────────────────────────────────┐  │   │    │
│  │  │ connect() → create tokio rt →       │  │   │    │
│  │  │   ProxyRuntime::new(options)        │  │   │    │
│  │  │   ├── RootCa::load_or_create()  ◄NEW│  │   │    │
│  │  │   ├── CertCache::new(ca, 256)   ◄NEW│  │   │    │
│  │  │   └── handler.with_cert_cache() ◄NEW│  │   │    │
│  │  └─────────────────────────────────────┘  │   │    │
│  └──────────────────────────────────────────┘   │    │
└─────────────────────────────────────────────────────┘
                          │
┌─────────────────────────▼───────────────────────────┐
│                 crates/proxy                          │
│  ┌──────────┐  ┌──────────┐  ┌───────────────────┐  │
│  │  ca.rs   │  │ tunnel.rs│  │   handler.rs       │  │
│  │ RootCa   │  │ MITM     │  │ HttpMessageHandler │  │
│  │ CertCache│  │ relay    │  │ .cert_cache        │  │
│  └──────────┘  └──────────┘  └───────────────────┘  │
└─────────────────────────────────────────────────────┘
```

### 2.3 Data Flow: CONNECT → MITM Relay

```
handler.rs: HttpMessageHandler::handle_request()
  │
  ├─ req.method() == CONNECT?
  │   └─ YES → handler.rs: handle_connect()
  │         └─ tunnel.rs: handle_connect_tunnel()
  │               ├─ cert_cache.get_or_sign(hostname)
  │               ├─ build_tls_config(&cert)
  │               ├─ TlsAcceptor.from(config)
  │               ├─ hyper::upgrade::on(req) → upgraded IO
  │               └─ spawn → tunnel_connection() [REWRITE]
  │
  └─ NO → normal HTTP proxy flow (existing)
```

---

## 3. Implementation Plan

### Phase 1: Core MITM Relay (P0)

**File: `crates/proxy/src/tunnel.rs`**

Rewrite `tunnel_connection()` to:
1. Accept TLS from client → get decrypted `TlsStream`
2. Parse HTTP requests from the decrypted stream using `hyper::server::conn::http1`
3. Forward requests to upstream (real TLS connection to target server)
4. Return responses through the same TLS tunnel
5. Use `HttpMessageHandler` to record traffic

Key design decisions:
- Use `hyper::client::conn::http1::SendRequest` for upstream
- Use `hyper::service::service_fn` to serve HTTP inside TLS
- Run both client→proxy and proxy→upstream concurrently via `tokio::select!`

### Phase 2: Service Wiring (P0)

**File: `app/qianlier/src/service/proxy.rs`**

In `ProxyService::start()`:
1. Call `RootCa::load_or_create(CaAlgorithm::EcdsaP256)` 
2. Create `CertCache::new(ca, 256)`
3. Pass to `HttpMessageHandlerBuilder::cert_cache(cache)`

### Phase 3: Help / Certificate Installation Page (P1)

**New file: `app/qianlier/src/ui/settings/help.rs`**

Settings tab with:
1. "Install CA Certificate" section with instructions per platform
2. "Download Certificate" button → triggers `RootCa::export_pem()` write to Downloads
3. QR code display (generate via `qrcode` crate or embedded data URL)
4. Platform-specific install instructions (macOS Keychain, Windows certmgr, Linux ca-certificates)

**File: `app/qianlier/src/title_bar.rs`**

Add Help button (IconName::HelpCircle or "?" icon) next to Settings.

### Phase 4: CLI Test (P1)

```bash
# 1. Start proxy
cargo run -p Qianlier

# 2. Install CA cert (one-time)
# macOS: security add-trusted-cert -d -r trustRoot -k /Library/Keychains/System.keychain ~/.qianlier/ca/root-ca.pem

# 3. Test HTTP
curl -x http://localhost:8080 http://httpbin.org/get

# 4. Test HTTPS MITM
curl -x http://localhost:8080 https://www.baidu.com -k -v

# 5. Verify cert interception
curl -x http://localhost:8080 https://www.baidu.com -v 2>&1 | grep "Qianlier"
```

---

## 4. Key Technical Decisions

| Decision | Rationale |
|----------|-----------|
| Use hyper http1 inside TLS (not http2) | Simpler, more reliable for initial MITM |
| ECDSA P256 default CA algorithm | Faster, smaller keys, modern |
| LRU cache size 256 | Typical browsing session touches < 200 unique hosts |
| Store CA in `~/.qianlier/ca/` | Already implemented, standard location |
| QR code: embed as SVG data URI | No extra dependency; works cross-platform |
| Use `std::thread::spawn` for service | Avoids GPUI tokio::spawn panic |
