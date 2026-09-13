/**
 * Project the design-baseline sessions into the app's runtime types:
 * `TrafficRecord` list rows (with WebSocket frames and GraphQL tags) and
 * `ProxyTrafficDetail` rich details (headers/bodies/waterfall).
 *
 * Browser preview consumes these so the workbench renders exactly the
 * delivered prototype. Field shapes mirror the backend DTOs in
 * `src/lib/types/traffic.ts`; see the fixture header doc for why this corpus
 * is separate from the replayable `fixtures.rs` scenarios.
 */
import type {
    BodyRecord,
    MetadataRecord,
    ProxyTrafficDetail,
    RequestRecord,
    ResponseRecord,
    TimingRecord,
    TrafficRecord,
    WsFramePayload,
} from "$lib/types/traffic";
import { DESIGN_SESSIONS, type DesignFrame, type DesignSession } from "./sessions";

export function designRecordId(id: number): string {
    return `design-${id}`;
}

const WS_OPCODES: Record<DesignFrame["op"], number> = {
    text: 1,
    binary: 2,
    ping: 9,
    pong: 10,
};

function framePayload(frame: DesignFrame): number[] {
    if (frame.bin) {
        // Deterministic non-UTF8 binary entropy for the hex view.
        return Array.from({ length: frame.len }, (_, i) => (i * 73 + 31) & 0xff);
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
        payload_preview: frame.bin ? `binary · ${frame.len} B` : (frame.payload ?? ""),
        sequence: index + 1,
    }));
}

function isTunnel(session: DesignSession): boolean {
    return !session.source.startsWith("本机");
}

/** Project design sessions to session-list records. */
export function createDesignRecords(): TrafficRecord[] {
    return DESIGN_SESSIONS.map((session) => {
        const tunnel = isTunnel(session);
        const isWs = session.kind === "ws";
        const isGql = session.kind === "graphql";
        const frames = isWs ? toWsFrames(session) : undefined;
        return {
            id: designRecordId(session.id),
            type: "Proxy",
            method: session.method,
            path: session.path,
            url: `https://${session.host}${session.path}`,
            host: session.host,
            statusCode: isWs ? 0 : session.status,
            tlsEnabled: session.tls !== null,
            durationMs: session.ms,
            responseSize: session.size,
            title: session.host,
            protocol: session.proto.replace("HTTP/", "HTTP/"),
            sourceType: tunnel ? "tunnel" : "proxy",
            deviceId: tunnel ? "pixel-8" : undefined,
            deviceName: tunnel ? session.source.replace("设备 · ", "") : undefined,
            graphqlOperation: isGql
                ? `${session.gqlType === "mutation" ? "Mutation" : "Query"}: ${session.gqlName}`
                : undefined,
            ws_frame: frames?.[0],
            ws_frames: frames,
        };
    });
}

/** Id of the default-selected design record. */
export const firstDesignRecordId = designRecordId(1);

// ─── Rich detail projection ────────────────────────────────────────────

function textBody(content: unknown, contentType: string): BodyRecord {
    const text =
        typeof content === "string" ? content : JSON.stringify(content, null, 2);
    return {
        size: new TextEncoder().encode(text).length,
        content: { type: "Text", data: text },
        truncated: false,
        encoding: "utf-8",
    };
}

function headersMap(headers: Record<string, string>): Record<string, string[]> {
    return Object.fromEntries(Object.entries(headers).map(([k, v]) => [k, [v]]));
}

function timingOf(session: DesignSession): TimingRecord {
    const t = session.timing;
    // Fixed baseline epoch; the waterfall reads relative offsets, not wall time.
    const base = 1_789_000_000_000 + session.id * 1000;
    const total = session.ms;
    const dns = t.dns;
    const connect = dns + t.tcp;
    const tlsEnd = session.tls ? connect + t.tls : null;
    return {
        start_time: base,
        dns_end: base + dns,
        connect_end: base + connect,
        tls_end: tlsEnd === null ? null : base + tlsEnd,
        request_time: base + (tlsEnd ?? connect),
        ttfb: t.ttfb,
        response_time: base + total - t.dl,
        end_time: base + total,
        total_duration_ms: total,
    };
}

/** Build the rich detail for a design session id, or null when unknown. */
export function createDesignDetail(
    id: string,
): ProxyTrafficDetail | null {
    const numeric = Number(id.replace("design-", ""));
    const session = DESIGN_SESSIONS.find((s) => s.id === numeric);
    if (!session) return null;

    const tunnel = isTunnel(session);
    const isWs = session.kind === "ws";
    const scheme = session.tls ? "https" : "http";

    const request: RequestRecord = {
        method: session.method,
        uri: `${scheme}://${session.host}${session.path}`,
        scheme,
        host: session.host,
        path: session.path.split("?")[0],
        query: session.path.includes("?") ? session.path.split("?")[1] : null,
        headers: headersMap(session.reqHeaders),
        body:
            session.reqBody !== undefined
                ? textBody(session.reqBody, "application/json")
                : null,
        content_type: session.reqBody !== undefined ? "application/json" : null,
        content_length: session.reqSize || null,
    };

    const responseContentType =
        session.respHeaders["content-type"] ??
        (typeof session.respBody === "string"
            ? "text/plain"
            : "application/json");

    const response: ResponseRecord | null = isWs
        ? null
        : {
              status_code: session.status,
              status_text: session.statusText,
              headers: headersMap(session.respHeaders),
              body:
                  session.respBody !== undefined
                      ? textBody(session.respBody, responseContentType)
                      : null,
              content_type: responseContentType,
              content_length: session.size,
          };

    const metadata: MetadataRecord = {
        source: tunnel ? "tunnel" : "proxy",
        client_addr: "192.168.1.100:54321",
        server_addr: session.server,
        tls_enabled: session.tls !== null,
        tls_version: session.tls,
        cipher_suite: session.cipher,
        http_version: session.proto.replace("HTTP/", "HTTP/"),
        tags: [session.kind, ...(session.spilled ? ["spilled"] : [])],
        notes: null,
        device_id: tunnel ? "pixel-8" : null,
        device_name: tunnel ? session.source.replace("设备 · ", "") : null,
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
