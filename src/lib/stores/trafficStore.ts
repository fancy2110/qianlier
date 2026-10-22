import { createStore } from "zustand/vanilla";
import { invoke, isTauri } from "$lib/utils/ipc";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  TrafficRecord,
  TrafficFilter,
  ViewMode,
  TreeHostGroup,
} from "$lib/types/traffic";
import { bodyRecordText } from "$lib/utils/bodyContent";

/**
 * Frontend list window. The backend `TrafficStore` is the authoritative
 * byte-bounded source and projects body-less summaries; this cap only keeps a
 * runaway/imported list from growing the JS heap without limit. Keep in sync
 * with `MAX_RECORDS` in src-tauri/src/model/traffic.rs.
 */
const MAX_FRONTEND_RECORDS = 5000;
import {
  createDesignRecords,
  firstDesignRecordId,
  registerDesignReplay,
} from "$lib/fixtures/design/records";
import { startupMark, startupNow } from "$lib/utils/startupPerf";

// ─── GraphQL detection helpers ───

/** Check if a raw proxy record contains a GraphQL request */
function isGraphQLRequest(raw: any): boolean {
  // Check content-type header
  const ct = raw.request?.content_type || "";
  if (ct.includes("graphql")) return true;

  // Check if the body looks like a GraphQL JSON payload
  const body = raw.request?.body;
  if (!body) return false;

  const content = bodyRecordText(body);
  if (!content) return false;

  // Quick check: does it look like a JSON body with query/operationName?
  try {
    const parsed = JSON.parse(content);
    return !!(parsed.query || parsed.operationName);
  } catch {
    // Check for common GraphQL path patterns as fallback
    return /\/graphql/i.test(raw.request?.path || "");
  }
}

/** Extract a display-friendly operation name like "Query: getUsers" */
function extractGraphQLOperation(raw: any): string | undefined {
  const body = raw.request?.body;
  if (!body) return undefined;

  const content = bodyRecordText(body);
  if (!content) return undefined;

  let parsed: any;
  try {
    parsed = JSON.parse(content);
  } catch {
    return undefined;
  }

  const opName = parsed.operationName;
  const query = parsed.query || "";

  if (opName && opName !== "null") {
    const type = query.startsWith("mutation")
      ? "Mutation"
      : query.startsWith("subscription")
        ? "Subscription"
        : "Query";
    return `${type}: ${opName}`;
  }

  // Try to extract from query string
  const match = query.match(/^(?:query|mutation|subscription)\s+(\w+)/);
  if (match) {
    const type = query.startsWith("mutation")
      ? "Mutation"
      : query.startsWith("subscription")
        ? "Subscription"
        : "Query";
    return `${type}: ${match[1]}`;
  }

  // Anonymous query
  const typeMatch = query.match(/^(?:query|mutation|subscription)\b/);
  if (typeMatch) {
    const t = typeMatch[0];
    const type =
      t === "mutation"
        ? "Mutation"
        : t === "subscription"
          ? "Subscription"
          : "Query";
    return `${type}: (anonymous)`;
  }

  // Fallback: just mark as GraphQL
  return "GraphQL";
}

interface TrafficStore {
  records: TrafficRecord[];
  filteredRecords: TrafficRecord[];
  selectedId: string | null;
  filter: TrafficFilter;
  viewMode: ViewMode;
  treeData: TreeHostGroup[];
  unlisten: UnlistenFn | null;
  /** True after the first session-list load settles (backend or preview). */
  recordsLoaded: boolean;
  /** Last backend load failure; never replaced with fabricated traffic. */
  loadError: string | null;

  loadRecords: () => Promise<void>;
  loadMockData: () => void;
  selectRecord: (id: string | null) => void;
  /** Preview-only: append a replay child to the origin thread and select it. */
  previewReplay: (sourceId: string, edited?: PreviewReplayEdits) => string | null;
  setFilter: (filter: TrafficFilter) => void;
  setSearch: (query: string | undefined) => void;
  setAppFilter: (appId: string | undefined) => void;
  setViewMode: (mode: ViewMode) => void;
  updateNote: (id: string, note: string) => Promise<void>;
  clearAll: () => Promise<void>;
  exportHar: (ids?: string[]) => Promise<number>;
  importHar: (content: string) => Promise<number>;
  startListening: () => Promise<void>;
  addRecord: (record: TrafficRecord) => void;
}

