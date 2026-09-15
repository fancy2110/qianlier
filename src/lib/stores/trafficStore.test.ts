/**
 * Tests for the pure traffic-store helpers. These deliberately avoid the store
 * itself: `trafficStore` imports Tauri APIs at module scope and only its pure
 * functions are unit-tested here. The Rust backend (`crates/proxy/src/rewrite.rs`)
 * implements equivalent matching — keep the behaviour in sync.
 */
import { describe, expect, it } from "vitest";
import {
  buildTree,
  filterRecords,
  nestReplayThreads,
  patternMatches,
} from "./trafficStore";
import type { TrafficFilter, TrafficRecord } from "$lib/types/traffic";

function makeRecord(overrides: Partial<TrafficRecord> = {}): TrafficRecord {
  return {
    id: overrides.id ?? "rec-1",
    type: "Proxy",
    method: "GET",
    path: "/api/users",
    url: "https://example.com/api/users",
    host: "example.com",
    statusCode: 200,
    tlsEnabled: true,
    title: "example.com",
    protocol: "HTTPS",
    sourceType: "proxy",
    ...overrides,
  };
}

describe("patternMatches", () => {
  it("treats an empty pattern as match-all", () => {
    expect(patternMatches("", "https://anything.test/x")).toBe(true);
  });

  it("matches a leading wildcard as a suffix match", () => {
    expect(patternMatches("*.google.com", "maps.google.com")).toBe(true);
    expect(patternMatches("*.google.com", "google.com.evil")).toBe(false);
  });

  it("matches a trailing wildcard as a prefix match", () => {
    expect(patternMatches("https://api.example.com*", "https://api.example.com/v1")).toBe(true);
    expect(patternMatches("/api/*", "/web/page")).toBe(false);
  });

  it("matches both-sided wildcards as a contains match", () => {
    expect(patternMatches("*graphql*", "/api/graphql/query")).toBe(true);
  });

  it("matches ^...$ patterns as full regex", () => {
    expect(patternMatches("^/api/v[0-9]+/users$", "/api/v2/users")).toBe(true);
    expect(patternMatches("^/api/v[0-9]+/users$", "/api/v2/users/123")).toBe(false);
  });

  it("falls back to substring matching by default", () => {
    expect(patternMatches("login", "/user/login/start")).toBe(true);
    expect(patternMatches("login", "/home")).toBe(false);
  });

  it("falls back to literal equality for invalid regex between ^ and $", () => {
    // "[invalid" is an invalid regex; behaviour must not throw.
    expect(patternMatches("^[invalid$", "[invalid")).toBe(true);
  });
});

describe("filterRecords", () => {
  const records = [
    makeRecord({
      id: "a",
      method: "GET",
      host: "api.example.com",
      path: "/v1/users",
      statusCode: 200,
      tlsEnabled: true,
    }),
    makeRecord({
      id: "b",
      method: "POST",
      host: "api.example.com",
      path: "/v1/login",
      statusCode: 401,
      tlsEnabled: true,
    }),
    makeRecord({
      id: "c",
      method: "GET",
      host: "cdn.example.net",
      path: "/assets/app.js",
      statusCode: 304,
      tlsEnabled: false,
    }),
    makeRecord({
      id: "d",
      method: "GET",
      host: "graphql.example.com",
      path: "/graphql",
      statusCode: 500,
      tlsEnabled: true,
    }),
  ];

  it("returns everything with an empty filter", () => {
    expect(filterRecords(records, {} as TrafficFilter)).toHaveLength(4);
  });

  it("filters by HTTP status family", () => {
    const serverErrors = filterRecords(records, { statusFilter: 500 } as TrafficFilter);
    expect(serverErrors.map((r) => r.id)).toEqual(["d"]);
    const clientErrors = filterRecords(records, { statusFilter: 401 } as TrafficFilter);
    expect(clientErrors.map((r) => r.id)).toEqual(["b"]);
  });

  it("filters to TLS records", () => {
    const tls = filterRecords(records, { tlsFilter: true } as TrafficFilter);
    expect(tls.map((r) => r.id).sort()).toEqual(["a", "b", "d"]);
  });

  it("searches case-insensitively across method/path/host/status", () => {
    expect(
      filterRecords(records, { search: "LOGIN" } as TrafficFilter).map((r) => r.id),
    ).toEqual(["b"]);
    expect(
      filterRecords(records, { search: "cdn" } as TrafficFilter).map((r) => r.id),
    ).toEqual(["c"]);
    expect(
      filterRecords(records, { search: "500" } as TrafficFilter).map((r) => r.id),
    ).toEqual(["d"]);
  });

  it("combines status family and TLS filters conjunctively", () => {
    // Only "d" is a 5xx AND tls; the 304 is plain HTTP.
    const result = filterRecords(records, {
      statusFilter: 304,
      tlsFilter: true,
    } as TrafficFilter);
    expect(result).toHaveLength(0);
  });
});

