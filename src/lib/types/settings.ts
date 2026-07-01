export interface RewriteRule {
  pattern: string;
  method: string;
  action: string;
  enabled: boolean;
}

export interface BreakpointRule {
  pattern: string;
  phase: string;
  enabled: boolean;
}

export interface MapRule {
  pattern: string;
  type: string;
  target: string;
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
}

export interface SettingsUpdateResult {
  restart_required: boolean;
}