export interface PreviewReplayEdits {
  method?: string;
  url?: string;
  headers?: Record<string, unknown>;
  body?: unknown;
}

// ─── Tree builder ───
export function buildTree(records: TrafficRecord[]): TreeHostGroup[] {
  const hostMap = new Map<string, TrafficRecord[]>();
  for (const r of records) {
    const host = (r.host || r.title || "unknown").toLowerCase();
    if (!hostMap.has(host)) hostMap.set(host, []);
    hostMap.get(host)!.push(r);
  }
  return Array.from(hostMap.entries()).map(([host, recs]) => {
    const opMap = new Map<string, TrafficRecord[]>();
    for (const r of recs) {
      if (r.graphqlOperation) {
        if (!opMap.has(r.graphqlOperation)) opMap.set(r.graphqlOperation, []);
        opMap.get(r.graphqlOperation)!.push(r);
      }
    }
    const opGroups = Array.from(opMap.entries()).map(([name, opRecs]) => ({
      name,
      records: opRecs,
    }));
    // Every record renders as a row under its host; GraphQL rows additionally
    // carry an op badge. opGroups stays available for operation grouping, but
    // excluding GraphQL records from `records` previously hid them in the tree.
    return { host, opGroups, records: recs };
  });
}

// ─── Pattern matching utilities matching the Rust backend ───
export function patternMatches(pattern: string, url: string): boolean {
  if (pattern.length === 0) {
    return true;
  }

  // Check for exact regex match (starts with ^ and ends with $)
  if (pattern.startsWith('^') && pattern.endsWith('$')) {
    try {
      const re = new RegExp(pattern);
      return re.test(url);
    } catch {
      // Fallback to literal matching if regex is invalid
      return url === pattern.slice(1, -1);
    }
  }

  // Check for wildcard patterns
  if (pattern.startsWith('*') && pattern.endsWith('*')) {
    const middle = pattern.slice(1, -1);
    return url.includes(middle);
  }

  if (pattern.startsWith('*')) {
    const suffix = pattern.slice(1);
    return url.endsWith(suffix);
  }

  if (pattern.endsWith('*')) {
    const prefix = pattern.slice(0, -1);
    return url.startsWith(prefix);
  }

  // Default: substring contains (backward compatible)
  return url.includes(pattern);
}

export function filterRecords(
  records: TrafficRecord[],
  filter: TrafficFilter,
): TrafficRecord[] {
  const query = filter.search?.toLowerCase();
    const matched = records.filter((record) => {
    if (record.replay) return false;
    if (filter.statusFilter) {
      const family = Math.floor(filter.statusFilter / 100);
      if (!record.statusCode || Math.floor(record.statusCode / 100) !== family)
        return false;
    }
    if (filter.tlsFilter && !record.tlsEnabled) return false;
    if (filter.appFilter && record.appId !== filter.appFilter) return false;
    if (query) {
      const fields = [
        record.method,
        record.path,
        record.host,
        record.statusCode?.toString(),
      ];
      if (!fields.some((value) => value && patternMatches(query, value.toLowerCase())))
        return false;
    }
    return true;
  });
    // Design corpus mirrors the prototype `filtered()` ordering (newest
    // capture time first). Live records are prepended on arrival, so only
    // the time-labelled preview corpus is sorted here (stable sort keeps
    // equal-timestamp insertion order).
    if (
      !isTauri() &&
      matched.length > 1 &&
      matched.every((r) => r.time !== undefined)
    ) {
      return matched.sort((a, b) => (b.time ?? "").localeCompare(a.time ?? ""));
    }
    return matched;
}

