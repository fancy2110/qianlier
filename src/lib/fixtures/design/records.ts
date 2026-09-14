/**
 * Project the design-baseline sessions into the app's runtime types:
 * `TrafficRecord` list rows (with WebSocket frames, GraphQL tags and seeded
 * replay threads) and `ProxyTrafficDetail` rich details (headers/bodies/
 * waterfall).
 *
 * Browser preview consumes these so the workbench renders exactly the
 * delivered prototype. Field shapes mirror the backend DTOs in
 * `src/lib/types/traffic.ts`; see the fixture header doc for why this corpus
 * is separate from the replayable `fixtures.rs` scenarios.
 */
import type {
    BodyFileRef,
    BodyRecord,
    MetadataRecord,
    ProxyTrafficDetail,
    RequestRecord,
    ResponseRecord,
    TimingRecord,
    TrafficRecord,
    WsFramePayload,
} from "$lib/types/traffic";
import {
    DESIGN_FULL_BODIES,
    DESIGN_SESSIONS,
    DESIGN_SPILL_PREVIEWS,
    type DesignFrame,
    type DesignSession,
} from "./sessions";
import { PRODUCT_SVG } from "./assets";

export function designRecordId(id: number): string {
    return `design-${id}`;
}

const WS_OPCODES: Record<DesignFrame["op"], number> = {
    text: 1,
    binary: 2,
    ping: 9,
    pong: 10,
};

function utf8Length(value: string): number {
    return new TextEncoder().encode(value).length;
}

function framePayload(frame: DesignFrame): number[] {
    if (frame.bin) {
        // Mirror the prototype's deterministic binary entropy for hex views.
        return Array.from(
            { length: frame.len },
            (_, i) => (0x1a + i * 7 + (((i / 16) | 0) as number) * 3) & 0xff,
        );
    }
    return Array.from(new TextEncoder().encode(frame.payload ?? ""));
}

function toWsFrames(session: DesignSession): WsFramePayload[] {
    return (session.frames ?? []).map((frame, index) => ({
        opcode: WS_OPCODES[frame.op],
        opcode_label: frame.op,
        is_final: true,
        is_masked: frame.dir === "up",
        from_client: frame.dir === "up",
        payload_bytes: framePayload(frame),
        // The design corpus declares wire-frame lengths that may differ from
        // the preview string's UTF-8 byte count; the list/drawer show the
        // declared length, mirroring the prototype.
        declared_len: frame.len,
        payload_preview: frame.bin
            ? `binary · ${frame.len} B`
            : (frame.payload ?? ""),
        sequence: index + 1,
        time: frame.time,
    }));
}

function isTunnel(session: DesignSession): boolean {
    return !session.source.startsWith("本机");
}

// APP_CATALOG short labels (assets/app.js): bilingual for the demo store.
const APP_SHORT: Record<string, { "zh-CN": string; en: string }> = {
    "com.google.Chrome": { "zh-CN": "Chrome", en: "Chrome" },
    "com.github.desktop": { "zh-CN": "GitHub", en: "GitHub" },
    "company.terminus": { "zh-CN": "Terminus", en: "Terminus" },
    "app.pixel8/com.coolkoi.demo": { "zh-CN": "商城", en: "Demo" },
    "app.iphone15pro/cn.com.thingapp": { "zh-CN": "ThingApp", en: "ThingApp" },
};

/** Session-row app tag for a design app id, resolved per active language. */
export function designAppShort(
    appId: string | undefined,
    lang: string,
): string | undefined {
    if (!appId) return undefined;
    return APP_SHORT[appId]?.[lang === "en" ? "en" : "zh-CN"];
}

/** Catalog subtitle for a design app id (bundle/package attribution line). */
export function designAppSub(appId: string | undefined): string | undefined {
    if (!appId) return undefined;
    return APP_SUB[appId];
}

const APP_SUB: Record<string, string> = {
    "com.google.Chrome": "com.google.Chrome · PID 4821",
    "com.tinyspeck.slackmacgap": "com.tinyspeck.slackmacgap",
    "com.github.desktop": "com.github.desktop",
    "company.terminus": "company.terminus · PID 9310",
    "app.pixel8/com.instagram.android": "com.instagram.android · Android 14",
    "app.pixel8/com.coolkoi.demo": "com.coolkoi.demo · Android 14",
    "app.iphone15pro/cn.com.thingapp": "cn.com.thingapp · iOS 18",
};

