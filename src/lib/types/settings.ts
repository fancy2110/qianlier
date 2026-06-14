export interface DaoSettings {
  http_port?: number;
  https_port?: number;
  proxy_protocol: string;
  keepalive: boolean;
  max_clients: number;
  network_mode: string;
  ssl_proxying_enabled: boolean;
  capture_body: boolean;
  storage_enabled: boolean;
  full_persistence: boolean;
  throttle_enabled: boolean;
  no_cache_enabled: boolean;
  breakpoints_enabled: boolean;
}
