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
  type: "Capture" | "Proxy" | "Vpn";
  method?: string;
  path?: string;
  /** Query string without the leading "?" (backend splits it from path). */
  query?: string;
  url?: string;
  host?: string;
  statusCode?: number;
  statusText?: string;
  tlsEnabled?: boolean;
  durationMs?: number;
  responseSize?: number;
  /** Request payload size in bytes (status-bar up counter / diff view). */
  requestSize?: number;
  raw?: RawTraffic;
  title: string;
  protocol: string;
  sourceType: string;
  /** Stable id of the local app that opened the connection (bundle id or `pid:<n>`). */
  appId?: string;
  /** Human-readable name of the originating local application. */
  appLabel?: string;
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
  /** Capture time label ("HH:MM:SS") when the backend provides one. */
  time?: string;
  /** Negotiated TLS version label for the detail header ("TLS 1.3"). */
  tlsVersion?: string;
  /** Set for a replay child record aggregated under its origin session. */
  replay?: { originId: string; seq: number; deltaMs: number };
  /** Same-URL replay children attached to the origin session record. */
  replies?: TrafficRecord[];
}

export interface WsFramePayload {
  opcode: number;
  opcode_label: string;
  is_final: boolean;
  is_masked: boolean;
  from_client: boolean;
  payload_bytes: number[];
  /** Declared on-wire length from the design corpus (may exceed preview). */
  declared_len?: number;
  payload_preview: string;
  sequence: number;
  /** Capture time label when known (design corpus; backend may omit). */
  time?: string;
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
  /** Originating local application id (`appId`) to filter by. */
  appFilter?: string;
}

/** One selectable originating application, aggregated from live records. */
export interface TrafficAppOption {
  appId: string;
  appLabel: string;
  count: number;
}

export type ViewMode = "tree" | "list";

export type NetworkMode = "proxy" | "capture" | "vpn";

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

export interface BodyFileRef {
  name: string;
  path: string;
  mime: string;
  size: number;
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
  /** Captured temp file backing a large/spilled body, when available. */
  file?: BodyFileRef;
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
  /** "pcap" retained to deserialize legacy session/cache files. */
  source: "proxy" | "capture" | "pcap" | "tunnel";
  client_addr: string;
  server_addr: string;
  tls_enabled: boolean;
  tls_version: string | null;
  cipher_suite: string | null;
  http_version: string;
  /** ALPN protocol negotiated for the connection ("h2" / "http/1.1"). */
  alpn?: string | null;
  tags: string[];
  notes: string | null;
  device_id: string | null;
  device_name: string | null;
  connection_id: string | null;
  tunnel_type: string | null;
  inspection_mode: string | null;
  /** Origin record id when this record was issued by a replay. */
  replay_of?: string | null;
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
