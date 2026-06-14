import { createStore } from 'zustand/vanilla';
import type { NetworkMode, ServiceStatus } from '$lib/types/traffic';

interface ServiceStore {
  isRunning: boolean;
  status: ServiceStatus;
  currentMode: NetworkMode;
  lastError: string | null;
  droppedCount: number;

  start: () => void;
  stop: () => void;
  setMode: (mode: NetworkMode) => void;
  startListening: () => Promise<void>;
}

export const serviceStore = createStore<ServiceStore>((set) => ({
  isRunning: false,
  status: 'Idle',
  currentMode: 'proxy',
  lastError: null,
  droppedCount: 0,

  start: () => {
    set({ isRunning: true, status: 'Running' });
    // In production: invoke('start_proxy')
  },

  stop: () => {
    set({ isRunning: false, status: 'Idle' });
    // In production: invoke('stop_proxy')
  },

  setMode: (mode) => set({ currentMode: mode }),

  startListening: async () => {
    // In production: listen to Tauri events
  },
}));
