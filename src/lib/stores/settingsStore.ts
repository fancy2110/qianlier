import { createStore } from "zustand/vanilla";
import { invoke, isTauri } from "@tauri-apps/api/core";
import type { DaoSettings, SettingsUpdateResult } from "$lib/types/settings";
import {
    designBreakpointRules,
    designDnsRules,
    designMapRules,
    designName,
    designRewriteRules,
} from "$lib/fixtures/design/rules";

interface SettingsStore {
  settings: DaoSettings;
  loading: boolean;
  restartRequired: boolean;
  error: string | null;
  loadSettings: () => Promise<void>;
  updateSettings: (partial: Partial<DaoSettings>) => Promise<void>;
  clearRestartRequired: () => void;
  /** Browser preview only: re-project bilingual corpus names on language switch. */
  reseedPreview: (lang: "zh-CN" | "en") => void;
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
  network_mode: "proxy",
  // HTTPS decryption is opt-in; CONNECT tunnels pass through until the user
  // enables inspection and trusts the root CA.
  ssl_proxying_enabled: false,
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

// Browser-preview seed: the delivered design corpus. Tauri always loads
// persisted settings via `get_settings`; this branch never ships live values.
// Bilingual rule names resolve through i18n at seed and whenever the language
// changes (see `reseedPreview`).
function localize(lang: "zh-CN" | "en"): DaoSettings {
  return {
    ...DEFAULTS,
    breakpoints_enabled: true,
    breakpoint_rules: designBreakpointRules.map((r) => ({
      id: r.id,
      name: r.name[lang],
      url_pattern: r.url_pattern,
      method: r.method,
      phase: r.phase,
      match_mode: r.match_mode,
      enabled: r.enabled,
      hits: r.hits,
      last_hit: r.last_hit,
    })),
    map_rules: designMapRules.map((r) => ({
      ...r,
      name: designName(r.id, r.name, lang),
    })),
    rewrite_rules: designRewriteRules.map((r) => ({
      ...r,
      name: designName(r.id, r.name, lang),
      actions: r.actions.map((a) => ({ ...a })),
    })),
    dns_spoof_rules: designDnsRules.map((r) => ({
      ...r,
      name: designName(r.id, r.name, lang),
    })),
  };
}


const DESIGN_RULE_IDS = new Set([
  ...designBreakpointRules.map((r) => r.id),
  ...designMapRules.map((r) => r.id),
  ...designRewriteRules.map((r) => r.id),
  ...designDnsRules.map((r) => r.id),
]);

function previewSettings(): DaoSettings {
  return localize(currentPreviewLang());
}

function currentPreviewLang(): "zh-CN" | "en" {
  try {
    return window.localStorage.getItem("ql-lang") === "en" ? "en" : "zh-CN";
  } catch {
    return "zh-CN";
  }
}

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
    network_mode: raw.network_mode ?? "proxy",
    ssl_proxying_enabled: raw.ssl_proxying_enabled ?? false,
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
  settings: isTauri() ? DEFAULTS : previewSettings(),
  loading: false,
  restartRequired: false,
  error: null,

  loadSettings: async () => {
    if (!isTauri()) {
      set({ settings: previewSettings(), loading: false, error: null });
      return;
    }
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

    // Browser preview keeps edits in memory only — there is no backend.
    if (!isTauri()) return;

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

  reseedPreview: (lang) => {
    if (isTauri()) return;
    const current = get().settings;
    // Keep any rules created during the preview session; refresh corpus names.
    const keep = <T extends { id: string }>(rules: T[]) =>
      rules.filter((r) => !DESIGN_RULE_IDS.has(r.id));
    const baseline = localize(lang);
    set({
      settings: {
        ...current,
        breakpoint_rules: [
          ...baseline.breakpoint_rules,
          ...keep(current.breakpoint_rules),
        ],
        map_rules: [...baseline.map_rules, ...keep(current.map_rules)],
        rewrite_rules: [
          ...baseline.rewrite_rules,
          ...keep(current.rewrite_rules),
        ],
        dns_spoof_rules: [
          ...baseline.dns_spoof_rules,
          ...keep(current.dns_spoof_rules),
        ],
      },
    });
  },
}));
