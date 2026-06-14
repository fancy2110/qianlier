export interface RawTraffic {
  timestamp: number;
  source: string;
  destination: string;
  protocol: string;
  size: number;
  metadata: Record<string, string>;
}

export interface TrafficRecord {
  id: string;
  type: 'Pcap' | 'Proxy' | 'Vpn';
  method?: string;
  path?: string;
  host?: string;
  statusCode?: number;
  tlsEnabled?: boolean;
  durationMs?: number;
  responseSize?: number;
  raw?: RawTraffic;
  title: string;
  protocol: string;
  sourceType: string;
}

export interface TrafficFilter {
  statusFilter?: number;
  search?: string;
  tlsFilter?: boolean;
}

export type ViewMode = 'tree' | 'list';

export type NetworkMode = 'proxy' | 'pcap' | 'vpn';

export type ServiceStatus = 'Idle' | 'Starting' | 'Running' | 'Stopping' | 'Failed';
