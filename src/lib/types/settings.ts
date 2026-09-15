export type RewriteAction =
  | { type: "set_header"; name: string; value: string }
  | { type: "remove_header"; name: string }
  | { type: "set_url"; url: string }
  | { type: "set_body"; body: string }
  | { type: "set_status"; code: number }
  | { type: "set_query"; key: string; value: string }
  | { type: "remove_query"; key: string };

export interface RewriteRule {
  id: string;
  name: string;
  url_pattern: string;
  method?: string;
  actions: RewriteAction[];
  enabled: boolean;
}

export type BreakpointPhase = "request" | "response" | "both";

export interface BreakpointRule {
  id: string;
  name: string;
  url_pattern: string;
  method?: string;
  /** Pause before the request, after the response, or at both phases. */
  phase: BreakpointPhase;
  enabled: boolean;
  /** Pattern syntax used by the editor UI ("wildcard" when absent). */
  match_mode?: "wildcard" | "regex";
  /** Optional JSONPath-contains condition on the body (UI-seeded). */
  body_condition?: string;
  /** Auto-abort a hit left unattended for 60s (UI-seeded). */
  auto_abort?: boolean;
  /** Preview-only lifetime hit counter. */
  hits?: number;
  /** Preview-only last-hit label ("14:06"), or null when never hit. */
  last_hit?: string | null;
}

export interface MapRule {
  id: string;
  name: string;
  url_pattern: string;
  type: "local" | "remote";
  target: string;
  enabled: boolean;
}

export interface DnsSpoofRule {
  id: string;
  name: string;
  host_pattern: string;
  target_ip: string;
  enabled: boolean;
}

export interface DaoSettings {
  http_port?: number;
  https_port?: number;
  proxy_protocol: string;
  keepalive: boolean;
  max_clients: number;
  max_concurrent_streams: number;
  proxy_idle_timeout_secs: number;
  upstream_idle_timeout_secs: number;
  sni_consistency: boolean;
  capture_body: boolean;
  max_body_capture_size: number;
  url_allowlist: string[];
  url_blocklist: string[];
  host_allowlist: string[];
  host_blocklist: string[];
  storage_enabled: boolean;
  storage_retention_days: number;
  storage_max_records: number;
  body_spill_enabled: boolean;
  reverse_proxy_enabled: boolean;
  upstream_servers: string[];
  load_balance_strategy: string;
  sticky_cookie_name: string;
  routing_rules: string[];
  health_check_interval_secs: number;
  health_check_path: string;
  static_file_server_enabled: boolean;
  static_file_root: string;
  default_internet_proxy_enabled: boolean;
  network_mode: string;
  ssl_proxying_enabled: boolean;
  ssl_proxying_hosts: string[];
  breakpoints_enabled: boolean;
  throttle_enabled: boolean;
  throttle_profile: string;
  no_cache_enabled: boolean;
  full_persistence: boolean;
  rewrite_rules: RewriteRule[];
  breakpoint_rules: BreakpointRule[];
  map_rules: MapRule[];
  dns_spoof_rules: DnsSpoofRule[];
}

export interface SettingsUpdateResult {
  restart_required: boolean;
}

export interface ProxyEndpointState {
  enabled: boolean;
  server: string;
  port: number;
  authenticated: boolean;
}

export interface NetworkServiceProxyState {
  service: string;
  web: ProxyEndpointState;
  secure_web: ProxyEndpointState;
  environment: {
    socks_enabled: boolean;
    pac_enabled: boolean;
    auto_discovery_enabled: boolean;
    bypass_domains: string[];
  };
}

export interface SystemProxyStatus {
  services: string[];
  managed?: NetworkServiceProxyState;
  diagnostics: {
    backend: "network_setup" | "system_configuration";
    native_read_available: boolean;
    selected_service?: string;
    competing_proxy: boolean;
    external_conflict: boolean;
    recovery_stale: boolean;
    endpoint_ready: boolean;
  };
}
