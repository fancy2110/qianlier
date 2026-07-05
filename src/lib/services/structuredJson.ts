export type JsonValue =
  null | boolean | number | string | JsonValue[] | { [key: string]: JsonValue };

export interface JsonStats {
  nodes: number;
  depth: number;
}

export interface JsonSearchResult {
  path: string;
  preview: string;
}

export interface StructuredJsonWorker {
  parse: (text: string) => Promise<{ value: JsonValue; stats: JsonStats }>;
  search: (query: string) => Promise<JsonSearchResult[]>;
  dispose: () => void;
}

type WorkerResponse =
  | { type: "parsed"; requestId: number; value: JsonValue; stats: JsonStats }
  | { type: "search-results"; requestId: number; results: JsonSearchResult[] }
  | { type: "error"; requestId: number; message: string };

type WorkerSuccess = Exclude<WorkerResponse, { type: "error" }>;

export function createStructuredJsonWorker(): StructuredJsonWorker {
  const worker = new Worker(
    new URL("../workers/jsonStructure.worker.ts", import.meta.url),
    { type: "module" },
  );
  let requestId = 0;
  const pending = new Map<
    number,
    { resolve: (value: WorkerSuccess) => void; reject: (error: Error) => void }
  >();
  worker.onmessage = (event: MessageEvent<WorkerResponse>) => {
    const request = pending.get(event.data.requestId);
    if (!request) return;
    pending.delete(event.data.requestId);
    if (event.data.type === "error")
      request.reject(new Error(event.data.message));
    else request.resolve(event.data);
  };
  worker.onerror = (event) => {
    const error = new Error(event.message || "JSON worker failed");
    pending.forEach((request) => request.reject(error));
    pending.clear();
  };
  const send = (message: Record<string, unknown>) =>
    new Promise<WorkerSuccess>((resolve, reject) => {
      const id = ++requestId;
      pending.set(id, { resolve, reject });
      worker.postMessage({ ...message, requestId: id });
    });
  return {
    parse: async (text) => {
      const result = await send({
        type: "parse",
        text,
        limits: { maxNodes: 200_000, maxDepth: 128 },
      });
      if (result.type !== "parsed")
        throw new Error("Unexpected JSON worker response");
      return { value: result.value, stats: result.stats };
    },
    search: async (query) => {
      const result = await send({ type: "search", query, maxResults: 1_000 });
      if (result.type !== "search-results")
        throw new Error("Unexpected JSON worker response");
      return result.results;
    },
    dispose: () => {
      worker.terminate();
      pending.forEach((request) =>
        request.reject(new Error("JSON worker disposed")),
      );
      pending.clear();
    },
  };
}

export function pointerSegments(pointer: string): string[] {
  if (!pointer) return [];
  return pointer
    .slice(1)
    .split("/")
    .map((segment) => segment.replaceAll("~1", "/").replaceAll("~0", "~"));
}

export function appendPointer(pointer: string, segment: string): string {
  return `${pointer}/${segment.replaceAll("~", "~0").replaceAll("/", "~1")}`;
}

export function valueAtPointer(
  value: JsonValue,
  pointer: string,
): JsonValue | undefined {
  let current: JsonValue | undefined = value;
  for (const segment of pointerSegments(pointer)) {
    if (!current || typeof current !== "object") return undefined;
    current = Array.isArray(current)
      ? current[Number(segment)]
      : (current as Record<string, JsonValue>)[segment];
  }
  return current;
}