export function mapRecords(raws: any[]): TrafficRecord[] {
  return raws.map((r: any) => {
    if ((r.type === "proxy" || r.type === "Proxy") && !r.request) {
      return {
        id: r.id || "",
        type: "Proxy" as const,
        method: r.method || "",
        path: r.path || "",
        query: r.query || "",
        url: r.url || "",
        host: r.host || "",
        statusCode: r.statusCode,
        tlsEnabled: r.tlsEnabled || false,
        durationMs: r.durationMs,
        responseSize: r.responseSize,
        title: r.title || r.host || r.path || "",
        protocol: r.protocol || (r.tlsEnabled ? "HTTPS" : "HTTP"),
        sourceType: r.sourceType || "proxy",
        appId: r.appId ?? r.app_id ?? undefined,
        appLabel: r.appLabel ?? r.app_label ?? undefined,
        deviceId: r.deviceId ?? undefined,
        deviceName: r.deviceName ?? undefined,
        tunnelType: r.tunnelType ?? undefined,
        inspectionMode: r.inspectionMode ?? undefined,
        graphqlOperation: r.graphqlOperation ?? undefined,
        ws_frame: r.wsFrame ?? r.ws_frame ?? undefined,
        requestSize: r.request_size ?? r.requestSize ?? undefined,
        time: r.time ?? undefined,
        statusText: r.status_text ?? undefined,
        replay: (r.replayOf ?? r.replay_of)
          ? { originId: r.replayOf ?? r.replay_of, seq: 0, deltaMs: 0 }
          : undefined,
      };
    }
    if (r.type === "proxy" || r.type === "Proxy") {
      const gqlOp = isGraphQLRequest(r)
        ? extractGraphQLOperation(r)
        : undefined;
      const source = r.metadata?.source;
      const sourceType = source === "tunnel" || r.metadata?.device_id
        ? "tunnel"
        : "proxy";
      const replayOf: string | undefined =
        r.replayOf ?? r.replay_of ?? r.metadata?.replay_of ?? undefined;
      return {
        id: r.id || r.request?.uri || "",
        type: "Proxy" as const,
        method: r.request?.method || "",
        path: r.request?.path || "",
        query: r.request?.query || "",
        url: r.request?.uri || "",
        host: r.request?.host || r.metadata?.host || "",
        statusCode: r.response?.status_code,
        tlsEnabled: r.metadata?.tls_enabled || false,
        durationMs: r.timing?.total_duration_ms,
        responseSize: r.response?.content_length ?? r.response?.body?.size,
        title: r.request?.host || r.request?.path || "",
        protocol: r.metadata?.tls_enabled ? "HTTPS" : "HTTP",
        sourceType,
        appId: r.app_id ?? undefined,
        appLabel: r.app_label ?? undefined,
        deviceId: r.metadata?.device_id ?? undefined,
        deviceName: r.metadata?.device_name ?? undefined,
        tunnelType: r.metadata?.tunnel_type ?? undefined,
        inspectionMode: r.metadata?.inspection_mode ?? undefined,
        graphqlOperation: gqlOp,
        ws_frame: r.ws_frame ?? undefined,
        ws_frames: r.ws_frames?.length ? r.ws_frames : undefined,
        statusText: r.status_text ?? r.response?.status_text,
        requestSize: r.request?.content_length,
        time: r.time,
        replay: replayOf
          ? { originId: replayOf, seq: 0, deltaMs: 0 }
          : undefined,
      };
    }
    // Capture / Vpn raw records
    const raw = r.raw || r;
    return {
      id: r.id || `raw_${raw.timestamp || Date.now()}`,
      type: r.type === "vpn" || r.type === "Vpn" ? "Vpn" : ("Capture" as const),
      title: raw.destination || raw.protocol || "Unknown",
      protocol: raw.protocol || "",
      sourceType: r.type === "vpn" || r.type === "Vpn" ? "vpn" : "capture",
      raw,
    };
  });
}

// The design corpus is browser-preview only. A Tauri build starts empty and
// fills from `get_traffic_records`, so no fake session is ever rendered as if
// it had been captured.
const initialRecords = isTauri() ? [] : createDesignRecords();
const initialSelectedId = isTauri() ? null : firstDesignRecordId;

// ─── Originating-application aggregation ───────────────────────────────

