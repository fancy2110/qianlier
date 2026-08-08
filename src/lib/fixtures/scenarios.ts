/**
 * Frontend projection of the shared traffic scenario corpus.
 *
 * `scenarios.json` is generated from `crates/proxy/src/fixtures.rs` by
 * `cargo run -p trafficgen -- export-fixtures` (wired into
 * `scripts/verify_fixtures.sh`). Browser-mode mock data is derived from it so the
 * UI can never drift away from what the backend actually produces.
 *
 * Do not hand-edit `scenarios.json` or add ad-hoc records here — add the scenario
 * in `fixtures.rs` and regenerate.
 */
import type { TrafficRecord } from "$lib/types/traffic";
import rawScenarios from "./scenarios.json";

export type FixtureIngress =
  | "http_proxy"
  | "connect_passthrough"
  | {
      tunnel: {
        device_id: string;
        device_name: string;
        tunnel_type: string;
        inspection_mode: string;
      };
    };

export interface FixtureScenario {
  key: string;
  intent: string;
  ingress: FixtureIngress;
  method: string;
  host: string;
  path: string;
  status: number;
  body:
    | { kind: "empty" }
    | { kind: "text"; content_type: string; text: string }
    | { kind: "binary"; content_type: string; pattern: number[]; size: number };
  response_headers: [string, string][];
  tags: string[];
  tls: boolean;
  duration_ms: number;
}

export const fixtureScenarios = rawScenarios as FixtureScenario[];

/** Byte length of a scenario body, matching the Rust `FixtureBody::len`. */
function bodySize(body: FixtureScenario["body"]): number {
  switch (body.kind) {
    case "empty":
      return 0;
    case "text":
      // Fixture text bodies are ASCII, so byte length equals code-unit length.
      return body.text.length;
    case "binary":
      return body.pattern.length === 0 ? 0 : body.size;
  }
}

/** Mirror of `TrafficScenario::expects_body_capture` in `fixtures.rs`. */
function expectsBodyCapture(scenario: FixtureScenario): boolean {
  if (bodySize(scenario.body) === 0) return false;
  if (scenario.ingress === "connect_passthrough") return false;
  if (typeof scenario.ingress === "object") {
    const mode = scenario.ingress.tunnel.inspection_mode;
    if (
      mode === "tls_passthrough" ||
      mode === "raw_tcp" ||
      mode === "udp_unsupported"
    ) {
      return false;
    }
  }
  return true;
}

/** Extract a display label like "Query: getUsers" for GraphQL scenarios. */
function graphqlOperation(scenario: FixtureScenario): string | undefined {
  if (!scenario.tags.includes("graphql")) return undefined;
  return scenario.method === "POST" ? "Query: viewer" : undefined;
}

/**
 * Project the shared corpus into session-list records.
 *
 * The shape intentionally matches `TrafficListRecord` from the backend so the
 * browser fallback exercises the same rendering path as live capture.
 */
export function createFixtureRecords(): TrafficRecord[] {
  return fixtureScenarios.map((scenario, index) => {
    const tunnel =
      typeof scenario.ingress === "object" ? scenario.ingress.tunnel : null;
    const size = bodySize(scenario.body);

    return {
      id: `fixture-${index + 1}`,
      type: "Proxy" as const,
      method: scenario.method,
      path: scenario.path,
      url: `${scenario.tls ? "https" : "http"}://${scenario.host}${scenario.path}`,
      host: scenario.host,
      statusCode: scenario.status,
      tlsEnabled: scenario.tls,
      durationMs: scenario.duration_ms,
      responseSize: expectsBodyCapture(scenario) ? size : undefined,
      title: scenario.host,
      protocol: scenario.tls ? "HTTPS" : "HTTP",
      sourceType: tunnel ? "tunnel" : "proxy",
      deviceId: tunnel?.device_id,
      deviceName: tunnel?.device_name,
      tunnelType: tunnel?.tunnel_type,
      inspectionMode: tunnel?.inspection_mode,
      graphqlOperation: graphqlOperation(scenario),
    };
  });
}

/** Stable id of the first fixture record, used as the default selection. */
export const firstFixtureRecordId = "fixture-1";