const REPLAY_SEED = [
    { seq: 1, id: 101, time: "14:09:02", status: 304, statusText: "Not Modified", ms: 168, size: 184, timing: { dns: 0, tcp: 0, tls: 0, ttfb: 122, dl: 46 } },
    { seq: 2, id: 102, time: "14:09:14", status: 200, statusText: "OK", ms: 287, size: 14280, timing: { dns: 16, tcp: 28, tls: 38, ttfb: 152, dl: 53 } },
] as const;

function listRecord(
    session: DesignSession,
    frames: WsFramePayload[] | undefined,
): TrafficRecord {
    const tunnel = isTunnel(session);
    const isWs = session.kind === "ws";
    const isGql = session.kind === "graphql";
    const deviceId = isTunnel
        ? (session.appId?.startsWith("app.iphone") ? "iphone-15-pro" : "pixel-8")
        : undefined;
    return {
        id: designRecordId(session.id),
        type: "Proxy",
        method: session.method,
        path: session.path,
        url: `https://${session.host}${session.path}`,
        host: session.host,
        statusCode: isWs ? 0 : session.status,
        statusText: isWs ? "101 Switching Protocols" : session.statusText,
        tlsEnabled: session.tls !== null,
        durationMs: session.ms,
        responseSize: session.size,
        requestSize: session.reqSize,
        time: session.time,
        tlsVersion: session.tls ?? undefined,
        title: session.host,
        protocol: session.proto,
        sourceType: tunnel ? "tunnel" : "proxy",
        deviceId,
        deviceName: tunnel ? session.source.replace("设备 · ", "") : undefined,
        appId: session.appId,
        graphqlOperation: isGql
            ? `${session.gqlType === "mutation" ? "Mutation" : "Query"}: ${session.gqlName}`
            : undefined,
        ws_frame: frames?.[0],
        ws_frames: frames,
    };
}

/** Project design sessions to session-list records (parents + replay kids). */
export function createDesignRecords(): TrafficRecord[] {
    // Prototype `filtered()` orders parents by capture time descending;
    // replay children never participate in the sort (they render under the
    // origin row), so parents are emitted in that order and kids stay nested.
    const ordered = [...DESIGN_SESSIONS].sort((a, b) =>
        b.time.localeCompare(a.time),
    );
    const records: TrafficRecord[] = [];
    for (const session of ordered) {
        const frames = session.kind === "ws" ? toWsFrames(session) : undefined;
        const parent = listRecord(session, frames);

        if (session.id === 1) {
            const kids = REPLAY_SEED.map((kid) => {
                const child = listRecord(session, frames);
                child.id = designRecordId(kid.id);
                child.statusCode = kid.status;
                child.statusText = kid.statusText;
                child.durationMs = kid.ms;
                child.responseSize = kid.size;
                child.time = kid.time;
                child.replay = {
                    originId: parent.id,
                    seq: kid.seq,
                    deltaMs: kid.ms - session.ms,
                };
                return child;
            });
            parent.replies = kids;
            records.push(parent, ...kids);
        } else {
            records.push(parent);
        }
    }
    return records;
}

/** Id of the default-selected design record. */
export const firstDesignRecordId = designRecordId(1);

// ─── Rich detail projection ────────────────────────────────────────────

function textBody(content: unknown): BodyRecord {
    const text =
        typeof content === "string" ? content : JSON.stringify(content, null, 2);
    return {
        size: utf8Length(text),
        content: { type: "Text", data: text },
        truncated: false,
        encoding: "utf-8",
    };
}

function headersMap(
    headers: Record<string, string>,
): Record<string, string[]> {
    return Object.fromEntries(
        Object.entries(headers).map(([key, value]) => [key, [value]]),
    );
}

