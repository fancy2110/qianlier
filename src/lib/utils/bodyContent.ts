import type { BodyRecord } from "$lib/types/traffic";

export type BodyContent =
  | string
  | {
      type?: string;
      data?: string | number[] | null;
      Text?: string;
      Base64?: string;
      Binary?: number[];
      Empty?: unknown;
    }
  | null
  | undefined;

function base64Bytes(value: string): Uint8Array {
  try {
    const binary = atob(value);
    return Uint8Array.from(binary, (char) => char.charCodeAt(0));
  } catch {
    return new TextEncoder().encode(value);
  }
}

export function bodyContentBytes(content: BodyContent): Uint8Array {
  if (typeof content === "string") return new TextEncoder().encode(content);
  if (!content || typeof content !== "object") return new Uint8Array();

  if (content.type === "Text" && typeof content.data === "string") {
    return new TextEncoder().encode(content.data);
  }
  if (content.type === "Base64" && typeof content.data === "string") {
    return base64Bytes(content.data);
  }
  if (content.type === "Binary" && Array.isArray(content.data)) {
    return Uint8Array.from(content.data);
  }
  if (typeof content.Text === "string")
    return new TextEncoder().encode(content.Text);
  if (typeof content.Base64 === "string") return base64Bytes(content.Base64);
  if (Array.isArray(content.Binary)) return Uint8Array.from(content.Binary);

  return new Uint8Array();
}

function decodedBodyText(bytes: Uint8Array): string {
  if (bytes.length === 0) return "";
  const text = new TextDecoder("utf-8", { fatal: false }).decode(bytes);
  const controlCount = Array.from(text).filter((char) => {
    const code = char.charCodeAt(0);
    return code < 32 && char !== "\n" && char !== "\r" && char !== "\t";
  }).length;
  return controlCount / Math.max(text.length, 1) < 0.05
    ? text
    : `[binary body, ${bytes.length} bytes]`;
}

export function bodyContentText(content: BodyContent): string {
  if (typeof content === "string") return content;
  if (!content || typeof content !== "object") return "";

  if (content.type === "Text" && typeof content.data === "string")
    return content.data;
  if (content.type === "Base64" && typeof content.data === "string") {
    return decodedBodyText(base64Bytes(content.data));
  }
  if (content.type === "Binary" && Array.isArray(content.data)) {
    return decodedBodyText(Uint8Array.from(content.data));
  }
  if (content.type === "Empty") return "";

  if (typeof content.Text === "string") return content.Text;
  if (typeof content.Base64 === "string")
    return decodedBodyText(base64Bytes(content.Base64));
  if (Array.isArray(content.Binary)) {
    return decodedBodyText(Uint8Array.from(content.Binary));
  }
  if ("Empty" in content) return "";

  return JSON.stringify(content);
}

export function bodyContentDataUrl(
  content: BodyContent,
  mimeType: string,
): string {
  const bytes = bodyContentBytes(content);
  if (bytes.length === 0) return "";

  let binary = "";
  for (let offset = 0; offset < bytes.length; offset += 8192) {
    binary += String.fromCharCode(...bytes.subarray(offset, offset + 8192));
  }
  return `data:${mimeType};base64,${btoa(binary)}`;
}

export function bodyRecordText(body: BodyRecord | null | undefined): string {
  return bodyContentText(body?.content);
}

function formatXml(text: string): string {
  if (typeof DOMParser === "undefined") return text;
  const documentNode = new DOMParser().parseFromString(text, "application/xml");
  if (documentNode.querySelector("parsererror")) return text;

  const lines: string[] = [];
  const escape = (value: string) =>
    value
      .replaceAll("&", "&amp;")
      .replaceAll('"', "&quot;")
      .replaceAll("<", "&lt;")
      .replaceAll(">", "&gt;");

  const visit = (node: Node, depth: number) => {
    const indent = "  ".repeat(depth);
    if (node.nodeType === Node.PROCESSING_INSTRUCTION_NODE) {
      lines.push(
        `${indent}<?${node.nodeName}${node.nodeValue ? ` ${node.nodeValue}` : ""}?>`,
      );
      return;
    }
    if (node.nodeType === Node.COMMENT_NODE) {
      lines.push(`${indent}<!--${node.nodeValue ?? ""}-->`);
      return;
    }
    if (!(node instanceof Element)) return;

    const attributes = Array.from(node.attributes)
      .map((attribute) => ` ${attribute.name}="${escape(attribute.value)}"`)
      .join("");
    const children = Array.from(node.childNodes).filter(
      (child) => child.nodeType !== Node.TEXT_NODE || !!child.nodeValue?.trim(),
    );

    if (children.length === 0) {
      lines.push(`${indent}<${node.tagName}${attributes}/>`);
      return;
    }
    if (children.length === 1 && children[0].nodeType === Node.TEXT_NODE) {
      lines.push(
        `${indent}<${node.tagName}${attributes}>${escape(children[0].nodeValue?.trim() ?? "")}</${node.tagName}>`,
      );
      return;
    }

    lines.push(`${indent}<${node.tagName}${attributes}>`);
    for (const child of children) visit(child, depth + 1);
    lines.push(`${indent}</${node.tagName}>`);
  };

  for (const child of Array.from(documentNode.childNodes)) visit(child, 0);
  return lines.join("\n");
}

export function prettyBody(
  content: BodyContent,
  contentType?: string | null,
): string {
  const text = bodyContentText(content);
  if (!text) return "";

  try {
    return JSON.stringify(JSON.parse(text), null, 2);
  } catch {
    return contentType?.toLowerCase().includes("xml") ? formatXml(text) : text;
  }
}

export function bodyForMode(
  content: BodyContent,
  mode: "pretty" | "raw" | "hex",
  contentType?: string | null,
): string {
  const text =
    mode === "pretty"
      ? prettyBody(content, contentType)
      : bodyContentText(content);
  if (mode !== "hex") return text;

  return Array.from(bodyContentBytes(content))
    .map((byte) => byte.toString(16).padStart(2, "0"))
    .join(" ");
}

export function parseBodyJson(
  body: BodyRecord | null | undefined,
): unknown | undefined {
  const text = bodyRecordText(body);
  if (!text) return undefined;

  try {
    return JSON.parse(text);
  } catch {
    return undefined;
  }
}
