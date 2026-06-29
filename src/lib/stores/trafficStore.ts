import { createStore } from 'zustand/vanilla';
import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type { TrafficRecord, TrafficFilter, ViewMode, TreeHostGroup } from '$lib/types/traffic';
import { bodyRecordText } from '$lib/utils/bodyContent';

// ─── GraphQL detection helpers ───

/** Check if a raw proxy record contains a GraphQL request */
function isGraphQLRequest(raw: any): boolean {
    // Check content-type header
    const ct = raw.request?.content_type || '';
    if (ct.includes('graphql')) return true;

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
        return /\/graphql/i.test(raw.request?.path || '');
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
    const query = parsed.query || '';

    if (opName && opName !== 'null') {
        const type = query.startsWith('mutation') ? 'Mutation'
            : query.startsWith('subscription') ? 'Subscription'
                : 'Query';
        return `${type}: ${opName}`;
    }

    // Try to extract from query string
    const match = query.match(/^(?:query|mutation|subscription)\s+(\w+)/);
    if (match) {
        const type = query.startsWith('mutation') ? 'Mutation'
            : query.startsWith('subscription') ? 'Subscription'
                : 'Query';
        return `${type}: ${match[1]}`;
    }

    // Anonymous query
    const typeMatch = query.match(/^(?:query|mutation|subscription)\b/);
    if (typeMatch) {
        const t = typeMatch[0];
        const type = t === 'mutation' ? 'Mutation'
            : t === 'subscription' ? 'Subscription'
                : 'Query';
        return `${type}: (anonymous)`;
    }

    // Fallback: just mark as GraphQL
    return 'GraphQL';
}

interface TrafficStore {
    records: TrafficRecord[];
    selectedId: string | null;
    /** Two IDs selected for diff comparison */
    diffIds: [string, string] | null;
    filter: TrafficFilter;
    viewMode: ViewMode;
    treeData: TreeHostGroup[];
    unlisten: UnlistenFn | null;
    notes: Record<string, string>;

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
    setNote: (id: string, note: string) => void;
    getNote: (id: string) => string;
    clearAll: () => Promise<void>;
    startListening: () => Promise<void>;
    addRecord: (record: TrafficRecord) => void;
}

