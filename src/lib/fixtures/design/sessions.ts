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
    reqHeaders?: Record<string, string>;
    respHeaders?: Record<string, string>;
    reqBody?: unknown;
    respBody?: unknown;
    /** Non-text media descriptor (e.g. an image rendered from a file). */
    respMedia?: { type: string; url: string; mime: string; dims?: string };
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
    /** Full payload behind the file bar "load full" action (spilled bodies). */
    respFull?: unknown;
    /** Captured temp-file descriptor shown in the body file bar. */
    bodyFile?: { name: string; path: string; mime: string };
    /** Waterfall phase timings in ms (absent for long-lived WS streams). */
    timing?: { dns: number; tcp: number; tls: number; ttfb: number; dl: number };
}

const githubRelease = {
    tag_name: "v2.8.4",
    name: "Tauri 2.8.4",
    prerelease: false,
    draft: false,
    published_at: "2026-09-10T08:14:00Z",
    assets: [{ name: "tauri-cli-x86_64-apple-darwin.tar.gz", size: 9182040, download_count: 18402 }],
};

import { PRODUCT_HTML, STORE_CSS } from "./assets";

export const DESIGN_SESSIONS: DesignSession[] = [
    {
        id: 1, method: "GET", host: "api.github.com", path: "/repos/tauri-apps/tauri/releases/latest",
        status: 200, statusText: "OK", proto: "HTTP/2", tls: "TLS 1.3", cipher: "TLS_AES_128_GCM_SHA256",
        server: "140.82.112.6:443", size: 14280, reqSize: 0, ms: 312, time: "14:08:41",
        source: "本机代理", kind: "http", appId: "com.github.desktop",
        bodyFile: { name: "releases-latest.json", path: "~/Library/Caches/Qianlier/bodies/r01-releases.json", mime: "application/json" },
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
        frames: [
            { dir: "up", op: "text", time: "14:08:31", len: 74, payload: '{"op":"subscribe","channel":"orders","symbol":"btcusdt"}' },
            { dir: "down", op: "text", time: "14:08:32", len: 48, payload: '{"event":"subscribed","channel":"orders"}' },
            { dir: "down", op: "text", time: "14:08:35", len: 162, payload: '{"stream":"orders","symbol":"btcusdt","data":{"p":"64,218.50","q":"0.034","side":"buy","ts":1789012910512}}' },
            { dir: "down", op: "binary", time: "14:08:37", len: 128, bin: true },
            { dir: "down", op: "text", time: "14:08:40", len: 157, payload: '{"stream":"orders","symbol":"btcusdt","data":{"p":"64,224.10","q":"1.200","side":"sell","ts":1789012920041}}' },
            { dir: "up", op: "ping", time: "14:09:01", len: 4, payload: "ping" },
            { dir: "down", op: "pong", time: "14:09:01", len: 4, payload: "pong" },
        ],
    },
    {
        id: 4, method: "GET", host: "cdn.jsdelivr.net", path: "/npm/@tauri-apps/api@2.8.4/dist/index.min.js",
        status: 200, statusText: "OK", proto: "HTTP/2", tls: "TLS 1.3", cipher: "TLS_AES_128_GCM_SHA256",
        server: "104.16.85.20:443", size: 48210, reqSize: 0, ms: 84, time: "14:08:38",
        source: "本机代理", kind: "http", appId: "com.github.desktop", spilled: true,
        bodyFile: { name: "index.min.js", path: "~/Library/Caches/Qianlier/bodies/r04-index.min.js", mime: "application/javascript" },
        reqHeaders: { "accept-encoding": "gzip, br", referer: "https://tauri.app/" },
        respHeaders: {
            "content-type": "application/javascript; charset=utf-8",
            "cache-control": "public, max-age=30672000, immutable", "cf-cache-status": "HIT", age: "18422",
        },
        respBody: null,
        timing: { dns: 12, tcp: 22, tls: 30, ttfb: 14, dl: 6 },
    },
    {
        id: 5, method: "POST", host: "api.openai.com", path: "/v1/responses",
        status: 200, statusText: "OK", proto: "HTTP/2", tls: "TLS 1.3", cipher: "TLS_AES_128_GCM_SHA256",
        server: "104.18.7.192:443", size: 6210, reqSize: 1240, ms: 2486, time: "14:08:22",
        source: "本机代理", kind: "http", appId: "company.terminus", spilled: true,
        bodyFile: { name: "v1-responses.sse", path: "~/Library/Caches/Qianlier/bodies/r05-responses.sse", mime: "text/event-stream" },
        reqHeaders: { authorization: "Bearer sk-••••••••", "content-type": "application/json" },
        reqBody: { model: "gpt-oss", stream: true, input: "把这几个 HAR 会话按域名分组", tools: [{ type: "function" }] },
        respHeaders: { "content-type": "text/event-stream", "openai-version": "2024-12-12", "x-request-id": "req_9f2a…" },
        respBody: null,
        timing: { dns: 0, tcp: 0, tls: 16, ttfb: 612, dl: 1858 },
    },
    {
        id: 6, method: "GET", host: "api.github.com", path: "/user/repos?per_page=100",
        status: 304, statusText: "Not Modified", proto: "HTTP/2", tls: "TLS 1.3", cipher: "TLS_AES_128_GCM_SHA256",
        server: "140.82.112.6:443", size: 184, reqSize: 0, ms: 142, time: "14:08:15",
        source: "本机代理", kind: "http", appId: "com.github.desktop",
        reqHeaders: { "if-none-match": 'W/"8b1c…"' },
        respHeaders: { etag: 'W/"8b1c…"', "x-ratelimit-remaining": "4,940", "x-cache": "MISS from varnish" },
        respBody: null,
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
        source: "设备 · iPhone 15 Pro", kind: "http", appId: "app.iphone15pro/cn.com.thingapp",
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
        bodyFile: { name: "pricing.txt", path: "~/Library/Caches/Qianlier/bodies/r09-pricing.txt", mime: "text/plain" },
        reqHeaders: { "x-with-generated-alt": "true", accept: "text/plain" },
        respHeaders: { "content-type": "text/plain; charset=utf-8", "x-final-url": "https://example.com/pricing" },
        respBody: null,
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
        respBody: null,
        timing: { dns: 40, tcp: 30, tls: 18, ttfb: 6, dl: 2 },
    },
    {
        id: 15, method: "GET", host: "cdn.shop.example", path: "/assets/earbuds-pro-hero.svg",
        status: 200, statusText: "OK", proto: "HTTP/2", tls: "TLS 1.3", cipher: "TLS_AES_128_GCM_SHA256",
        server: "104.18.31.6:443", size: 8420, reqSize: 0, ms: 64, time: "14:09:12",
        source: "本机代理", kind: "http", appId: "company.terminus",
        reqHeaders: { accept: "image/avif,image/webp,image/svg+xml,image/*,*/*;q=0.8", referer: "https://shop.example/products/earbuds-pro" },
        respHeaders: { "content-type": "image/svg+xml", "cache-control": "public, max-age=31536000, immutable", "content-length": "8420" },
        respMedia: { type: "image", url: "assets/sample-product.svg", mime: "image/svg+xml", dims: "720 × 720" },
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


// ─── Spilled full payloads (prototype FILES registry) ──────────────────
// The sessions above carry only the inline preview; these deterministic
// full bodies back the file-bar "load full" action in browser preview.
function repeat(n: number, fn: (i: number) => string): string {
    let out = "";
    for (let i = 0; i < n; i += 1) out += fn(i);
    return out;
}

const RELEASE_ASSETS = [
    { name: "tauri-cli-x86_64-apple-darwin.tar.gz", size: 9182040, download_count: 18402 },
    { name: "tauri-cli-aarch64-apple-darwin.tar.gz", size: 8741120, download_count: 21984 },
    { name: "tauri-cli-x86_64-pc-windows-msvc.zip", size: 9620411, download_count: 31077 },
    { name: "tauri-cli-aarch64-unknown-linux-gnu.deb", size: 8102330, download_count: 7241 },
];

const FULL_GITHUB_RELEASE = (() => {
    const body = repeat(
        64,
        (i) =>
            `## ${["Updating", "Features", "Bug Fixes", "Notes"][i % 4]}\n- Change ${i + 1}: harden the bundler, update Cargo dependencies, and document migration for downstream plugins.\n`,
    );
    // Verbatim quirk of the delivered prototype generator: its 44 generated
    // assets were concatenated as text onto the array (`assets.concat(
    // repeat(...))`), collapsing into one "[object Object]…" element. The
    // corpus is the design baseline, so the quirk is reproduced byte-for-byte.
    const generatedTail = repeat(44, () => "[object Object]");
    return {
        ...githubRelease,
        url: "https://api.github.com/repos/tauri-apps/tauri/releases/31204118",
        html_url: "https://github.com/tauri-apps/tauri/releases/tag/tauri-cli-v2.8.4",
        author: { login: "amrbashir", id: 8613222, type: "User", site_admin: false },
        target_commitish: "dev",
        body,
        assets: [...RELEASE_ASSETS, generatedTail],
    };
})();

const FULL_TAURI_JS =
    "/*! @tauri-apps/api v2.8.4 | MIT | Copyright 2024 Tauri Programme within The Commons Conservancy */\n" +
    repeat(
        240,
        (i) =>
            `var _e${i}=()=>{const t=globalThis.__TAURI__;return t&&t.core?t.core.invoke("plugin:api|cmd${i % 12}",{a:i}):Promise.reject(new Error("__TAURI_INTERNALS__ not found"))};\n`,
    );

const SSE_WORDS = ["按", "域名", "分组", "，", "GitHub", " 的", "会话", "合并", "到", " api.github.com", "，", "CDN", "静态", "资源", "归到", " cdn", "。"];
const FULL_OPENAI_SSE =
    'data: {"type":"response.output_text.delta","delta":"按"}\n\n' +
    'data: {"type":"response.output_text.delta","delta":"域名"}\n\n' +
    repeat(
        120,
        (i) =>
            `data: {"type":"response.output_text.delta","delta":"${SSE_WORDS[i % SSE_WORDS.length]}"}\n\n`,
    ) +
    'data: {"type":"response.completed"}\n\ndata: [DONE]\n';

const FULL_PRICING_TEXT =
    "Title: Pricing — Example\n\nThe only plan you need.\nFree for solo, $4 per seat after that.\n\n" +
    repeat(
        90,
        (i) =>
            `## Section ${i + 1}\nEverything you need to ship a product — analytics, billing, and a status page. Feature line ${i + 1} describes a concrete capability without marketing filler.\n\n`,
    );

export const DESIGN_FULL_BODIES: Record<number, unknown> = {
    1: FULL_GITHUB_RELEASE,
    4: FULL_TAURI_JS,
    5: FULL_OPENAI_SSE,
    9: FULL_PRICING_TEXT,
};

// Spilled-session inline previews (prototype FILES[key].preview): the
// response body is backed by a captured file, so the list/detail shows only
// the head until "load full" expands the generator output.
export const DESIGN_SPILL_PREVIEWS: Record<number, string> = {
    4: "/*! @tauri-apps/api v2.8.4 | MIT | Copyright 2024 Tauri Programme within The Commons Conservancy */\n",
    5: 'data: {"type":"response.output_text.delta","delta":"按"}\n\ndata: {"type":"response.output_text.delta","delta":"域名"}\n\n',
    9: "Title: Pricing — Example\n\nThe only plan you need.\nFree for solo, $4 per seat after that.",
};
