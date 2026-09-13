import { invoke, isTauri } from "@tauri-apps/api/core";
import { trafficStore } from "$lib/stores/trafficStore";
import { createDesignDetail } from "$lib/fixtures/design/records";
import type {
  BodyRecord,
  ProxyTrafficDetail,
  TrafficDetail,
  TrafficRecord,
} from "$lib/types/traffic";

const JSON_BODY =
  '{"slideshow":{"author":"Qianlier","title":"Body format fixture","slides":[{"type":"all","title":"JSON sample"}]}}';
const XML_BODY =
  '<?xml version="1.0" encoding="UTF-8"?><slideshow><title>XML sample</title><slide type="all"><item>Qianlier</item></slide></slideshow>';
const CSS_BODY =
  "body{margin:0;color:#e5e7eb;background:#17191d}.session-row:hover{background:rgba(79,140,255,.12)}@media (max-width:720px){.content-panel{grid-template-columns:1fr}}";
const PNG_1X1 =
  "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=";
const TEXT_BODY = "User-agent: *\nDisallow: /deny\n";
const BINARY_BODY = [
  0x00, 0xff, 0x10, 0x80, 0x51, 0x4c, 0x52, 0x00, 0xde, 0xad, 0xbe, 0xef, 0x01,
  0x02, 0x03, 0x04, 0x7f, 0x81, 0xfe, 0x20, 0x00, 0x99, 0xaa, 0x55, 0x13, 0x37,
  0xc0, 0xde, 0xfa, 0xce, 0xb0, 0x0c,
];

interface PreviewBody {
  contentType: string;
  body: BodyRecord;
}

function textBody(contentType: string, text: string): PreviewBody {
  return {
    contentType,
    body: {
      size: new TextEncoder().encode(text).length,
      content: { type: "Text", data: text },
      truncated: false,
      encoding: "utf-8",
    },
  };
}

function previewBody(record: TrafficRecord): PreviewBody {
  switch (record.id) {
    case "1":
      return textBody("application/json; charset=utf-8", JSON_BODY);
    case "2":
      return textBody("application/xml", XML_BODY);
    case "3":
      return {
        contentType: "image/png",
        body: {
          size: 68,
          content: { type: "Base64", data: PNG_1X1 },
          truncated: false,
          encoding: "base64",
        },
      };
    case "4":
      return textBody("text/plain; charset=utf-8", TEXT_BODY);
    case "5":
      return {
        contentType: "application/octet-stream",
        body: {
          size: BINARY_BODY.length,
          content: { type: "Binary", data: BINARY_BODY },
          truncated: false,
          encoding: null,
        },
      };
    case "6":
      return textBody("text/css; charset=utf-8", CSS_BODY);
    default:
      return textBody(
        "application/json; charset=utf-8",
        JSON.stringify({ preview: true, id: record.id, path: record.path }),
      );
  }
}

function statusText(status: number): string {
  if (status === 200) return "OK";
  if (status === 201) return "Created";
  if (status === 204) return "No Content";
  if (status === 401) return "Unauthorized";
  if (status === 500) return "Internal Server Error";
  return "Unknown";
}

function createPreviewDetail(record: TrafficRecord): ProxyTrafficDetail {
  const fixture = previewBody(record);
  const status = record.statusCode ?? 200;
  const hasBody = status !== 204;
  const duration = record.durationMs ?? 0;
  const start = Date.now() - duration;

  return {
    type: "proxy",
    id: record.id,
    request: {
      method: record.method ?? "GET",
      uri: `${record.tlsEnabled ? "https" : "http"}://${record.host ?? "preview.local"}${record.path ?? "/"}`,
      scheme: record.tlsEnabled ? "https" : "http",
      host: record.host ?? "preview.local",
      path: record.path ?? "/",
      query: null,
      headers: {
        Accept: ["*/*"],
        Host: [record.host ?? "preview.local"],
        "User-Agent": ["Qianlier Preview/1.0"],
      },
      body: null,
      content_type: null,
      content_length: null,
    },
    response: {
      status_code: status,
      status_text: statusText(status),
      headers: {
        "Content-Type": [fixture.contentType],
        Server: ["qianlier-preview"],
      },
      body: hasBody ? fixture.body : null,
      content_type: fixture.contentType,
      content_length: hasBody ? fixture.body.size : 0,
    },
    timing: {
      start_time: start,
      dns_end: start + Math.min(8, duration),
      connect_end: start + Math.min(16, duration),
      tls_end: record.tlsEnabled ? start + Math.min(24, duration) : null,
      request_time: start + Math.min(30, duration),
      ttfb: start + Math.max(0, duration - 4),
      response_time: start + duration,
      end_time: start + duration,
      total_duration_ms: duration,
    },
    metadata: {
      source: record.sourceType === "tunnel" ? "tunnel" : "proxy",
      client_addr: "127.0.0.1:54321",
      server_addr: `${record.host ?? "preview.local"}:443`,
      tls_enabled: record.tlsEnabled ?? false,
      tls_version: record.tlsEnabled ? "TLS 1.3" : null,
      cipher_suite: record.tlsEnabled ? "TLS_AES_128_GCM_SHA256" : null,
      http_version: "HTTP/2.0",
      tags: ["preview-fixture"],
      notes: null,
      device_id: record.deviceId ?? null,
      device_name: record.deviceName ?? null,
      connection_id: null,
      tunnel_type: record.tunnelType ?? null,
      inspection_mode: record.inspectionMode ?? null,
    },
  };
}

// ── Session detail cache ────────────────────────────────────────────────
// Switching sessions previously reset every detail tab to a "Loading…"
// placeholder before the (usually already-local) detail resolved, producing
// a visible flash. Keep a small bounded cache so revisiting a record renders
// synchronously; only the first open shows the loading state.
const DETAIL_CACHE_MAX = 200;
const detailCache = new Map<string, TrafficDetail | null>();

function cacheSet(id: string, detail: TrafficDetail | null): void {
  if (detailCache.has(id)) detailCache.delete(id);
  detailCache.set(id, detail);
  if (detailCache.size > DETAIL_CACHE_MAX) {
    const oldest = detailCache.keys().next().value;
    if (oldest !== undefined) detailCache.delete(oldest);
  }
}

/** Synchronously return a previously loaded detail, if any (no flash). */
export function getCachedTrafficDetail(
  id: string | null | undefined,
): TrafficDetail | null | undefined {
  if (!id) return undefined;
  return detailCache.get(id);
}

/** Drop one (or all, when id omitted) cached details, e.g. after a note edit. */
export function invalidateTrafficDetail(id?: string): void {
  if (id === undefined) detailCache.clear();
  else detailCache.delete(id);
}

export async function loadTrafficDetail(
  id: string,
): Promise<TrafficDetail | null> {
  if (isTauri()) {
    const detail = await invoke<TrafficDetail | null>("get_traffic_detail", {
      id,
    });
    cacheSet(id, detail);
    return detail;
  }

  const record = trafficStore
    .getState()
    .records.find((candidate) => candidate.id === id);
  const detail =
    createDesignDetail(id) ??
    (record?.type === "Proxy" ? createPreviewDetail(record) : null);
  cacheSet(id, detail);
  return detail;
}
