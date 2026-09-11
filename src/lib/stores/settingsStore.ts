import { createStore } from "zustand/vanilla";
import { invoke } from "@tauri-apps/api/core";
import type { DaoSettings, SettingsUpdateResult } from "$lib/types/settings";

interface SettingsStore {
  settings: DaoSettings;
  loading: boolean;
  restartRequired: boolean;
  error: string | null;
  loadSettings: () => Promise<void>;
  updateSettings: (partial: Partial<DaoSettings>) => Promise<void>;
  clearRestartRequired: () => void;
}

const DEFAULTS: DaoSettings = {
  http_port: 8080,
  https_port: 8443,
  proxy_protocol: "auto",
  keepalive: true,
  max_clients: 512,
  max_concurrent_streams: 64,
  proxy_idle_timeout_secs: 20,
  upstream_idle_timeout_secs: 20,
  sni_consistency: true,
  capture_body: true,
  max_body_capture_size: 2_097_152,
  url_allowlist: [],
  url_blocklist: [],
  host_allowlist: [],
  host_blocklist: [],
  storage_enabled: true,
  storage_retention_days: 7,
  storage_max_records: 100_000,
  body_spill_enabled: true,
  reverse_proxy_enabled: false,
  upstream_servers: [],
  load_balance_strategy: "round_robin",
  sticky_cookie_name: "qianlier_sticky",
  routing_rules: [],
  health_check_interval_secs: 30,
  health_check_path: "/health",
  static_file_server_enabled: false,
  static_file_root: ".",
  default_internet_proxy_enabled: false,
  auto_set_system_proxy: false,
  network_mode: "proxy",
  ssl_proxying_enabled: true,
  ssl_proxying_hosts: [],
  breakpoints_enabled: false,
  throttle_enabled: false,
  throttle_profile: "No Limit",
  no_cache_enabled: false,
  full_persistence: false,
  rewrite_rules: [],
  breakpoint_rules: [],
  map_rules: [],
  dns_spoof_rules: [],
};

// Normalize backend response to match frontend type
function normalize(raw: any): DaoSettings {
  return {
    http_port: raw.http_port ?? 8080,
    https_port: raw.https_port ?? 8443,
    proxy_protocol: raw.proxy_protocol ?? "auto",
    keepalive: raw.keepalive ?? true,
    max_clients: raw.max_clients ?? 512,
    max_concurrent_streams: raw.max_concurrent_streams ?? 64,
    proxy_idle_timeout_secs: raw.proxy_idle_timeout_secs ?? 20,
    upstream_idle_timeout_secs: raw.upstream_idle_timeout_secs ?? 20,
    sni_consistency: raw.sni_consistency ?? true,
    capture_body: raw.capture_body ?? true,
    max_body_capture_size: raw.max_body_capture_size ?? 2_097_152,
    url_allowlist: raw.url_allowlist ?? [],
    url_blocklist: raw.url_blocklist ?? [],
    host_allowlist: raw.host_allowlist ?? [],
    host_blocklist: raw.host_blocklist ?? [],
    storage_enabled: raw.storage_enabled ?? true,
    storage_retention_days: raw.storage_retention_days ?? 7,
    storage_max_records: raw.storage_max_records ?? 100_000,
    body_spill_enabled: raw.body_spill_enabled ?? true,
    reverse_proxy_enabled: raw.reverse_proxy_enabled ?? false,
    upstream_servers: raw.upstream_servers ?? [],
    load_balance_strategy: raw.load_balance_strategy ?? "round_robin",
    sticky_cookie_name: raw.sticky_cookie_name ?? "qianlier_sticky",
    routing_rules: raw.routing_rules ?? [],
    health_check_interval_secs: raw.health_check_interval_secs ?? 30,
    health_check_path: raw.health_check_path ?? "/health",
    static_file_server_enabled: raw.static_file_server_enabled ?? false,
    static_file_root: raw.static_file_root ?? ".",
    default_internet_proxy_enabled: raw.default_internet_proxy_enabled ?? false,
    auto_set_system_proxy: raw.auto_set_system_proxy ?? false,
    network_mode: raw.network_mode ?? "proxy",
    ssl_proxying_enabled: raw.ssl_proxying_enabled ?? true,
    ssl_proxying_hosts: raw.ssl_proxying_hosts ?? [],
    breakpoints_enabled: raw.breakpoints_enabled ?? false,
    throttle_enabled: raw.throttle_enabled ?? false,
    throttle_profile: raw.throttle_profile ?? "No Limit",
    no_cache_enabled: raw.no_cache_enabled ?? false,
    full_persistence: raw.full_persistence ?? false,
    rewrite_rules: raw.rewrite_rules ?? [],
    breakpoint_rules: raw.breakpoint_rules ?? [],
    map_rules: raw.map_rules ?? [],
    dns_spoof_rules: raw.dns_spoof_rules ?? [],
  };
}

export const settingsStore = createStore<SettingsStore>((set, get) => ({
  settings: DEFAULTS,
  loading: false,
  restartRequired: false,
  error: null,

  loadSettings: async () => {
    set({ loading: true });
    try {
      const raw = await invoke("get_settings");
      set({
        settings: normalize(raw),
        loading: false,
        restartRequired: false,
        error: null,
      });
    } catch (e) {
      console.warn("Failed to load settings, using defaults:", e);
      set({ loading: false, error: String(e) });
    }
  },

  updateSettings: async (partial: Partial<DaoSettings>) => {
    // Optimistic local update
    const current = get().settings;
    const updated = { ...current, ...partial };
    set({ settings: updated, error: null });

    try {
      const result = await invoke<SettingsUpdateResult>("update_settings", {
        newSettings: updated,
      });
      set({ restartRequired: result.restart_required, error: null });
    } catch (e) {
      console.error("Failed to save settings:", e);
      // Rollback on failure
      set({ settings: current, error: String(e) });
    }
  },

  clearRestartRequired: () => set({ restartRequired: false }),
}));