// ─── Tree builder ───
function buildTree(records: TrafficRecord[]): TreeHostGroup[] {
    const hostMap = new Map<string, TrafficRecord[]>();
    for (const r of records) {
        const host = r.host || r.title || 'unknown';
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

// ─── Mock data for dev fallback ───
function createMockRecords(): TrafficRecord[] {
    return [
        { id: '1', type: 'Proxy', method: 'GET', path: '/json', host: 'httpbingo.org', statusCode: 200, tlsEnabled: true, durationMs: 54, responseSize: 118, title: 'httpbingo.org', protocol: 'HTTPS', sourceType: 'proxy' },
        { id: '2', type: 'Proxy', method: 'GET', path: '/xml', host: 'httpbingo.org', statusCode: 200, tlsEnabled: true, durationMs: 61, responseSize: 134, title: 'httpbingo.org', protocol: 'HTTPS', sourceType: 'proxy' },
        { id: '3', type: 'Proxy', method: 'GET', path: '/image/png', host: 'httpbingo.org', statusCode: 200, tlsEnabled: true, durationMs: 72, responseSize: 68, title: 'httpbingo.org', protocol: 'HTTPS', sourceType: 'proxy' },
        { id: '4', type: 'Proxy', method: 'GET', path: '/robots.txt', host: 'httpbingo.org', statusCode: 200, tlsEnabled: true, durationMs: 39, responseSize: 31, title: 'httpbingo.org', protocol: 'HTTPS', sourceType: 'proxy' },
        { id: '5', type: 'Proxy', method: 'GET', path: '/bytes/64?seed=42', host: 'httpbingo.org', statusCode: 200, tlsEnabled: true, durationMs: 68, responseSize: 64, title: 'httpbingo.org', protocol: 'HTTPS', sourceType: 'proxy' },
        { id: '6', type: 'Proxy', method: 'GET', path: '/images/hero.jpg', host: 'cdn.example.com', statusCode: 200, tlsEnabled: true, durationMs: 320, responseSize: 189440, title: 'cdn.example.com', protocol: 'HTTPS', sourceType: 'proxy' },
        { id: '7', type: 'Proxy', method: 'GET', path: '/v2/admin/users', host: 'api.example.com', statusCode: 401, tlsEnabled: true, durationMs: 8, responseSize: 600, title: 'api.example.com', protocol: 'HTTPS', sourceType: 'proxy' },
        { id: '8', type: 'Proxy', method: 'GET', path: '/v2/health', host: 'api.example.com', statusCode: 500, tlsEnabled: false, durationMs: 5000, responseSize: 500, title: 'api.example.com', protocol: 'HTTP', sourceType: 'proxy' },
        { id: '9', type: 'Proxy', method: 'POST', path: '/graphql', host: 'api.example.com', statusCode: 200, tlsEnabled: true, durationMs: 67, responseSize: 3200, title: 'api.example.com', protocol: 'HTTPS', sourceType: 'proxy', graphqlOperation: 'Query: getUsers' },
        { id: '10', type: 'Proxy', method: 'DELETE', path: '/v2/sessions/abc123', host: 'api.example.com', statusCode: 204, tlsEnabled: true, durationMs: 34, responseSize: 0, title: 'api.example.com', protocol: 'HTTPS', sourceType: 'proxy' },
        { id: '11', type: 'Proxy', method: 'POST', path: '/graphql', host: 'api.example.com', statusCode: 200, tlsEnabled: true, durationMs: 45, responseSize: 1800, title: 'api.example.com', protocol: 'HTTPS', sourceType: 'proxy', graphqlOperation: 'Mutation: updateUser' },
        { id: '12', type: 'Proxy', method: 'POST', path: '/graphql', host: 'api.example.com', statusCode: 200, tlsEnabled: true, durationMs: 120, responseSize: 5600, title: 'api.example.com', protocol: 'HTTPS', sourceType: 'proxy', graphqlOperation: 'Query: getUsers' },
    ];
}

function mapRecords(raws: any[]): TrafficRecord[] {
    return raws.map((r: any) => {
        if (r.type === 'proxy' || r.type === 'Proxy') {
            const gqlOp = isGraphQLRequest(r) ? extractGraphQLOperation(r) : undefined;
            return {
                id: r.id || r.request?.uri || '',
                type: 'Proxy' as const,
                method: r.request?.method || '',
                path: r.request?.path || '',
                url: r.request?.uri || '',
                host: r.request?.host || r.metadata?.host || '',
                statusCode: r.response?.status_code,
                tlsEnabled: r.metadata?.tls_enabled || false,
                durationMs: r.timing?.total_duration_ms,
                responseSize: r.response?.content_length ?? r.response?.body?.size,
                title: r.request?.host || r.request?.path || '',
                protocol: r.metadata?.tls_enabled ? 'HTTPS' : 'HTTP',
                sourceType: 'proxy',
                graphqlOperation: gqlOp,
                ws_frame: r.ws_frame ?? undefined,
            };
        }
        // Pcap / Vpn raw records
        const raw = r.raw || r;
        return {
            id: r.id || `raw_${raw.timestamp || Date.now()}`,
            type: (r.type === 'vpn' || r.type === 'Vpn') ? 'Vpn' : 'Pcap' as const,
            title: raw.destination || raw.protocol || 'Unknown',
            protocol: raw.protocol || '',
            sourceType: (r.type === 'vpn' || r.type === 'Vpn') ? 'vpn' : 'pcap',
        };
    });
}

export const trafficStore = createStore<TrafficStore>((set, get) => ({
    records: createMockRecords(),
    selectedId: '1',
    diffIds: null,
    filter: {},
    viewMode: 'tree',
    treeData: buildTree(createMockRecords()),
    unlisten: null,
    notes: {},

    loadRecords: async () => {
        if (!isTauri()) {
            get().loadMockData();
            return;
        }
        try {
            const raws: any[] = await invoke('get_traffic_records');
            const records = mapRecords(raws);
            set((state) => ({
                records,
                treeData: buildTree(records),
                selectedId: records.some((record) => record.id === state.selectedId)
                    ? state.selectedId
                    : records[0]?.id ?? null,
            }));
        } catch (e) {
            console.warn('Failed to load records from backend, using mock data:', e);
            const records = createMockRecords();
            set({ records, treeData: buildTree(records) });
        }
    },

    loadMockData: () => {
        const records = createMockRecords();
        set({ records, treeData: buildTree(records), selectedId: '1' });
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
        const patch: { diffIds: null; selectedId?: string | null } = { diffIds: null };
        if (selectId !== undefined) {
            patch.selectedId = selectId;
        }
        set(patch);
    },

    setFilter: (filter) => {
        set({ filter });
        const { records } = get();
        let filtered = records;
        if (filter.statusFilter) {
            const family = Math.floor(filter.statusFilter / 100);
            filtered = filtered.filter(r => r.statusCode && Math.floor(r.statusCode / 100) === family);
        }
        if (filter.tlsFilter) {
            filtered = filtered.filter(r => r.tlsEnabled);
        }
        if (filter.search) {
            const q = filter.search.toLowerCase();
            filtered = filtered.filter(r => {
                const method = (r.method || '').toLowerCase();
                const path = (r.path || '').toLowerCase();
                const host = (r.host || '').toLowerCase();
                const status = r.statusCode?.toString() || '';
                return method.includes(q) || path.includes(q) || host.includes(q) || status.includes(q);
            });
        }
        set({ treeData: buildTree(filtered) });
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

    setNote: (id, note) => set((s) => ({ notes: { ...s.notes, [id]: note } })),
    getNote: (id) => get().notes[id] || '',

    clearAll: async () => {
        set({ records: [], treeData: [], selectedId: null, diffIds: null });
        try {
            await invoke('clear_traffic');
        } catch (e) {
            console.warn('Failed to clear traffic on backend:', e);
        }
    },

    addRecord: (record) => {
        const { records } = get();
        const updated = [record, ...records];
        set({ records: updated, treeData: buildTree(updated) });
    },

    startListening: async () => {
        if (!isTauri()) {
            get().loadMockData();
            return;
        }
        // Clean up existing listener
        const { unlisten: prev } = get();
        if (prev) prev();

        const ul = await listen<any>('traffic-record', (event) => {
            const raw = event.payload;
            const mapped = mapRecords([raw]);
            if (mapped.length > 0) {
                get().addRecord(mapped[0]);
            }
        });

        set({ unlisten: ul });

        // Load existing records from backend
        get().loadRecords();
    },
}));
