<script lang="ts">
    import type { BodyRecord } from "$lib/types/traffic";
    import {
        bodyContentDataUrl,
        bodyForMode,
        bodyRecordText,
    } from "$lib/utils/bodyContent";
    import { tick } from "svelte";
    import StructuredJsonViewer from "./StructuredJsonViewer.svelte";

    const MAX_TOOL_BYTES = 256 * 1024;
    const MAX_LINES = 5_000;
    const MAX_MATCHES = 1_000;

    let {
        body,
        contentType,
        emptyText = "No body",
    }: {
        body: BodyRecord | null;
        contentType: string | null;
        emptyText?: string;
    } = $props();

    let viewMode = $state<"structure" | "pretty" | "raw" | "hex">("pretty");
    let query = $state("");
    let activeMatch = $state(0);
    let previousBody = $state<BodyRecord | null>();
    let mimeType = $derived(contentType?.split(";")[0].trim() ?? "");
    let hasBody = $derived(!!body && (body.size > 0 || !!bodyRecordText(body)));
    let imageUrl = $derived(
        body && mimeType.startsWith("image/")
            ? bodyContentDataUrl(body.content, mimeType)
            : "",
    );
    let rawText = $derived(bodyRecordText(body));
    let structureEnabled = $derived(
        !!body &&
            !body.truncated &&
            body.size <= 2 * 1024 * 1024 &&
            (mimeType.includes("json") ||
                ["{", "["].includes(rawText.trim().charAt(0))),
    );
    let modes = $derived(
        structureEnabled
            ? (["structure", "pretty", "raw", "hex"] as const)
            : (["pretty", "raw", "hex"] as const),
    );
    let displayText = $derived(
        body
            ? bodyForMode(
                  body.content,
                  viewMode === "structure" ? "pretty" : viewMode,
                  contentType,
              )
            : "",
    );
    let textToolsEnabled = $derived(
        viewMode !== "hex" &&
            !mimeType.startsWith("image/") &&
            !!body &&
            body.size <= MAX_TOOL_BYTES &&
            !bodyRecordText(body).startsWith("[binary body"),
    );
    let allLines = $derived(displayText.split("\n"));
    let lines = $derived(allLines.slice(0, MAX_LINES));
    let limited = $derived(
        !!body && (body.size > MAX_TOOL_BYTES || allLines.length > MAX_LINES),
    );
    let matches = $derived.by(() => {
        if (!textToolsEnabled || !query)
            return [] as { line: number; start: number; end: number }[];
        const needle = query.toLocaleLowerCase();
        const result: { line: number; start: number; end: number }[] = [];
        for (
            let line = 0;
            line < lines.length && result.length < MAX_MATCHES;
            line += 1
        ) {
            const value = lines[line].toLocaleLowerCase();
            let start = 0;
            while (
                result.length < MAX_MATCHES &&
                (start = value.indexOf(needle, start)) >= 0
            ) {
                result.push({ line, start, end: start + needle.length });
                start += Math.max(needle.length, 1);
            }
        }
        return result;
    });

    $effect(() => {
        if (body === previousBody) return;
        previousBody = body;
        viewMode = structureEnabled ? "structure" : "pretty";
        query = "";
    });

    $effect(() => {
        void query;
        activeMatch = 0;
    });

    async function navigateMatch(direction: number) {
        if (matches.length === 0) return;
        activeMatch =
            (activeMatch + direction + matches.length) % matches.length;
        await tick();
        document
            .querySelector(".body-search-hit.active")
            ?.scrollIntoView({ block: "center" });
    }

    function syntaxKind(token: string) {
        if (token.startsWith("<") || /^[{};:]$/.test(token)) return "tag";
        if (token.startsWith("/*")) return "comment";
        if (token.startsWith('"')) return "string";
        if (token.startsWith("#") || /^-?\d/.test(token)) return "literal";
        return "literal";
    }

    function lineSegments(line: string, lineNumber: number) {
        const lineMatches = matches
            .map((match, index) => ({ ...match, index }))
            .filter((match) => match.line === lineNumber);
        if (lineMatches.length > 0) {
            const segments: { text: string; kind: string; match?: number }[] =
                [];
            let cursor = 0;
            for (const match of lineMatches) {
                if (match.start > cursor)
                    segments.push({
                        text: line.slice(cursor, match.start),
                        kind: "plain",
                    });
                segments.push({
                    text: line.slice(match.start, match.end),
                    kind: "search",
                    match: match.index,
                });
                cursor = match.end;
            }
            if (cursor < line.length)
                segments.push({ text: line.slice(cursor), kind: "plain" });
            return segments;
        }
        const syntax = mimeType.includes("json")
            ? /"(?:\\.|[^"\\])*"|-?\d+(?:\.\d+)?|\b(?:true|false|null)\b/g
            : mimeType.includes("xml") || mimeType.includes("html")
              ? /<[^>]+>/g
              : mimeType.includes("css")
                ? /\/\*[\s\S]*?\*\/|[{};:]|#[\da-fA-F]{3,8}\b|-?\d*\.?\d+(?:px|rem|em|vh|vw|%|s|ms)?\b|--?[a-zA-Z_][\w-]*/g
              : null;
        if (!syntax) return [{ text: line || " ", kind: "plain" }];
        const segments: { text: string; kind: string }[] = [];
        let cursor = 0;
        for (const token of line.matchAll(syntax)) {
            const start = token.index ?? 0;
            if (start > cursor)
                segments.push({
                    text: line.slice(cursor, start),
                    kind: "plain",
                });
            segments.push({
                text: token[0],
                kind: syntaxKind(token[0]),
            });
            cursor = start + token[0].length;
        }
        if (cursor < line.length)
            segments.push({ text: line.slice(cursor), kind: "plain" });
        return segments.length > 0
            ? segments
            : [{ text: line || " ", kind: "plain" }];
    }
