/**
 * Deterministic syntax highlighters for captured bodies.
 *
 * Every entry goes through `escapeHtml` first; highlighters only wrap
 * already-escaped text in token spans (`.tc-*` / `.j*` classes in
 * workbench.css), so the returned HTML is safe for {@html}.
 */

export function escapeHtml(value: string): string {
    return value.replace(/[&<>]/g, (c) => {
        switch (c) {
            case "&":
                return "&amp;";
            case "<":
                return "&lt;";
            default:
                return "&gt;";
        }
    });
}

/** Pretty-highlight a JSON document; falls back to escaped plain text. */
export function highlightJson(text: string): string {
    let parsed: unknown;
    try {
        parsed = JSON.parse(text);
    } catch {
        return escapeHtml(text);
    }
    if (parsed === null || typeof parsed !== "object") {
        return escapeHtml(text);
    }
    const json = escapeHtml(JSON.stringify(parsed, null, 2));
    // Single tokenizer pass: strings followed by ":" are keys (jk), other
    // strings are values (js); numbers/literals get their own token class.
    const token =
        /("(?:\\.|[^"\\])*")(\s*:)?|(-?\d+(?:\.\d+)?)|\b(true|false|null)\b/g;
    return json.replace(token, (match, str, colon, num, keyword) => {
        if (str !== undefined) {
            return colon
                ? `<span class="jk">${str}</span>${colon}`
                : `<span class="js">${str}</span>`;
        }
        if (num !== undefined) return `<span class="jn">${num}</span>`;
        if (keyword !== undefined)
            return `<span class="jnu">${keyword}</span>`;
        return match;
    });
}

function highlightTag(raw: string): string {
    let out = "";
    let i = 0;
    const open = raw.match(/^<\/?/)?.[0] ?? "<";
    out += `<span class="tc-pun">${escapeHtml(open)}</span>`;
    i = open.length;
    const name = raw.slice(i).match(/^[\w-]+/);
    if (name) {
        out += `<span class="tc-tag">${name[0]}</span>`;
        i += name[0].length;
    }
    while (i < raw.length) {
        const c = raw[i];
        if (c === ">" || (c === "/" && raw[i + 1] === ">")) {
            const close = c === ">" ? ">" : "/>";
            out += `<span class="tc-pun">${escapeHtml(close)}</span>`;
            i += close.length;
            continue;
        }
        if (/\s/.test(c)) {
            out += c;
            i += 1;
            continue;
        }
        const attr = raw.slice(i).match(/^[\w-:@]+/);
        if (!attr) {
            out += escapeHtml(c);
            i += 1;
            continue;
        }
        out += `<span class="tc-attr">${attr[0]}</span>`;
        i += attr[0].length;
        let k = i;
        while (k < raw.length && /\s/.test(raw[k])) k += 1;
        if (raw[k] !== "=") continue;
        out += `${raw.slice(i, k)}<span class="tc-pun">=</span>`;
        k += 1;
        while (k < raw.length && /\s/.test(raw[k])) k += 1;
        const quote = raw[k];
        if (quote === '"' || quote === "'") {
            let end = raw.indexOf(quote, k + 1);
            if (end === -1 || end > raw.length - 1) end = raw.length - 1;
            out += `<span class="tc-str">${escapeHtml(raw.slice(k, end + 1))}</span>`;
            i = end + 1;
        } else {
            const unquoted = raw.slice(k).match(/^[^\s>]+/);
            if (unquoted) {
                out += `<span class="tc-str">${escapeHtml(unquoted[0])}</span>`;
                i = k + unquoted[0].length;
            } else {
                i = k;
            }
        }
    }
    return out;
}

export function highlightHtml(source: string): string {
    let out = "";
    let i = 0;
    while (i < source.length) {
        if (source.startsWith("<!--", i)) {
            const end = source.indexOf("-->", i + 4);
            const stop = end === -1 ? source.length : end + 3;
            out += `<span class="tc-com">${escapeHtml(source.slice(i, stop))}</span>`;
            i = stop;
            continue;
        }
        if (source.startsWith("<!", i) || source.startsWith("<?", i)) {
            const gt = source.indexOf(">", i);
            const stop = gt === -1 ? source.length : gt + 1;
            out += `<span class="tc-com">${escapeHtml(source.slice(i, stop))}</span>`;
            i = stop;
            continue;
        }
        if (source[i] === "<") {
            const gt = source.indexOf(">", i);
            if (gt === -1) {
                out += escapeHtml(source.slice(i));
                break;
            }
            out += highlightTag(source.slice(i, gt + 1));
            i = gt + 1;
            continue;
        }
        const next = source.indexOf("<", i + 1);
        const stop = next === -1 ? source.length : next;
        out += escapeHtml(source.slice(i, stop));
        i = stop;
    }
    return out;
}