function timingOf(session: DesignSession): TimingRecord {
    const t = session.timing ?? { dns: 0, tcp: 0, tls: 0, ttfb: 0, dl: 0 };
    // Fixed baseline epoch; the waterfall reads relative offsets, not wall time.
    const base = 1_789_000_000_000 + session.id * 1000;
    const dns = t.dns;
    const connect = dns + t.tcp;
    const tlsEnd = session.tls ? connect + t.tls : null;
    const ttfb = (tlsEnd ?? connect) + t.ttfb;
    const total = dns + t.tcp + t.tls + t.ttfb + t.dl;
    return {
        start_time: base,
        dns_end: base + dns,
        connect_end: base + connect,
        tls_end: tlsEnd === null ? null : base + tlsEnd,
        request_time: base + (tlsEnd ?? connect),
        ttfb,
        response_time: base + total - t.dl,
        end_time: base + total,
        total_duration_ms: total,
    };
}

function designTags(session: DesignSession): string[] {
    if (session.kind === "ws") {
        return isTunnel(session) ? ["websocket", "tunnel"] : ["websocket"];
    }
    const tags = [session.tls ? "https" : "http"];
    if (session.kind === "graphql") tags.push("graphql");
    return tags;
}

function detailForSession(session: DesignSession): ProxyTrafficDetail {
    const tunnel = isTunnel(session);
    const isWs = session.kind === "ws";
    const scheme = session.tls ? "https" : "http";
    const reqContentType =
        session.reqHeaders?.["content-type"] ??
        session.reqHeaders?.["Content-Type"] ??
        null;

    const request: RequestRecord = {
        method: session.method,
        uri: `${scheme}://${session.host}${session.path}`,
        scheme,
        host: session.host,
        path: session.path.split("?")[0],
        query: session.path.includes("?")
            ? session.path.split("?")[1]
            : null,
        headers: headersMap(session.reqHeaders ?? {}),
        body:
            session.reqBody !== undefined ? textBody(session.reqBody) : null,
        content_type:
            session.reqBody !== undefined
                ? (reqContentType ?? "application/json")
                : null,
        content_length: session.reqSize || null,
    };

    const responseContentType =
        session.respMedia?.mime ??
        session.respHeaders?.["content-type"] ??
        (typeof session.respBody === "string"
            ? "text/plain"
            : "application/json");

    let response: ResponseRecord | null = null;
    if (!isWs) {
        const full = DESIGN_FULL_BODIES[session.id];
        const fullText =
            full !== undefined
                ? typeof full === "string"
                    ? full
                    : JSON.stringify(full, null, 2)
                : null;
        // Spilled sessions stream the body to a captured file; the inline
        // body is only the FILES preview head until "load full" expands it.
        const inlineBody =
            session.respBody != null
                ? session.respBody
                : session.respMedia
                  ? PRODUCT_SVG
                  : (DESIGN_SPILL_PREVIEWS[session.id] ?? null);
        response = {
            status_code: session.status,
            status_text: session.statusText,
            headers: headersMap(session.respHeaders ?? {}),
            body: inlineBody !== null ? textBody(inlineBody) : null,
            content_type: responseContentType,
            content_length: session.size,
            file: session.bodyFile
                ? {
                      name: session.bodyFile.name,
                      path: session.bodyFile.path,
                      mime: session.bodyFile.mime,
                      size: fullText ? utf8Length(fullText) : session.size,
                  }
                : undefined,
        };
    }

    const metadata: MetadataRecord = {
        source: tunnel ? "tunnel" : "proxy",
        client_addr: `127.0.0.1:531${session.id}4`,
        server_addr: session.server,
        tls_enabled: session.tls !== null,
        tls_version: session.tls,
        cipher_suite: session.cipher,
        http_version: session.proto,
        alpn: session.proto === "HTTP/2" ? "h2" : "http/1.1",
        tags: designTags(session),
        notes: null,
        device_id: tunnel
            ? (session.appId?.startsWith("app.iphone")
                ? "iphone-15-pro"
                : "pixel-8")
            : null,
        device_name: tunnel
            ? session.source.replace("设备 · ", "")
            : null,
        connection_id: isWs ? `conn-ws-${session.id}` : null,
        tunnel_type: tunnel ? "http_proxy" : null,
        inspection_mode: tunnel ? "tls_mitm" : null,
    };

    const detail: ProxyTrafficDetail = {
        type: "proxy",
        id: designRecordId(session.id),
        request,
        response,
        timing: timingOf(session),
        metadata,
    };

    if (session.kind === "graphql") {
        detail.graphql_query = session.gqlQuery;
        detail.graphql_variables = JSON.stringify(session.gqlVars, null, 2);
        detail.graphql_operation_name = session.gqlName;
    }

    return detail;
}

