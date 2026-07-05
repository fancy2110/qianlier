import type { TrafficRecord } from "$lib/types/traffic";

export function buildRecordUrl(record: TrafficRecord): string {
  if (record.url?.trim()) {
    return record.url;
  }

  const scheme = record.tlsEnabled ? "https" : "http";
  const host = record.host || "localhost";
  const path = record.path?.startsWith("/")
    ? record.path
    : `/${record.path || ""}`;
  return `${scheme}://${host}${path}`;
}

export function buildRecordCurl(record: TrafficRecord): string {
  const method = record.method || "GET";
  return `curl -X ${method} '${buildRecordUrl(record).replaceAll("'", "'\\''")}'`;
}
