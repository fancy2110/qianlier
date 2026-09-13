/**
 * Design-baseline session corpus (browser preview only).
 *
 * Verbatim projection of the delivered prototype's `RECORDS` from
 * Web-Prototype/qianlier-workbench.html. It is the visual/alignment baseline
 * for the workbench: realistic hosts, status classes, GraphQL/WebSocket
 * sessions, rich headers/bodies and waterfall timings.
 *
 * It is intentionally separate from the backend-verified scenario corpus
 * (`fixtures.rs` → `scenarios.json`), which must stay replayable through a
 * real in-process proxy. This module feeds browser/preview mode only; the
 * Tauri build sources sessions from the live engine.
 */

export type DesignKind = "http" | "graphql" | "ws";

export interface DesignFrame {
    dir: "up" | "down";
    op: "text" | "binary" | "ping" | "pong";
    time: string;
    len: number;
    payload?: string;
    bin?: boolean;
}

export interface DesignSession {
    id: number;
    method: string;
    host: string;
    path: string;
    status: number;
    statusText: string;
    proto: string;
    tls: string | null;
    cipher: string | null;
    server: string;
    size: number;
    reqSize: number;
    ms: number;
    time: string;
    source: string;
    kind: DesignKind;
    reqHeaders: Record<string, string>;
    respHeaders: Record<string, string>;
    reqBody?: unknown;
    respBody?: unknown;
    /** GraphQL introspection. */
    gqlType?: string;
    gqlName?: string;
    gqlQuery?: string;
    gqlVars?: unknown;
    /** WebSocket connection frame stream. */
    frames?: DesignFrame[];
    /** Owning app id (bundle/package) for the capture-scope attribution. */
    appId?: string;
    /** Response body is a large/spilled payload; `respBody` holds the preview. */
    spilled?: boolean;
    /** Waterfall phase timings in ms. */
    timing: { dns: number; tcp: number; tls: number; ttfb: number; dl: number };
}

const githubRelease = {
    tag_name: "v2.8.4",
    name: "Tauri 2.8.4",
    prerelease: false,
    draft: false,
    published_at: "2026-09-10T08:14:00Z",
    assets: [{ name: "tauri-cli-x86_64-apple-darwin.tar.gz", size: 9182040, download_count: 18402 }],
};

const PRODUCT_SVG =
    '<svg xmlns="http://www.w3.org/2000/svg" width="720" height="720" viewBox="0 0 720 720">' +
    '<rect width="720" height="720" rx="40" fill="#eef1f5"/>' +
    '<ellipse cx="360" cy="470" rx="210" ry="46" fill="#d7dce3"/>' +
    '<rect x="232" y="180" width="256" height="300" rx="128" fill="#ffffff" stroke="#c7cdd6"/>' +
    '<rect x="262" y="220" width="196" height="150" rx="74" fill="#dbe5f4"/>' +
    '<circle cx="360" cy="430" r="10" fill="#9aa6b5"/></svg>';

const PRODUCT_HTML =
    '<!doctype html>\n<html lang="en">\n<head>\n  <meta charset="utf-8">\n' +
    "  <title>Earbuds Pro — Shop</title>\n" +
    '  <meta name="description" content="Active-noise-cancelling earbuds with 36h battery.">\n' +
    '  <link rel="stylesheet" href="/static/app.css">\n</head>\n<body>\n' +
    '  <header class="nav"><a class="brand" href="/">Acoustica</a>' +
    '<nav><a href="/products">Products</a><a href="/support">Support</a></nav></header>\n' +
    '  <main class="product">\n' +
    '    <img src="/assets/earbuds-pro-hero.svg" alt="Earbuds Pro charging case" width="720" height="720">\n' +
    '    <section class="buy">\n      <p class="eyebrow">New · 2nd generation</p>\n' +
    "      <h1>Earbuds Pro</h1>\n" +
    '      <p class="lead">Active noise cancelling, spatial audio, 36 hours of listening.</p>\n' +
    '      <p class="price">$199.00</p>\n      <button class="cta" type="button">Add to bag</button>\n' +
    "      <ul class=\"specs\">\n        <li>Adaptive ANC with transparency mode</li>\n" +
    "        <li>IPX5 sweat and water resistance</li>\n" +
    "        <li>USB-C and Qi wireless charging</li>\n      </ul>\n" +
    "    </section>\n  </main>\n" +
    '  <footer><span>© 2026 Acoustica</span></footer>\n</body>\n</html>';