/**
 * Aggregate distinct originating applications from records (newest first in
 * `records`); first occurrence wins for the display label. Records without
 * app attribution (capture rows, unresolved connections) are excluded.
 */
export function collectAppOptions(
  records: TrafficRecord[],
): import("$lib/types/traffic").TrafficAppOption[] {
  const apps = new Map<string, import("$lib/types/traffic").TrafficAppOption>();
  for (const record of records) {
    if (!record.appId) continue;
    const existing = apps.get(record.appId);
    if (existing) {
      existing.count += 1;
    } else {
      apps.set(record.appId, {
        appId: record.appId,
        appLabel: record.appLabel || record.appId,
        count: 1,
      });
    }
  }
  return [...apps.values()].sort((a, b) => b.count - a.count);
}

// ─── Live replay thread aggregation ────────────────────────────────────
// Backend replay records are flat rows carrying `replay.originId` (the
// design corpus is already nested and never passes through here). Group
// them under their origin, oldest child first, mirroring the prototype's
// REPLIES threads. Children whose origin left the retention window stay
// visible as ordinary rows instead of being filtered out as orphans.
export function nestReplayThreads(records: TrafficRecord[]): TrafficRecord[] {
  // Backend replay rows arrive as flat rows carrying `replay.originId`;
  // attach each to its origin's `replies` thread. Like the design corpus,
  // children stay present at the top level (with their `replay` marker, so
  // filterRecords hides them from flat lists/tree while detail lookup by id
  // still resolves them) and render via each parent's `replies`. The pass is
  // idempotent across reloads and live "traffic-record" events.
  const originIds = new Set(
    records.filter((record) => !record.replay).map((record) => record.id),
  );
  const newcomersByOrigin = new Map<string, TrafficRecord[]>();
  for (const record of records) {
    const originId = record.replay?.originId;
    if (!originId || !originIds.has(originId)) continue;
    const parent = records.find((item) => item.id === originId);
    if (parent?.replies?.some((kid) => kid.id === record.id)) continue;
    const list = newcomersByOrigin.get(originId) ?? [];
    list.push(record);
    newcomersByOrigin.set(originId, list);
  }
  if (newcomersByOrigin.size === 0) {
    // Still normalize orphaned children (origin aged out) so they stay
    // visible as standalone rows.
    return records.map((record) => {
      if (record.replay && !originIds.has(record.replay.originId)) {
        const { replay, ...standalone } = record;
        void replay;
        return standalone;
      }
      return record;
    });
  }

  return records.map((record) => {
    if (record.replay && !originIds.has(record.replay.originId)) {
      const { replay, ...standalone } = record;
      void replay;
      return standalone;
    }
    const newcomers = newcomersByOrigin.get(record.id);
    if (!newcomers?.length) return record;
    // Flat rows are newest-first; reverse so seqs stay chronological after
    // the already ordered seeded children.
    const baseMs = record.durationMs ?? 0;
    const replies = [...(record.replies ?? []), ...newcomers.reverse()].map(
      (child, index) => ({
        ...child,
        replies: undefined,
        replay: {
          originId: record.id,
          seq: index + 1,
          deltaMs: (child.durationMs ?? baseMs) - baseMs,
        },
      }),
    );
    return { ...record, replies };
  });
}

