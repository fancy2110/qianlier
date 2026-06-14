import { createStore } from 'zustand/vanilla';
import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type { TrafficRecord, TrafficFilter, ViewMode, NetworkMode, ServiceStatus } from '$lib/types/traffic';

interface ServiceStore {
  isRunning: boolean;
  status: ServiceStatus;
  currentMode: NetworkMode;
  lastError: string | null;
  droppedCount: number;
  unlisten: UnlistenFn | null;

  start: () => Promise<void>;
  stop: () => Promise<void>;
  setMode: (mode: NetworkMode) => Promise<void>;
  startListening: () => Promise<void>;
}

export const serviceStore = createStore<ServiceStore>((set, get) => ({
  isRunning: false,
  status: 'Idle',
  currentMode: 'proxy',
  lastError: null,
  droppedCount: 0,
  unlisten: null,

  start: async () => {
    try {
      const mode = get().currentMode;
      const cmd = mode === 'proxy' ? 'start_proxy' : mode === 'pcap' ? 'start_capture' : 'start_vpn';
      set({ status: 'Starting', lastError: null });
      await invoke(cmd);
    } catch (e) {
      const msg = typeof e === 'string' ? e : String(e);
      set({ status: 'Failed', lastError: msg, isRunning: false });
    }
  },

  stop: async () => {
    try {
      const mode = get().currentMode;
      const cmd = mode === 'proxy' ? 'stop_proxy' : mode === 'pcap' ? 'stop_capture' : 'stop_vpn';
      set({ status: 'Stopping' });
      await invoke(cmd);
    } catch (e) {
      const msg = typeof e === 'string' ? e : String(e);
      set({ lastError: msg });
    }
  },

  setMode: async (mode: NetworkMode) => {
    set({ currentMode: mode });
    try {
      // Update backend settings with new mode
      await invoke('update_settings', { newSettings: { network_mode: mode } });
    } catch (e) {
      console.warn('Failed to persist mode change:', e);
    }
  },

  startListening: async () => {
    // Clean up any existing listener
    const { unlisten: prev } = get();
    if (prev) prev();

    const ul = await listen<ServiceStatus>('service-status-changed', (event) => {
      const payload = event.payload;
      if (typeof payload === 'string') {
        set({ status: payload as ServiceStatus });
      } else if (payload && typeof payload === 'object' && 'status' in (payload as any)) {
        const s = (payload as any).status;
        set({ status: s, isRunning: s === 'Running' });
      }
    });

    set({ unlisten: ul });
  },
}));
