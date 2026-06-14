import { createStore } from 'zustand/vanilla';
import type { DaoSettings } from '$lib/types/settings';

interface SettingsStore {
  settings: DaoSettings;
  loadSettings: () => Promise<void>;
  updateSettings: (s: Partial<DaoSettings>) => void;
}

export const settingsStore = createStore<SettingsStore>((set) => ({
  settings: {
    proxy_protocol: 'auto',
    keepalive: true,
    max_clients: 512,
    network_mode: 'proxy',
    ssl_proxying_enabled: false,
    capture_body: true,
    storage_enabled: true,
    full_persistence: false,
    throttle_enabled: false,
    no_cache_enabled: false,
    breakpoints_enabled: false,
  },

  loadSettings: async () => {
    // In production: invoke('get_settings')
  },

  updateSettings: (partial) => {
    set((state) => ({ settings: { ...state.settings, ...partial } }));
  },
}));
