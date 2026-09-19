import { createStore } from "zustand/vanilla";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { NetworkMode, ServiceStatus } from "$lib/types/traffic";
import { settingsStore } from "$lib/stores/settingsStore";
import { startupMark, startupNow } from "$lib/utils/startupPerf";

interface ServiceStore {
  isRunning: boolean;
  status: ServiceStatus;
  currentMode: NetworkMode;
  lastError: string | null;
  droppedCount: number;
  captureDevice: string;
  captureFilter: string;
  capturePromiscuous: boolean;
  unlisten: UnlistenFn[];

  start: () => Promise<void>;
  setCaptureTarget: (device: string, filter?: string, promiscuous?: boolean) => void;
  startCapture: (device: string, filter?: string, promiscuous?: boolean) => Promise<void>;
  activateSystemCapture: () => Promise<void>;
  getSystemCaptureStatus: () => Promise<boolean>;
  stopCapture: () => Promise<void>;
  stop: () => Promise<void>;
  setMode: (mode: NetworkMode) => Promise<void>;
  startListening: () => Promise<void>;
}

function applyStatusPayload(payload: unknown): Partial<ServiceStore> {
  if (typeof payload === "string") {
    return {
      status: payload as ServiceStatus,
      isRunning: payload === "Running",
      lastError: payload === "Failed" ? "Service failed" : null,
    };
  }

  if (payload && typeof payload === "object") {
    if ("status" in payload) {
      const status = String(
        (payload as { status: unknown }).status,
      ) as ServiceStatus;
      return {
        status,
        isRunning: status === "Running",
        lastError: status === "Failed" ? "Service failed" : null,
      };
    }

    if ("Failed" in payload) {
      return {
        status: "Failed",
        isRunning: false,
        lastError: String((payload as { Failed: unknown }).Failed),
      };
    }
  }

  return {};
}

export const serviceStore = createStore<ServiceStore>((set, get) => ({
  // Browser/preview mode renders the design's running capture (prototype
  // state.running = true); the Tauri build starts from Idle and tracks the
  // real service-status events.
  isRunning: !isTauri(),
  status: isTauri() ? "Idle" : "Running",
  currentMode: "proxy",
  lastError: null,
  droppedCount: 0,
  captureDevice: "",
  captureFilter: "",
  capturePromiscuous: true,
  unlisten: [],

  start: async () => {
    try {
      const mode = get().currentMode;
      if (mode === "capture") {
        const { captureDevice, captureFilter, capturePromiscuous } = get();
        if (!captureDevice) {
          throw new Error("Select a capture device in the Capture panel");
        }
        await get().startCapture(
          captureDevice,
          captureFilter || undefined,
          capturePromiscuous,
        );
        return;
      }
      if (mode === "vpn") {
        throw new Error("VPN is a read-only system tunnel monitor");
      }
      const cmd = "start_proxy";
      set({ status: "Starting", lastError: null, droppedCount: 0 });
      await invoke(cmd);
      set({ status: "Running", isRunning: true, lastError: null });
      settingsStore.getState().clearRestartRequired();
      // Fresh start: re-check the root CA so an untrusted certificate is
      // flagged before the first HTTPS connection fails in the browser.
      const { ssl_proxying_enabled: inspectHttps } =
        settingsStore.getState().settings;
      if (inspectHttps) {
        const { certNotice } = await import("$lib/stores/certNotice.svelte");
        void certNotice.checkCaTrust(true);
      }
    } catch (e) {
      const msg = typeof e === "string" ? e : String(e);
      set({ status: "Failed", lastError: msg, isRunning: false });
    }
  },

  setCaptureTarget: (device, filter, promiscuous = true) => {
    set({
      captureDevice: device,
      captureFilter: filter ?? "",
      capturePromiscuous: promiscuous,
    });
  },

  startCapture: async (device, filter, promiscuous = true) => {
    set((state) => ({
      status: "Starting",
      lastError: null,
      isRunning: state.isRunning,
      droppedCount: 0,
    }));
    set({
      captureDevice: device,
      captureFilter: filter ?? "",
      capturePromiscuous: promiscuous,
    });
    try {
      await invoke("start_capture", {
        device,
        filter: filter || null,
        promiscuous,
      });
      set({ status: "Running", isRunning: true, lastError: null });
    } catch (e) {
      const msg = typeof e === "string" ? e : String(e);
      set({ status: "Failed", lastError: msg, isRunning: false });
      throw e;
    }
  },

  activateSystemCapture: async () => {
    await invoke("activate_system_capture");
  },

  getSystemCaptureStatus: async () => {
    try {
      return await invoke<boolean>("get_system_capture_status");
    } catch {
      return false;
    }
  },

  stopCapture: async () => {
    set({ status: "Stopping" });
    try {
      await invoke("stop_capture");
      set({ status: "Idle", isRunning: false });
    } catch (e) {
      const msg = typeof e === "string" ? e : String(e);
      set({ status: "Failed", lastError: msg });
      throw e;
    }
  },

  stop: async () => {
    try {
      const mode = get().currentMode;
      if (mode === "vpn") {
        throw new Error("VPN monitor has no capture service to stop");
      }
      const cmd = mode === "proxy" ? "stop_proxy" : "stop_capture";
      set({ status: "Stopping" });
      await invoke(cmd);
      set({ status: "Idle", isRunning: false });
    } catch (e) {
      const msg = typeof e === "string" ? e : String(e);
      set({ lastError: msg });
    }
  },

  setMode: async (mode: NetworkMode) => {
    set({ currentMode: mode, lastError: null, droppedCount: 0 });
    try {
      await invoke("set_network_mode", { mode });
    } catch (e) {
      console.warn("Failed to persist mode change:", e);
    }
  },

  startListening: async () => {
    const start = startupNow();
    if (!isTauri()) return;
    // Clean up any existing listener
    const { unlisten: previous } = get();
    previous.forEach((stopListening) => stopListening());

    const statusStart = startupNow();
    const statusUnlisten = await listen<unknown>(
      "service-status-changed",
      (event) => {
        set(applyStatusPayload(event.payload));
      },
    );
    startupMark("service_status_listener_ready", statusStart);
    const droppedStart = startupNow();
    const droppedUnlisten = await listen<{ count: number }>(
      "traffic-dropped",
      (event) => {
        set({ droppedCount: event.payload.count });
      },
    );
    startupMark("service_dropped_listener_ready", droppedStart);

    set({ unlisten: [statusUnlisten, droppedUnlisten] });
    startupMark("service_start_listening_complete", start);
  },
}));