export function highlightCss(source: string): string {
    const token =
        /(\/\*[\s\S]*?\*\/)|("(?:[^"\\]|\\.)*"|'(?:[^'\\]|\\.)*')|([{};:])/g;
    let out = "";
    let depth = 0;
    let segStart = 0;
    let expectProp = false;
    let match: RegExpExecArray | null;

    const cssValue = (v: string) =>
        escapeHtml(v)
            .replace(
                /#([0-9a-fA-F]{3,8})\b/g,
                '<span class="tc-num">#$1</span>',
            )
            .replace(
                /\b(\d+(?:\.\d+)?)(px|rem|em|%|vh|vw|vmin|vmax|ms|s|fr|deg)?\b/g,
                '<span class="tc-num">$1$2</span>',
            );

    const emitPrelude = (raw: string) => {
        const lead = raw.match(/^\s*@([\w-]+)/);
        if (lead) {
            const at = raw.slice(0, lead.index!) + "@" + lead[1];
            out += escapeHtml(raw.slice(0, lead.index));
            out += `<span class="tc-at">@${escapeHtml(lead[1])}</span>${escapeHtml(raw.slice(at.length))}`;
        } else {
            out += `<span class="tc-sel">${escapeHtml(raw)}</span>`;
        }
    };

    while ((match = token.exec(source))) {
        const pre = source.slice(segStart, match.index);
        const tok = match[0];
        if (match[1]) {
            if (pre) {
                out +=
                    depth > 0
                        ? expectProp
                            ? escapeHtml(pre)
                            : cssValue(pre)
                        : escapeHtml(pre);
            }
            out += `<span class="tc-com">${escapeHtml(match[1])}</span>`;
            segStart = token.lastIndex;
            continue;
        }
        if (match[2]) {
            out +=
                depth > 0
                    ? expectProp
                        ? escapeHtml(pre)
                        : cssValue(pre)
                    : escapeHtml(pre);
            out += `<span class="tc-str">${escapeHtml(match[2])}</span>`;
            segStart = token.lastIndex;
            continue;
        }
        if (tok === "{") {
            emitPrelude(pre);
            depth += 1;
            expectProp = true;
            out += '<span class="tc-pun">{</span>';
        } else if (tok === "}") {
            if (pre) out += cssValue(pre);
            depth = Math.max(0, depth - 1);
            expectProp = false;
            out += '<span class="tc-pun">}</span>';
        } else if (tok === ":") {
            if (depth > 0 && expectProp) {
                const lead = pre.match(/^\s*/)?.[0] ?? "";
                const trail = pre.match(/\s*$/)?.[0] ?? "";
                const name = pre.slice(
                    lead.length,
                    pre.length - trail.length,
                );
                out +=
                    lead +
                    `<span class="tc-prop">${escapeHtml(name)}</span>` +
                    trail +
                    '<span class="tc-pun">:</span>';
                expectProp = false;
            } else {
                out += `${escapeHtml(pre)}:`;
            }
        } else if (tok === ";") {
            if (depth > 0) {
                out += cssValue(pre);
                out += '<span class="tc-pun">;</span>';
                expectProp = true;
            } else {
                out += `${escapeHtml(pre)};`;
            }
        }
        segStart = token.lastIndex;
    }
    const tail = source.slice(segStart);
    if (tail) {
        out += depth === 0 ? `<span class="tc-sel">${escapeHtml(tail)}</span>` : cssValue(tail);
    }
    return out;
}

export type CodeKind =
    | "json"
    | "html"
    | "css"
    | "sse"
    | "js"
    | "text";

export function renderCode(text: string, kind: CodeKind): string {
    switch (kind) {
        case "json":
            return highlightJson(text);
        case "html":
            return highlightHtml(text);
        case "css":
            return highlightCss(text);
        default:
            return escapeHtml(text);
    }
}

export function kindFromContentType(contentType: string | null | undefined): CodeKind {
    const ct = (contentType ?? "").toLowerCase();
    if (/json/.test(ct)) return "json";
    if (/event-stream/.test(ct)) return "sse";
    if (/javascript|ecmascript/.test(ct)) return "js";
    if (/css/.test(ct)) return "css";
    if (/html|xhtml/.test(ct)) return "html";
    return "text";
}