describe("nestReplayThreads", () => {
  function flatReplay(id: string, originId: string, ms?: number): TrafficRecord {
    return makeRecord({
      id,
      replay: { originId, seq: 0, deltaMs: 0 },
      durationMs: ms,
    });
  }

  it("nests flat backend replay rows under their origin, oldest first", () => {
    const origin = makeRecord({ id: "origin", durationMs: 100 });
    const newer = flatReplay("kid-2", "origin", 140);
    const older = flatReplay("kid-1", "origin", 120);
    // Flat rows arrive newest-first, like get_traffic_records.
    const result = nestReplayThreads([newer, older, origin]);
    // Children stay at top level (hidden from lists by filterRecords, but
    // resolvable by detail lookup) as well as inside the origin thread.
    expect(result.map((r) => r.id)).toEqual(["kid-2", "kid-1", "origin"]);
    const parent = result.find((r) => r.id === "origin")!;
    expect(parent.replies?.map((r) => r.id)).toEqual(["kid-1", "kid-2"]);
    expect(parent.replies?.map((r) => r.replay?.seq)).toEqual([1, 2]);
    expect(parent.replies?.map((r) => r.replay?.deltaMs)).toEqual([20, 40]);
  });

  it("is idempotent across repeated calls (reload / live events)", () => {
    const origin = makeRecord({ id: "origin" });
    const kid = flatReplay("kid-1", "origin");
    const once = nestReplayThreads([kid, origin]);
    const twice = nestReplayThreads(once);
    const parent = twice.find((r) => r.id === "origin")!;
    expect(parent.replies?.map((r) => r.id)).toEqual(["kid-1"]);
  });

  it("keeps orphaned replay rows visible when the origin aged out", () => {
    const kid = flatReplay("kid-orphan", "gone-origin");
    const result = nestReplayThreads([kid]);
    expect(result).toHaveLength(1);
    expect(result[0].id).toBe("kid-orphan");
    expect(result[0].replay).toBeUndefined();
  });

  it("leaves the pre-nested design corpus untouched", () => {
    const kid = makeRecord({
      id: "seed-kid",
      replay: { originId: "origin", seq: 1, deltaMs: 5 },
    });
    const origin = { ...makeRecord({ id: "origin" }), replies: [kid] };
    const result = nestReplayThreads([origin, kid]);
    expect(result.find((r) => r.id === "origin")?.replies?.map((r) => r.id)).toEqual([
      "seed-kid",
    ]);
  });
});

describe("buildTree", () => {
  it("groups records by host", () => {
    const records = [
      makeRecord({ id: "a", host: "a.test" }),
      makeRecord({ id: "b", host: "b.test" }),
      makeRecord({ id: "c", host: "a.test" }),
    ];
    const tree = buildTree(records);
    expect(tree.map((g) => g.host).sort()).toEqual(["a.test", "b.test"]);
    const aGroup = tree.find((g) => g.host === "a.test");
    expect(aGroup?.records.map((r) => r.id).sort()).toEqual(["a", "c"]);
  });

  it("keeps GraphQL operations as rows while also grouping them under their host", () => {
    const records = [
      makeRecord({ id: "g1", host: "api.test", graphqlOperation: "Query: me" }),
      makeRecord({ id: "g2", host: "api.test", graphqlOperation: "Query: me" }),
      makeRecord({ id: "p1", host: "api.test", path: "/rest" }),
    ];
    const tree = buildTree(records);
    expect(tree).toHaveLength(1);
    const group = tree[0];
    // GraphQL records must still render as rows in the tree.
    expect(group.records.map((r) => r.id).sort()).toEqual(["g1", "g2", "p1"]);
    expect(group.opGroups).toHaveLength(1);
    expect(group.opGroups[0].name).toBe("Query: me");
    expect(group.opGroups[0].records.map((r) => r.id).sort()).toEqual(["g1", "g2"]);
  });

  it("falls back to 'unknown' host for records without host or title", () => {
    const records = [makeRecord({ id: "x", host: "", title: "" })];
    const tree = buildTree(records);
    expect(tree).toHaveLength(1);
    expect(tree[0].host).toBe("unknown");
  });
});