</script>

{#if hasBody && body}
    <div class="body-viewer">
        <div class="body-toolbar">
            <span>{contentType || "Unknown content type"}</span>
            <span>{body.size} bytes</span>
            {#if body.encoding}<span>{body.encoding}</span>{/if}
            {#if textToolsEnabled}
                <div class="body-search">
                    <input
                        aria-label="Search body"
                        placeholder="Find"
                        bind:value={query}
                    />
                    <span
                        >{matches.length > 0
                            ? `${activeMatch + 1}/${matches.length}`
                            : "0/0"}</span
                    >
                    <button
                        aria-label="Previous match"
                        title="Previous match"
                        onclick={() => navigateMatch(-1)}>↑</button
                    >
                    <button
                        aria-label="Next match"
                        title="Next match"
                        onclick={() => navigateMatch(1)}>↓</button
                    >
                </div>
            {/if}
            <div class="body-modes" aria-label="Body view mode">
                {#each modes as mode}
                    <button
                        class:active={viewMode === (mode as typeof viewMode)}
                        onclick={() => (viewMode = mode as typeof viewMode)}
                        >{mode}</button
                    >
                {/each}
            </div>
        </div>

        {#if viewMode === "structure" && structureEnabled}
            <StructuredJsonViewer text={rawText} />
        {:else if imageUrl && viewMode === "pretty"}
            <div class="image-preview">
                <img src={imageUrl} alt="Captured response body" />
            </div>
        {:else}
            {#if textToolsEnabled}
                <div class="body-code" role="region" aria-label="Body text">
                    {#each lines as line, lineNumber}
                        <div class="body-code-line">
                            <span class="line-number">{lineNumber + 1}</span
                            ><code
                                >{#each lineSegments(line, lineNumber) as segment}<span
                                        class:body-search-hit={segment.kind ===
                                            "search"}
                                        class:active={segment.match ===
                                            activeMatch}
                                        class="syntax-{segment.kind}"
                                        >{segment.text}</span
                                    >{/each}</code
                            >
                        </div>
                    {/each}
                </div>
            {:else}
                <pre class="body-content"><code>{displayText}</code></pre>
            {/if}
        {/if}

        {#if body.truncated}
            <div class="body-notice">
                Body truncated at the configured capture limit.
            </div>
        {/if}
        {#if limited}<div class="body-notice">
                Text tools are limited to 256 KiB and 5,000 lines.
            </div>{/if}
    </div>
{:else}
    <div class="detail-empty">{emptyText}</div>
{/if}
