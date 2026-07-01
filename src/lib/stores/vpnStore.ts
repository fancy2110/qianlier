import { createStore } from 'zustand/vanilla';
import { invoke, isTauri } from '@tauri-apps/api/core';

export interface VpnMetrics {
  upload_speed: number;
  download_speed: number;
  active_connections: number;
  total_data: number;
}

export interface VpnInterface {
  name: string;
  protocol: string;
  status: string;
  endpoint: string;
  encryption: string;
  handshake: string;
  transfer: string;
  warning: string | null;
}

export interface VpnConnection {
  source: string;
  destination: string;
  protocol: string;
  transferred: string;
  tunnel: string;
}

export interface DnsEntry {
  domain: string;
  resolved: string;
  via: string;
  leaked: boolean;
}

export interface VpnStatus {
  interfaces: VpnInterface[];
  connections: VpnConnection[];
  dns: DnsEntry[];
  metrics: VpnMetrics;
}

interface VpnStore {
  status: VpnStatus | null;
  loading: boolean;
  error: string | null;
  refreshInterval: ReturnType<typeof setInterval> | null;

  refresh: () => Promise<void>;
  startPolling: () => void;
  stopPolling: () => void;
}

const EMPTY_VPN_STATUS: VpnStatus = {
  interfaces: [],
  connections: [],
  dns: [],
  metrics: {
    upload_speed: 0,
    download_speed: 0,
    active_connections: 0,
    total_data: 0,
  },
};

export const vpnStore = createStore<VpnStore>((set, get) => ({
  status: null,
  loading: false,
  error: null,
  refreshInterval: null,

  refresh: async () => {
    if (!isTauri()) {
      set({ status: EMPTY_VPN_STATUS, loading: false, error: null });
      return;
    }
    try {
      set({ loading: true, error: null });
      const status = await invoke<VpnStatus>('get_vpn_status');
      set({ status, loading: false });
    } catch (e) {
      set({ error: String(e), loading: false });
    }
  },

  startPolling: () => {
    // Clear any existing interval
    const { refreshInterval } = get();
    if (refreshInterval) clearInterval(refreshInterval);

    // Initial fetch
    get().refresh();

    // Poll every 3 seconds
    const id = setInterval(() => get().refresh(), 3000);
    set({ refreshInterval: id });
  },

  stopPolling: () => {
    const { refreshInterval } = get();
    if (refreshInterval) {
      clearInterval(refreshInterval);
      set({ refreshInterval: null });
    }
  },
}));
