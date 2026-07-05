type JsonValue =
  null | boolean | number | string | JsonValue[] | { [key: string]: JsonValue };

interface Limits {
  maxNodes: number;
  maxDepth: number;
}

let documentValue: JsonValue | undefined;

function pointerSegment(value: string): string {
  return value.replaceAll("~", "~0").replaceAll("/", "~1");
}

function inspect(value: JsonValue, limits: Limits) {
  let nodes = 0;
  let depth = 0;
  const stack: { value: JsonValue; depth: number }[] = [{ value, depth: 0 }];
  while (stack.length > 0) {
    const current = stack.pop()!;
    nodes += 1;
    depth = Math.max(depth, current.depth);
    if (nodes > limits.maxNodes)
      throw new Error(
        `JSON exceeds the ${limits.maxNodes.toLocaleString()} node limit`,
      );
    if (current.depth > limits.maxDepth)
      throw new Error(`JSON exceeds the ${limits.maxDepth} level depth limit`);
    if (current.value && typeof current.value === "object") {
      for (const child of Object.values(current.value))
        stack.push({ value: child, depth: current.depth + 1 });
    }
  }
  return { nodes, depth };
}

function searchable(value: JsonValue): string {
  if (value === null) return "null";
  if (typeof value === "object")
    return Array.isArray(value)
      ? `array ${value.length}`
      : `object ${Object.keys(value).length}`;
  return String(value);
}

function search(value: JsonValue, query: string, maxResults: number) {
  const needle = query.toLocaleLowerCase();
  const results: { path: string; preview: string }[] = [];
  const stack: { value: JsonValue; path: string }[] = [{ value, path: "" }];
  while (stack.length > 0 && results.length < maxResults) {
    const current = stack.pop()!;
    const entries =
      current.value && typeof current.value === "object"
        ? Object.entries(current.value)
        : [];
    for (let index = entries.length - 1; index >= 0; index -= 1) {
      const [key, child] = entries[index];
      const path = `${current.path}/${pointerSegment(key)}`;
      if (
        key.toLocaleLowerCase().includes(needle) ||
        searchable(child).toLocaleLowerCase().includes(needle)
      ) {
        results.push({
          path,
          preview: `${key}: ${searchable(child)}`.slice(0, 180),
        });
        if (results.length >= maxResults) break;
      }
      if (child && typeof child === "object")
        stack.push({ value: child, path });
    }
  }
  return results;
}

self.onmessage = (event: MessageEvent) => {
  const message = event.data;
  try {
    if (message.type === "parse") {
      documentValue = JSON.parse(message.text) as JsonValue;
      const stats = inspect(documentValue, message.limits as Limits);
      self.postMessage({
        type: "parsed",
        requestId: message.requestId,
        value: documentValue,
        stats,
      });
    } else if (message.type === "search") {
      const results =
        documentValue === undefined || !message.query
          ? []
          : search(documentValue, message.query, message.maxResults ?? 1_000);
      self.postMessage({
        type: "search-results",
        requestId: message.requestId,
        results,
      });
    }
  } catch (error) {
    self.postMessage({
      type: "error",
      requestId: message.requestId,
      message: error instanceof Error ? error.message : String(error),
    });
  }
};