const STORE_CSS =
    "/* Acoustica storefront · app.css */\n:root {\n  --ink: #14161a;\n  --paper: #ffffff;\n" +
    "  --accent: #2f6feb;\n  --radius: 12px;\n}\n\n* { box-sizing: border-box; }\n\n" +
    "body {\n  margin: 0;\n  color: var(--ink);\n  background: var(--paper);\n" +
    '  font-family: "Inter", system-ui, sans-serif;\n  line-height: 1.5;\n}\n\n' +
    ".nav {\n  display: flex;\n  align-items: center;\n  justify-content: space-between;\n" +
    "  padding: 18px 40px;\n  border-bottom: 1px solid #e8eaee;\n}\n";

export const DESIGN_SESSIONS: DesignSession[] = [
    {
        id: 1, method: "GET", host: "api.github.com", path: "/repos/tauri-apps/tauri/releases/latest",
        status: 200, statusText: "OK", proto: "HTTP/2", tls: "TLS 1.3", cipher: "TLS_AES_128_GCM_SHA256",
        server: "140.82.112.6:443", size: 14280, reqSize: 0, ms: 312, time: "14:08:41",
        source: "本机代理", kind: "http", appId: "com.github.desktop",
        reqHeaders: {
            authorization: "Bearer ghp_••••••••2f9c", accept: "application/vnd.github+json",
            "user-agent": "Qianlier/1.0", "accept-encoding": "gzip, br",
        },
        respHeaders: {
            "content-type": "application/json; charset=utf-8", "cache-control": "public, max-age=60",
            "x-ratelimit-remaining": "4,931", etag: 'W/"b47a…"', "content-encoding": "gzip",
        },
        respBody: githubRelease,
        timing: { dns: 18, tcp: 31, tls: 42, ttfb: 168, dl: 53 },
    },
    {
        id: 2, method: "POST", host: "api.linear.app", path: "/graphql",
        status: 200, statusText: "OK", proto: "HTTP/2", tls: "TLS 1.3", cipher: "TLS_CHACHA20_POLY1305_SHA256",
        server: "35.186.224.25:443", size: 2841, reqSize: 612, ms: 198, time: "14:08:39",
        source: "本机代理", kind: "graphql", appId: "com.google.Chrome",
        gqlType: "query", gqlName: "IssueTimeline",
        gqlQuery: "query IssueTimeline($id: String!) {\n  issue(id: $id) {\n    id\n    identifier\n    title\n    comments { nodes { id body user { name } } }\n  }\n}",
        gqlVars: { id: "QL-1842" },
        reqHeaders: {
            authorization: "Bearer lin_api_••••", "content-type": "application/json",
            "user-agent": "Qianlier/1.0",
        },
        respHeaders: { "content-type": "application/json", "cache-control": "no-store" },
        respBody: {
            data: { issue: { id: "QL-1842", identifier: "QL-1842", title: "Diff 视图增加响应体对比",
                comments: { nodes: [{ id: "c1", body: "先做 header 与状态码对比", user: { name: "Yao" } }] } } },
        },
        timing: { dns: 0, tcp: 0, tls: 0, ttfb: 142, dl: 56 },
    },
    {
        id: 3, method: "WS", host: "stream.example.dev", path: "/ws/orders?symbol=btcusdt",
        status: 0, statusText: "101 Switching Protocols", proto: "HTTP/1.1", tls: "TLS 1.3",
        cipher: "TLS_AES_256_GCM_SHA384", server: "104.18.24.119:443", size: 8624, reqSize: 320,
        ms: 0, time: "14:08:31", source: "设备 · Pixel 8", kind: "ws", appId: "app.pixel8/com.coolkoi.demo",
        reqHeaders: { "upgrade": "websocket", "sec-websocket-version": "13" },
        respHeaders: { "connection": "upgrade" },
        frames: [
            { dir: "up", op: "text", time: "14:08:31", len: 74, payload: '{"op":"subscribe","channel":"orders","symbol":"btcusdt"}' },
            { dir: "down", op: "text", time: "14:08:32", len: 48, payload: '{"event":"subscribed","channel":"orders"}' },
            { dir: "down", op: "text", time: "14:08:35", len: 162, payload: '{"stream":"orders","symbol":"btcusdt","data":{"p":"64,218.50","q":"0.034","side":"buy","ts":1789012910512}}' },
            { dir: "down", op: "binary", time: "14:08:37", len: 128, bin: true },
            { dir: "down", op: "text", time: "14:08:40", len: 157, payload: '{"stream":"orders","symbol":"btcusdt","data":{"p":"64,224.10","q":"1.200","side":"sell","ts":1789012920041}}' },
            { dir: "up", op: "ping", time: "14:09:01", len: 4, payload: "ping" },
            { dir: "down", op: "pong", time: "14:09:01", len: 4, payload: "pong" },
        ],
        timing: { dns: 14, tcp: 22, tls: 34, ttfb: 0, dl: 0 },
    },
    {
        id: 4, method: "GET", host: "cdn.jsdelivr.net", path: "/npm/@tauri-apps/api@2.8.4/dist/index.min.js",
        status: 200, statusText: "OK", proto: "HTTP/2", tls: "TLS 1.3", cipher: "TLS_AES_128_GCM_SHA256",
        server: "104.16.85.20:443", size: 48210, reqSize: 0, ms: 84, time: "14:08:38",
        source: "本机代理", kind: "http", appId: "com.github.desktop", spilled: true,
        reqHeaders: { "accept-encoding": "gzip, br", referer: "https://tauri.app/" },
        respHeaders: {
            "content-type": "application/javascript; charset=utf-8",
            "cache-control": "public, max-age=30672000, immutable", "cf-cache-status": "HIT", age: "18422",
        },
        respBody: "/*! @tauri-apps/api v2.8.4 | MIT | Copyright 2024 Tauri Programme */\nvar _e0=()=>{const t=globalThis.__TAURI__;return t&&t.core?t.core.invoke(\"plugin:api|cmd0\",{a:0}):Promise.reject(new Error(\"__TAURI_INTERNALS__ not found\"))};\n/* … full payload spilled to cache file (48.2 KB) */",
        timing: { dns: 12, tcp: 22, tls: 30, ttfb: 14, dl: 6 },
    },
    {
        id: 5, method: "POST", host: "api.openai.com", path: "/v1/responses",
        status: 200, statusText: "OK", proto: "HTTP/2", tls: "TLS 1.3", cipher: "TLS_AES_128_GCM_SHA256",
        server: "104.18.7.192:443", size: 6210, reqSize: 1240, ms: 2486, time: "14:08:22",
        source: "本机代理", kind: "http", appId: "company.terminus", spilled: true,
        reqHeaders: { authorization: "Bearer sk-••••••••", "content-type": "application/json" },
        reqBody: { model: "gpt-oss", stream: true, input: "把这几个 HAR 会话按域名分组", tools: [{ type: "function" }] },
        respHeaders: { "content-type": "text/event-stream", "openai-version": "2024-12-12", "x-request-id": "req_9f2a…" },
        respBody: 'data: {"type":"response.output_text.delta","delta":"按"}\n\ndata: {"type":"response.output_text.delta","delta":"域名"}\n\ndata: {"type":"response.output_text.delta","delta":"分组"}\n\ndata: {"type":"response.completed"}\n\ndata: [DONE]\n',
        timing: { dns: 0, tcp: 0, tls: 16, ttfb: 612, dl: 1858 },
    },
    {
        id: 6, method: "GET", host: "api.github.com", path: "/user/repos?per_page=100",
        status: 304, statusText: "Not Modified", proto: "HTTP/2", tls: "TLS 1.3", cipher: "TLS_AES_128_GCM_SHA256",
        server: "140.82.112.6:443", size: 184, reqSize: 0, ms: 142, time: "14:08:15",
        source: "本机代理", kind: "http", appId: "com.github.desktop",
        reqHeaders: { "if-none-match": 'W/"8b1c…"' },
        respHeaders: { etag: 'W/"8b1c…"', "x-ratelimit-remaining": "4,940", "x-cache": "MISS from varnish" },
        timing: { dns: 8, tcp: 24, tls: 34, ttfb: 72, dl: 4 },
    },
    {
        id: 7, method: "PUT", host: "objects.r2.dev", path: "/inspection-logs/2026-09-11.arrow",
        status: 200, statusText: "OK", proto: "HTTP/1.1", tls: "TLS 1.3", cipher: "TLS_CHACHA20_POLY1305_SHA256",
        server: "104.18.28.11:443", size: 214, reqSize: 182044, ms: 526, time: "14:07:58",
        source: "本机代理", kind: "http", appId: "company.terminus",
        reqHeaders: { "content-type": "application/vnd.apache.arrow.stream", "x-amz-content-sha256": "STREAMING-UNSIGNED-PAYLOAD-TRAILER" },
        respHeaders: { etag: '"d8a1…"', "x-amz-request-id": "2a9f…" },
        respBody: { etag: "d8a1a0c3…", versionId: "v-8421" },
        timing: { dns: 22, tcp: 38, tls: 51, ttfb: 210, dl: 205 },
    },
    {
        id: 8, method: "GET", host: "developer.apple.com", path: "/fonts/fonts.css",
        status: 404, statusText: "Not Found", proto: "HTTP/2", tls: "TLS 1.3", cipher: "TLS_AES_256_GCM_SHA384",
        server: "17.253.144.10:443", size: 312, reqSize: 0, ms: 196, time: "14:07:41",
        source: "设备 · Pixel 8", kind: "http", appId: "app.pixel8/com.coolkoi.demo",
        reqHeaders: { "user-agent": "okhttp/4.12.0" },
        respHeaders: { "content-type": "text/html", "cf-cache-status": "DYNAMIC" },
        respBody: { errors: [{ status: "404", code: "RESOURCE_NOT_FOUND", title: "fonts.css 不存在" }] },
        timing: { dns: 30, tcp: 44, tls: 58, ttfb: 60, dl: 4 },
    },
    {
        id: 9, method: "POST", host: "r.jina.ai", path: "https://example.com/pricing",
        status: 200, statusText: "OK", proto: "HTTP/2", tls: "TLS 1.3", cipher: "TLS_AES_128_GCM_SHA256",
        server: "104.18.22.83:443", size: 18294, reqSize: 310, ms: 914, time: "14:07:20",
        source: "本机代理", kind: "http", appId: "company.terminus", spilled: true,
        reqHeaders: { "x-with-generated-alt": "true", accept: "text/plain" },
        respHeaders: { "content-type": "text/plain; charset=utf-8", "x-final-url": "https://example.com/pricing" },
        respBody: "Title: Pricing — Example\n\nThe only plan you need.\nFree for solo, $4 per seat after that.\n\n## Section 1\nEverything you need to ship a product — analytics, billing, and a status page.\n/* … full payload spilled to cache file (17.9 KB) */",
        timing: { dns: 14, tcp: 26, tls: 38, ttfb: 482, dl: 354 },
    },
    {
        id: 10, method: "GET", host: "api.github.com", path: "/octocat",
        status: 200, statusText: "OK", proto: "HTTP/2", tls: "TLS 1.3", cipher: "TLS_AES_128_GCM_SHA256",
        server: "140.82.112.6:443", size: 1124, reqSize: 0, ms: 204, time: "14:07:02",
        source: "本机代理", kind: "http", appId: "com.google.Chrome",
        reqHeaders: { accept: "application/vnd.github+json" },
        respHeaders: { "content-type": "application/json", "x-ratelimit-remaining": "4,952" },
        respBody: { login: "octocat", id: 583231, name: "The Octocat", public_repos: 8, followers: 14820 },
        timing: { dns: 6, tcp: 20, tls: 28, ttfb: 128, dl: 22 },
    },
    {
        id: 11, method: "DELETE", host: "api.linear.app", path: "/api/v2/comments/c1e9f",
        status: 500, statusText: "Internal Server Error", proto: "HTTP/2", tls: "TLS 1.3",
        cipher: "TLS_CHACHA20_POLY1305_SHA256", server: "35.186.224.25:443", size: 148, reqSize: 42,
        ms: 892, time: "14:06:47", source: "本机代理", kind: "http", appId: "com.google.Chrome",
        reqHeaders: { authorization: "Bearer lin_api_••••", "content-type": "application/json" },
        respHeaders: { "content-type": "application/json", "x-request-id": "req_err_71aa" },
        respBody: { error: "internal_error", error_description: "comment service unavailable", is_retryable: true },
        timing: { dns: 0, tcp: 0, tls: 0, ttfb: 872, dl: 20 },
    },
    {
        id: 12, method: "GET", host: "plausible.example.dev", path: "/api/stats/breakdown?period=day",
        status: 200, statusText: "OK", proto: "HTTP/2", tls: "TLS 1.3", cipher: "TLS_AES_128_GCM_SHA256",
        server: "104.18.19.44:443", size: 948, reqSize: 0, ms: 118, time: "14:06:30",
        source: "设备 · Pixel 8", kind: "http", appId: "app.pixel8/com.coolkoi.demo",
        reqHeaders: { authorization: "Bearer ••••" },
        respHeaders: { "content-type": "application/json" },
        respBody: { results: [{ page: "/pricing", visitors: 412 }, { page: "/docs", visitors: 288 }, { page: "/", visitors: 1024 }] },
        timing: { dns: 10, tcp: 18, tls: 26, ttfb: 52, dl: 12 },
    },
    {
        id: 13, method: "PATCH", host: "api.linear.app", path: "/api/v2/issues/QL-1842",
        status: 200, statusText: "OK", proto: "HTTP/2", tls: "TLS 1.3", cipher: "TLS_CHACHA20_POLY1305_SHA256",
        server: "35.186.224.25:443", size: 506, reqSize: 78, ms: 174, time: "14:06:12",
        source: "本机代理", kind: "http", appId: "com.google.Chrome",
        reqHeaders: { authorization: "Bearer lin_api_••••", "content-type": "application/json" },
        reqBody: { state: "In Review", assigneeId: "u_441" },
        respHeaders: { "content-type": "application/json" },
        respBody: { id: "QL-1842", state: { name: "In Review" }, updatedAt: "2026-09-11T14:06:12Z" },
        timing: { dns: 0, tcp: 0, tls: 0, ttfb: 128, dl: 46 },
    },
    {
        id: 14, method: "GET", host: "en.wikipedia.org", path: "/api/rest_v1/page/summary/QUIC",
        status: 301, statusText: "Moved Permanently", proto: "HTTP/2", tls: "TLS 1.3", cipher: "TLS_AES_256_GCM_SHA384",
        server: "208.80.154.224:443", size: 612, reqSize: 0, ms: 96, time: "14:05:58",
        source: "本机代理", kind: "http", appId: "com.google.Chrome",
        reqHeaders: { accept: "application/json" },
        respHeaders: { location: "https://en.wikipedia.org/api/rest_v1/page/summary/Quic", "cache-control": "max-age=86400" },
        timing: { dns: 40, tcp: 30, tls: 18, ttfb: 6, dl: 2 },
    },
    {
        id: 15, method: "GET", host: "cdn.shop.example", path: "/assets/earbuds-pro-hero.svg",
        status: 200, statusText: "OK", proto: "HTTP/2", tls: "TLS 1.3", cipher: "TLS_AES_128_GCM_SHA256",
        server: "104.18.31.6:443", size: 8420, reqSize: 0, ms: 64, time: "14:09:12",
        source: "本机代理", kind: "http", appId: "company.terminus",
        reqHeaders: { accept: "image/avif,image/webp,image/svg+xml,image/*,*/*;q=0.8", referer: "https://shop.example/products/earbuds-pro" },
        respHeaders: { "content-type": "image/svg+xml", "cache-control": "public, max-age=31536000, immutable", "content-length": "8420" },
        respBody: PRODUCT_SVG,
        timing: { dns: 10, tcp: 18, tls: 24, ttfb: 8, dl: 4 },
    },
    {
        id: 16, method: "GET", host: "shop.example", path: "/products/earbuds-pro",
        status: 200, statusText: "OK", proto: "HTTP/2", tls: "TLS 1.3", cipher: "TLS_CHACHA20_POLY1305_SHA256",
        server: "104.18.31.10:443", size: 6284, reqSize: 320, ms: 226, time: "14:09:10",
        source: "本机代理", kind: "http", appId: "company.terminus",
        reqHeaders: { accept: "text/html,application/xhtml+xml", "user-agent": "Mozilla/5.0 Qianlier/1.0" },
        respHeaders: { "content-type": "text/html; charset=utf-8", "cache-control": "public, max-age=0", "content-encoding": "gzip" },
        respBody: PRODUCT_HTML,
        timing: { dns: 12, tcp: 22, tls: 30, ttfb: 118, dl: 44 },
    },
    {
        id: 17, method: "GET", host: "shop.example", path: "/static/app.css",
        status: 200, statusText: "OK", proto: "HTTP/2", tls: "TLS 1.3", cipher: "TLS_CHACHA20_POLY1305_SHA256",
        server: "104.18.31.10:443", size: 5310, reqSize: 0, ms: 58, time: "14:09:11",
        source: "本机代理", kind: "http", appId: "company.terminus",
        reqHeaders: { accept: "text/css,*/*;q=0.1", referer: "https://shop.example/products/earbuds-pro" },
        respHeaders: { "content-type": "text/css; charset=utf-8", "cache-control": "public, max-age=31536000, immutable" },
        respBody: STORE_CSS,
        timing: { dns: 0, tcp: 0, tls: 0, ttfb: 40, dl: 18 },
    },
];
