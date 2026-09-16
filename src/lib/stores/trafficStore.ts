import { createStore } from "zustand/vanilla";
import { invoke, isTauri } from "@tauri-apps/api/core";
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
  createFixtureRecords,
  firstFixtureRecordId,
} from "$lib/fixtures/scenarios";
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
  /** Two IDs selected for diff comparison */
  diffIds: [string, string] | null;
  filter: TrafficFilter;
  viewMode: ViewMode;
  treeData: TreeHostGroup[];
  unlisten: UnlistenFn | null;
  /** True after the first session-list load settles (backend or fallback). */
  recordsLoaded: boolean;

  loadRecords: () => Promise<void>;
  loadMockData: () => void;
  selectRecord: (id: string | null) => void;
  /** Toggle a second record for diff comparison. Pass null to clear. */
  toggleDiffSelect: (id: string) => void;
  /** Clear diffIds and optionally select a record. */
  clearDiffSelect: (selectId?: string | null) => void;
  setFilter: (filter: TrafficFilter) => void;
  setSearch: (query: string | undefined) => void;
  setViewMode: (mode: ViewMode) => void;
  updateNote: (id: string, note: string) => Promise<void>;
  clearAll: () => Promise<void>;
  exportHar: (ids?: string[]) => Promise<number>;
  importHar: (content: string) => Promise<number>;
  startListening: () => Promise<void>;
  addRecord: (record: TrafficRecord) => void;
}

// ─── Tree builder ───
export function buildTree(records: TrafficRecord[]): TreeHostGroup[] {
  const hostMap = new Map<string, TrafficRecord[]>();
  for (const r of records) {
    const host = r.host || r.title || "unknown";
    if (!hostMap.has(host)) hostMap.set(host, []);
    hostMap.get(host)!.push(r);
  }
  return Array.from(hostMap.entries()).map(([host, recs]) => {
    const opMap = new Map<string, TrafficRecord[]>();
    const direct: TrafficRecord[] = [];
    for (const r of recs) {
      if (r.graphqlOperation) {
        if (!opMap.has(r.graphqlOperation)) opMap.set(r.graphqlOperation, []);
        opMap.get(r.graphqlOperation)!.push(r);
      } else {
        direct.push(r);
      }
    }
    const opGroups = Array.from(opMap.entries()).map(([name, opRecs]) => ({
      name,
      records: opRecs,
    }));
    return { host, opGroups, records: direct };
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
  return records.filter((record) => {
    if (filter.statusFilter) {
      const family = Math.floor(filter.statusFilter / 100);
      if (!record.statusCode || Math.floor(record.statusCode / 100) !== family)
        return false;
    }
    if (filter.tlsFilter && !record.tlsEnabled) return false;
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
}

function mapRecords(raws: any[]): TrafficRecord[] {
  return raws.map((r: any) => {
    if ((r.type === "proxy" || r.type === "Proxy") && !r.request) {
      return {
        id: r.id || "",
        type: "Proxy" as const,
        method: r.method || "",
        path: r.path || "",
        url: r.url || "",
        host: r.host || "",
        statusCode: r.statusCode,
        tlsEnabled: r.tlsEnabled || false,
        durationMs: r.durationMs,
        responseSize: r.responseSize,
        title: r.title || r.host || r.path || "",
        protocol: r.protocol || (r.tlsEnabled ? "HTTPS" : "HTTP"),
        sourceType: r.sourceType || "proxy",
        deviceId: r.deviceId ?? undefined,
        deviceName: r.deviceName ?? undefined,
        tunnelType: r.tunnelType ?? undefined,
        inspectionMode: r.inspectionMode ?? undefined,
        graphqlOperation: r.graphqlOperation ?? undefined,
        ws_frame: r.wsFrame ?? r.ws_frame ?? undefined,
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
      return {
        id: r.id || r.request?.uri || "",
        type: "Proxy" as const,
        method: r.request?.method || "",
        path: r.request?.path || "",
        url: r.request?.uri || "",
        host: r.request?.host || r.metadata?.host || "",
        statusCode: r.response?.status_code,
        tlsEnabled: r.metadata?.tls_enabled || false,
        durationMs: r.timing?.total_duration_ms,
        responseSize: r.response?.content_length ?? r.response?.body?.size,
        title: r.request?.host || r.request?.path || "",
        protocol: r.metadata?.tls_enabled ? "HTTPS" : "HTTP",
        sourceType,
        deviceId: r.metadata?.device_id ?? undefined,
        deviceName: r.metadata?.device_name ?? undefined,
        tunnelType: r.metadata?.tunnel_type ?? undefined,
        inspectionMode: r.metadata?.inspection_mode ?? undefined,
        graphqlOperation: gqlOp,
        ws_frame: r.ws_frame ?? undefined,
      };
    }
    // Pcap / Vpn raw records
    const raw = r.raw || r;
    return {
      id: r.id || `raw_${raw.timestamp || Date.now()}`,
      type: r.type === "vpn" || r.type === "Vpn" ? "Vpn" : ("Pcap" as const),
      title: raw.destination || raw.protocol || "Unknown",
      protocol: raw.protocol || "",
      sourceType: r.type === "vpn" || r.type === "Vpn" ? "vpn" : "pcap",
      raw,
    };
  });
}

const initialRecords = createFixtureRecords();

export const trafficStore = createStore<TrafficStore>((set, get) => ({
  records: initialRecords,
  filteredRecords: initialRecords,
  selectedId: firstFixtureRecordId,
  diffIds: null,
  filter: {},
  viewMode: "tree",
  treeData: buildTree(initialRecords),
  unlisten: null,
  recordsLoaded: false,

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
      const records = mapRecords(raws).slice(0, MAX_FRONTEND_RECORDS);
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
          : (records[0]?.id ?? null),
      }));
      startupMark("traffic_load_records_state_set", setStart);
      startupMark(
        "traffic_load_records_complete",
        loadStart,
        `records=${records.length}`,
      );
      set({ recordsLoaded: true });
    } catch (e) {
      console.warn("Failed to load records from backend, using mock data:", e);
      const records = createFixtureRecords();
      const filteredRecords = filterRecords(records, get().filter);
      set({
        records,
        filteredRecords,
        treeData: buildTree(filteredRecords),
        recordsLoaded: true,
      });
      startupMark("traffic_load_records_fallback_complete", loadStart);
    }
  },

  loadMockData: () => {
    const records = createFixtureRecords();
    const filteredRecords = filterRecords(records, get().filter);
    set({
      records,
      filteredRecords,
      treeData: buildTree(filteredRecords),
      selectedId: firstFixtureRecordId,
    });
  },

  selectRecord: (id) => set({ selectedId: id }),

  toggleDiffSelect: (id) => {
    const { diffIds, selectedId } = get();
    if (!diffIds) {
      // Start diff mode: use current selection as first, clicked as second
      const first = selectedId;
      if (!first || first === id) return; // need two different records
      set({ diffIds: [first, id] });
    } else {
      // Already in diff mode: clicking one of the two clears diff
      if (diffIds[0] === id || diffIds[1] === id) {
        set({ diffIds: null });
      } else {
        // Replace the second
        set({ diffIds: [diffIds[0], id] });
      }
    }
  },

  clearDiffSelect: (selectId) => {
    const patch: { diffIds: null; selectedId?: string | null } = {
      diffIds: null,
    };
    if (selectId !== undefined) {
      patch.selectedId = selectId;
    }
    set(patch);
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
      diffIds: null,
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
    const records = mapRecords(raws);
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
    const updated = [record, ...records];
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
