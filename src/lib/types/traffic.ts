export interface RawTraffic {
  timestamp: number;
  source: string;
  destination: string;
  protocol: string;
  size: number;
  metadata: Record<string, string>;
  raw_bytes: number[];
  captured_length: number;
  truncated: boolean;
  layers: ProtocolLayer[];
}

export interface PacketField {
  name: string;
  value: string;
  offset: number;
  length: number;
}

export interface ProtocolLayer {
  name: string;
  summary: string;
  offset: number;
  length: number;
  fields: PacketField[];
}

export interface TrafficRecord {
  id: string;
  type: "Pcap" | "Proxy" | "Vpn";
  method?: string;
  path?: string;
  url?: string;
  host?: string;
  statusCode?: number;
  tlsEnabled?: boolean;
  durationMs?: number;
  responseSize?: number;
  raw?: RawTraffic;
  title: string;
  protocol: string;
  sourceType: string;
  /** Tunnel source metadata (Phase 3). */
  deviceId?: string;
  deviceName?: string;
  tunnelType?: string;
  inspectionMode?: string;
  /** Non-null when the request is a GraphQL operation */
  graphqlOperation?: string;
  /** Non-null when this is a WebSocket frame record */
  ws_frame?: WsFramePayload;
  /** Connection-level ordered frame stream for an aggregated WebSocket session */
  ws_frames?: WsFramePayload[];
}

export interface WsFramePayload {
  opcode: number;
  opcode_label: string;
  is_final: boolean;
  is_masked: boolean;
  from_client: boolean;
  payload_bytes: number[];
  payload_preview: string;
  sequence: number;
}

export interface TreeOpGroup {
  name: string;
  records: TrafficRecord[];
}

export interface TreeHostGroup {
  host: string;
  opGroups: TreeOpGroup[];
  records: TrafficRecord[];
}

export interface TrafficFilter {
  statusFilter?: number;
  search?: string;
  tlsFilter?: boolean;
}

export type ViewMode = "tree" | "list";

export type NetworkMode = "proxy" | "pcap" | "vpn";

export type ServiceStatus =
  "Idle" | "Starting" | "Running" | "Stopping" | "Failed";

export interface BreakpointMessage {
  method: string;
  url: string;
  status?: number;
  headers: Record<string, string[]>;
  body?: string;
}

export interface BreakpointHit {
  id: string;
  rule_id: string;
  phase: "request" | "response";
  message: BreakpointMessage;
}

export type BreakpointDecision =
  | { action: "forward" }
  | { action: "replace_and_forward"; message: BreakpointMessage }
  | { action: "abort" };

// ─── Detail types (matches backend ProxyTrafficRecord) ───

export interface BodyRecord {
  size: number;
  content:
    | string
    | {
        type?: "Text" | "Base64" | "Binary" | "Empty";
        data?: string | number[] | null;
        Text?: string;
        Base64?: string;
        Binary?: number[];
        Empty?: unknown;
      };
  truncated: boolean;
  encoding: string | null;
}

export interface RequestRecord {
  method: string;
  uri: string;
  scheme: string | null;
  host: string | null;
  path: string;
  query: string | null;
  headers: Record<string, string[]>;
  body: BodyRecord | null;
  content_type: string | null;
  content_length: number | null;
}

export interface ResponseRecord {
  status_code: number;
  status_text: string;
  headers: Record<string, string[]>;
  body: BodyRecord | null;
  content_type: string | null;
  content_length: number | null;
  /** True when the body exceeded the buffering cap and was not captured. */
  body_omitted?: boolean;
}

export interface TimingRecord {
  start_time: number;
  dns_end: number | null;
  connect_end: number | null;
  tls_end: number | null;
  request_time: number | null;
  ttfb: number | null;
  response_time: number | null;
  end_time: number | null;
  total_duration_ms: number | null;
}

export interface MetadataRecord {
  source: "proxy" | "pcap" | "tunnel";
  client_addr: string;
  server_addr: string;
  tls_enabled: boolean;
  tls_version: string | null;
  cipher_suite: string | null;
  http_version: string;
  tags: string[];
  notes: string | null;
  device_id: string | null;
  device_name: string | null;
  connection_id: string | null;
  tunnel_type: string | null;
  inspection_mode: string | null;
}

export interface ProxyTrafficDetail {
  type: "proxy";
  id: string;
  request: RequestRecord;
  response: ResponseRecord | null;
  timing: TimingRecord;
  metadata: MetadataRecord;
  /** GraphQL introspection fields — populated by frontend detection */
  graphql_query?: string;
  graphql_variables?: string;
  graphql_operation_name?: string;
}

export type TrafficDetail = ProxyTrafficDetail | RawTraffic;