/** Replay-child overrides keyed by design list id (prototype REPLIES seeds). */
export interface DesignReplayOverride {
    /** Design session id the replay was issued against (default: 1). */
    originId?: number;
    status: number;
    statusText: string;
    ms: number;
    size: number;
    timing: DesignSession["timing"];
    method?: string;
    reqHeaders?: Record<string, string>;
    reqBody?: unknown;
}

const REPLAY_OVERRIDES: Record<
    number,
    DesignReplayOverride
> = {
    101: { status: 304, statusText: "Not Modified", ms: 168, size: 184, timing: { dns: 0, tcp: 0, tls: 0, ttfb: 122, dl: 46 } },
    102: { status: 200, statusText: "OK", ms: 287, size: 14280, timing: { dns: 16, tcp: 28, tls: 38, ttfb: 152, dl: 53 } },
};

// Replays issued in browser preview (prototype appends them to REPLIES).
const RUNTIME_REPLAY_OVERRIDES: Record<number, DesignReplayOverride> = {};

/** Register a preview-issued replay so its rich detail matches the override. */
export function registerDesignReplay(
    id: string,
    override: DesignReplayOverride,
): void {
    RUNTIME_REPLAY_OVERRIDES[Number(id.replace("design-", ""))] = override;
}

/** Build the rich detail for a design session id, or null when unknown. */
export function createDesignDetail(id: string): ProxyTrafficDetail | null {
    const numeric = Number(id.replace("design-", ""));
    const seededOverride = REPLAY_OVERRIDES[numeric];
    if (seededOverride) {
        const base = DESIGN_SESSIONS.find((s) => s.id === 1);
        if (!base) return null;
        const merged: DesignSession = {
            ...base,
            id: numeric,
            status: seededOverride.status,
            statusText: seededOverride.statusText,
            ms: seededOverride.ms,
            size: seededOverride.size,
            timing: seededOverride.timing,
            method: seededOverride.method ?? base.method,
        };
        return detailForSession(merged);
    }
    const runtimeOverride = RUNTIME_REPLAY_OVERRIDES[numeric];
    if (runtimeOverride) {
        const origin = DESIGN_SESSIONS.find(
            (s) => s.id === (runtimeOverride.originId ?? 1),
        );
        if (!origin) return null;
        const merged: DesignSession = {
            ...origin,
            ...(runtimeOverride.reqHeaders
                ? { reqHeaders: runtimeOverride.reqHeaders }
                : {}),
            ...(runtimeOverride.reqBody !== undefined
                ? { reqBody: runtimeOverride.reqBody }
                : {}),
            id: numeric,
            status: runtimeOverride.status,
            statusText: runtimeOverride.statusText,
            ms: runtimeOverride.ms,
            size: runtimeOverride.size,
            timing: runtimeOverride.timing,
            method: runtimeOverride.method ?? origin.method,
        };
        return detailForSession(merged);
    }
    const session = DESIGN_SESSIONS.find((s) => s.id === numeric);
    return session ? detailForSession(session) : null;
}

/** Full spilled body text for a design id, or null (preview-only/Tauri). */
export function designFullBodyText(id: string): string | null {
    const numeric = Number(id.replace("design-", ""));
    const full = DESIGN_FULL_BODIES[numeric];
    if (full === undefined) return null;
    return typeof full === "string" ? full : JSON.stringify(full, null, 2);
}

/** Inline response body text for a design asset session (e.g. SVG / CSS). */
export function designAssetBody(id: string): string | null {
    const numeric = Number(id.replace("design-", ""));
    // Media-only sessions carry their bytes in assets.ts (e.g. the store SVG).
    if (numeric === 15) return PRODUCT_SVG;
    const session = DESIGN_SESSIONS.find((s) => s.id === numeric);
    if (!session || session.respBody === undefined) return null;
    return typeof session.respBody === "string"
        ? session.respBody
        : JSON.stringify(session.respBody, null, 2);
}