export const trafficStore = createStore<TrafficStore>((set, get) => ({
  records: initialRecords,
  filteredRecords: initialRecords,
  selectedId: initialSelectedId,
  filter: {},
  viewMode: "list",
  treeData: buildTree(initialRecords),
  unlisten: null,
  recordsLoaded: false,
  loadError: null,

  loadRecords: async () => {
    const loadStart = startupNow();
    if (!isTauri()) {
      get().loadMockData();
      startupMark("traffic_load_records_mock_complete", loadStart);
      set({ recordsLoaded: true });
      return;
    }
    try {
      startupMark("traffic_load_records_invoke_start", loadStart);
      const invokeStart = startupNow();
      const raws: any[] = await invoke("get_traffic_records");
      startupMark(
        "traffic_load_records_invoke_complete",
        invokeStart,
        `records=${raws.length}`,
      );
      const mapStart = startupNow();
      const records = nestReplayThreads(mapRecords(raws)).slice(
        0,
        MAX_FRONTEND_RECORDS,
      );
      startupMark(
        "traffic_load_records_map_complete",
        mapStart,
        `records=${records.length}`,
      );
      const deriveStart = startupNow();
      const filteredRecords = filterRecords(records, get().filter);
      const treeData = buildTree(filteredRecords);
      startupMark(
        "traffic_load_records_derive_complete",
        deriveStart,
        `filtered=${filteredRecords.length} hosts=${treeData.length}`,
      );
      const setStart = startupNow();
      set((state) => ({
        records,
        filteredRecords,
        treeData,
        selectedId: records.some((record) => record.id === state.selectedId)
          ? state.selectedId
          : (records.find((record) => !record.replay)?.id ?? null),
      }));
      startupMark("traffic_load_records_state_set", setStart);
      startupMark(
        "traffic_load_records_complete",
        loadStart,
        `records=${records.length}`,
      );
      set({ recordsLoaded: true, loadError: null });
    } catch (error) {
      // Never substitute fixture traffic for a failed backend read: a traffic
      // inspector showing invented sessions is worse than an empty list.
      const message = error instanceof Error ? error.message : String(error);
      console.error("Failed to load records from backend:", error);
      set({
        records: [],
        filteredRecords: [],
        treeData: [],
        selectedId: null,
        recordsLoaded: true,
        loadError: message,
      });
      startupMark("traffic_load_records_failed", loadStart, message);
    }
  },

  loadMockData: () => {
    const records = createDesignRecords();
    const filteredRecords = filterRecords(records, get().filter);
    set({
      records,
      filteredRecords,
      treeData: buildTree(filteredRecords),
      selectedId: firstDesignRecordId,
    });
  },

  selectRecord: (id) => set({ selectedId: id }),

  previewReplay: (sourceId, edited) => {
    if (isTauri()) return null;
    const records = get().records;
    const source = records.find((r) => r.id === sourceId);
    if (!source) return null;
    const originId = source.replay?.originId ?? source.id;
    const origin = records.find((r) => r.id === originId);
    if (!origin) return null;
    const siblings = origin.replies ?? [];
    const seq = (siblings.length ? Math.max(...siblings.map((k) => k.replay?.seq ?? 0)) : 0) + 1;
    // Prototype replay ids: 200 + origin*10 + seq, but stay in the design
    // namespace so the detail router keeps resolving them.
    const childId = `design-${200 + Number(originId.replace("design-", "")) * 10 + seq}`;
    const baseMs = origin.durationMs ?? 120;
    const ms = Math.max(40, Math.round(baseMs * (0.6 + Math.random() * 0.9)));
    const now = new Date();
    const pad = (n: number) => String(n).padStart(2, "0");
    const time = `${pad(now.getHours())}:${pad(now.getMinutes())}:${pad(now.getSeconds())}`;
    // Mirror the prototype: replaying a WebSocket upgrade as plain HTTP
    // uses GET (the backend does the same for the pseudo-method "WS").
    const rawMethod = edited?.method?.trim() || origin.method;
    const method = rawMethod === "WS" ? "GET" : rawMethod;
    const child: TrafficRecord = {
      ...origin,
      id: childId,
      method,
      statusCode: 200,
      statusText: "OK",
      durationMs: ms,
      time,
      replies: undefined,
      replay: { originId, seq, deltaMs: ms - (origin.durationMs ?? 0) },
    };
    const updatedParents = records.map((r) =>
      r.id === originId ? { ...r, replies: [...(r.replies ?? []), child] } : r,
    );
    if (!records.some((r) => r.id === childId)) updatedParents.push(child);
    registerDesignReplay(childId, {
      status: 200,
      statusText: "OK",
      ms,
      size: origin.responseSize ?? 0,
      timing: {
        dns: 0,
        tcp: 0,
        tls: 0,
        ttfb: 96 + Math.round(Math.random() * 80),
        dl: 30 + Math.round(Math.random() * 40),
      },
      method,
      originId: Number(originId.replace("design-", "")),
      ...(edited?.headers && typeof edited.headers === "object"
        ? {
            reqHeaders: Object.fromEntries(
              Object.entries(
                edited.headers as Record<string, string[] | string>,
              ).map(([key, value]) => [
                key,
                Array.isArray(value) ? value.join(", ") : String(value),
              ]),
            ),
          }
        : {}),
      ...(edited?.body !== undefined ? { reqBody: edited.body } : {}),
    });
    const filteredRecords = filterRecords(updatedParents, get().filter);
    set({
      records: updatedParents,
      filteredRecords,
      treeData: buildTree(filteredRecords),
      selectedId: childId,
    });
    return childId;
  },

  setFilter: (filter) => {
    const { records } = get();
    const filteredRecords = filterRecords(records, filter);
    set({ filter, filteredRecords, treeData: buildTree(filteredRecords) });
  },

  setSearch: (query) => {
    const filter = get().filter;
    if (query) {
      set({ filter: { ...filter, search: query } });
    } else {
      const { search, ...rest } = filter;
      set({ filter: rest });
    }
    get().setFilter(get().filter);
  },

  setAppFilter: (appId) => {
    const filter = get().filter;
    if (appId) {
      set({ filter: { ...filter, appFilter: appId } });
    } else {
      const { appFilter, ...rest } = filter;
      set({ filter: rest });
    }
    get().setFilter(get().filter);
  },

  setViewMode: (mode) => set({ viewMode: mode }),

  updateNote: async (id, note) => {
    if (!isTauri()) return;
    await invoke("update_traffic_notes", { id, notes: note });
  },

  clearAll: async () => {
    set({
      records: [],
      filteredRecords: [],
      treeData: [],
      selectedId: null,
    });
    try {
      await invoke("clear_traffic");
    } catch (e) {
      console.warn("Failed to clear traffic on backend:", e);
    }
  },

  exportHar: async (ids?: string[]) => {
    if (!isTauri()) return 0;
    const har: string = await invoke("export_traffic_har", {
      ids: ids && ids.length > 0 ? ids : null,
    });
    const blobUrl = URL.createObjectURL(
      new Blob([har], { type: "application/json" }),
    );
    const link = document.createElement("a");
    link.href = blobUrl;
    link.download = `qianlier-${new Date().toISOString().slice(0, 19).replace(/[:T]/g, "-")}.har`;
    link.click();
    URL.revokeObjectURL(blobUrl);
    try {
      return (JSON.parse(har)?.log?.entries?.length as number) ?? 0;
    } catch {
      return 0;
    }
  },

  importHar: async (content: string) => {
    if (!isTauri()) return 0;
    const count: number = await invoke("import_traffic_har", { content });
    const raws: any[] = await invoke("get_traffic_records");
    const records = nestReplayThreads(mapRecords(raws));
    const { filter } = get();
    set({
      records,
      filteredRecords: filterRecords(records, filter),
      treeData: buildTree(filterRecords(records, filter)),
    });
    return count;
  },

  addRecord: (record) => {
    const { records, filter } = get();
    const withoutDuplicate = records.filter((item) => item.id !== record.id);
    const updated = nestReplayThreads([record, ...withoutDuplicate]);
    const bounded = updated.slice(0, MAX_FRONTEND_RECORDS);
    const filteredRecords = filterRecords(bounded, filter);
    set({
      records: bounded,
      filteredRecords,
      treeData: buildTree(filteredRecords),
    });
  },

  startListening: async () => {
    const start = startupNow();
    if (!isTauri()) {
      get().loadMockData();
      startupMark("traffic_start_listening_mock_complete", start);
      return;
    }
    // Clean up existing listener
    const { unlisten: prev } = get();
    if (prev) prev();

    const listenStart = startupNow();
    const ul = await listen<any>("traffic-record", (event) => {
      const raw = event.payload;
      const mapped = mapRecords([raw]);
      if (mapped.length > 0) {
        get().addRecord(mapped[0]);
      }
    });
    startupMark("traffic_event_listener_ready", listenStart);

    set({ unlisten: ul });

    // Load existing records from backend
    startupMark("traffic_start_listening_complete", start);
    void get().loadRecords();
  },
}));
