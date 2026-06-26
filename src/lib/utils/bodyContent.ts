import type { BodyRecord } from '$lib/types/traffic';

export type BodyContent =
  | string
  | { type?: string; data?: string | number[] | null; Text?: string; Base64?: string; Binary?: number[]; Empty?: unknown }
  | null
  | undefined;

export function bodyContentText(content: BodyContent): string {
  if (typeof content === 'string') return content;
  if (!content || typeof content !== 'object') return '';

  if (content.type === 'Text' && typeof content.data === 'string') return content.data;
  if (content.type === 'Base64' && typeof content.data === 'string') return content.data;
  if (content.type === 'Binary' && Array.isArray(content.data)) {
    return `[binary body, ${content.data.length} bytes]`;
  }
  if (content.type === 'Empty') return '';

  if (typeof content.Text === 'string') return content.Text;
  if (typeof content.Base64 === 'string') return content.Base64;
  if (Array.isArray(content.Binary)) {
    return `[binary body, ${content.Binary.length} bytes]`;
  }
  if ('Empty' in content) return '';

  return JSON.stringify(content);
}

export function bodyRecordText(body: BodyRecord | null | undefined): string {
  return bodyContentText(body?.content);
}

export function prettyBody(content: BodyContent): string {
  const text = bodyContentText(content);
  if (!text) return '';

  try {
    return JSON.stringify(JSON.parse(text), null, 2);
  } catch {
    return text;
  }
}

export function bodyForMode(content: BodyContent, mode: 'pretty' | 'raw' | 'hex'): string {
  const text = mode === 'pretty' ? prettyBody(content) : bodyContentText(content);
  if (mode !== 'hex') return text;

  return Array.from(new TextEncoder().encode(text))
    .map((byte) => byte.toString(16).padStart(2, '0'))
    .join(' ');
}

export function parseBodyJson(body: BodyRecord | null | undefined): unknown | undefined {
  const text = bodyRecordText(body);
  if (!text) return undefined;

  try {
    return JSON.parse(text);
  } catch {
    return undefined;
  }
}
