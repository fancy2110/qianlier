import { createStore } from 'zustand/vanilla';
import type { TrafficRecord, TrafficFilter, ViewMode } from '$lib/types/traffic';

interface TrafficStore {
  records: TrafficRecord[];
  selectedId: string | null;
  filter: TrafficFilter;
  viewMode: ViewMode;
  treeData: { host: string; records: TrafficRecord[] }[];

  loadRecords: () => Promise<void>;
  loadMockData: () => void;
  selectRecord: (id: string | null) => void;
  setFilter: (filter: TrafficFilter) => void;
  setSearch: (query: string) => void;
  setViewMode: (mode: ViewMode) => void;
  clearAll: () => void;
  startListening: () => Promise<void>;
}

// Mock data for development (mirrors design-preview.html)
function createMockRecords(): TrafficRecord[] {
  const records: TrafficRecord[] = [
    { id: '1', type: 'Proxy', method: 'GET', path: '/api/v2/users', host: 'api.example.com', statusCode: 200, tlsEnabled: true, durationMs: 42, responseSize: 4300, title: 'api.example.com', protocol: 'HTTPS', sourceType: 'proxy' },
    { id: '2', type: 'Proxy', method: 'POST', path: '/v2/auth/login', host: 'api.example.com', statusCode: 200, tlsEnabled: true, durationMs: 85, responseSize: 1200, title: 'api.example.com', protocol: 'HTTPS', sourceType: 'proxy' },
    { id: '3', type: 'Proxy', method: 'GET', path: '/styles/main.css', host: 'cdn.example.com', statusCode: 200, tlsEnabled: true, durationMs: 12, responseSize: 8600, title: 'cdn.example.com', protocol: 'HTTPS', sourceType: 'proxy' },
    { id: '4', type: 'Proxy', method: 'GET', path: '/scripts/app.js', host: 'cdn.example.com', statusCode: 200, tlsEnabled: true, durationMs: 23, responseSize: 131072, title: 'cdn.example.com', protocol: 'HTTPS', sourceType: 'proxy' },
    { id: '5', type: 'Proxy', method: 'POST', path: '/v2/orders', host: 'api.example.com', statusCode: 201, tlsEnabled: true, durationMs: 156, responseSize: 2400, title: 'api.example.com', protocol: 'HTTPS', sourceType: 'proxy' },
    { id: '6', type: 'Proxy', method: 'GET', path: '/images/hero.jpg', host: 'cdn.example.com', statusCode: 200, tlsEnabled: true, durationMs: 320, responseSize: 189440, title: 'cdn.example.com', protocol: 'HTTPS', sourceType: 'proxy' },
    { id: '7', type: 'Proxy', method: 'GET', path: '/v2/admin/users', host: 'api.example.com', statusCode: 401, tlsEnabled: true, durationMs: 8, responseSize: 600, title: 'api.example.com', protocol: 'HTTPS', sourceType: 'proxy' },
    { id: '8', type: 'Proxy', method: 'GET', path: '/v2/health', host: 'api.example.com', statusCode: 500, tlsEnabled: false, durationMs: 5000, responseSize: 500, title: 'api.example.com', protocol: 'HTTP', sourceType: 'proxy' },
    { id: '9', type: 'Proxy', method: 'POST', path: '/graphql', host: 'api.example.com', statusCode: 200, tlsEnabled: true, durationMs: 67, responseSize: 3200, title: 'api.example.com', protocol: 'HTTPS', sourceType: 'proxy' },
    { id: '10', type: 'Proxy', method: 'DELETE', path: '/v2/sessions/abc123', host: 'api.example.com', statusCode: 204, tlsEnabled: true, durationMs: 34, responseSize: 0, title: 'api.example.com', protocol: 'HTTPS', sourceType: 'proxy' },
    { id: '11', type: 'Proxy', method: 'PUT', path: '/v2/users/42/profile', host: 'api.example.com', statusCode: 200, tlsEnabled: true, durationMs: 45, responseSize: 1500, title: 'api.example.com', protocol: 'HTTPS', sourceType: 'proxy' },
    { id: '12', type: 'Proxy', method: 'GET', path: '/nonexistent', host: 'legacy.example.com', statusCode: 404, tlsEnabled: false, durationMs: 5, responseSize: 1200, title: 'legacy.example.com', protocol: 'HTTP', sourceType: 'proxy' },
  ];
  return records;
}

function buildTree(records: TrafficRecord[]): { host: string; records: TrafficRecord[] }[] {
  const map = new Map<string, TrafficRecord[]>();
  for (const r of records) {
    const host = r.host || 'unknown';
    if (!map.has(host)) map.set(host, []);
    map.get(host)!.push(r);
  }
  return Array.from(map.entries()).map(([host, records]) => ({ host, records }));
}

export const trafficStore = createStore<TrafficStore>((set, get) => ({
  records: [],
  selectedId: null,
  filter: {},
  viewMode: 'tree',
  treeData: [],

  loadRecords: async () => {
    // In production: invoke('get_traffic_records')
    // For dev: use mock data
    const records = createMockRecords();
    set({ records, treeData: buildTree(records) });
  },

  loadMockData: () => {
    const records = createMockRecords();
    set({ records, treeData: buildTree(records), selectedId: '1' });
  },

  selectRecord: (id) => set({ selectedId: id }),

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

  clearAll: () => set({ records: [], treeData: [], selectedId: null }),

  startListening: async () => {
    // In production: listen to Tauri events
    // For now, load mock data
    get().loadMockData();
  },
}));
