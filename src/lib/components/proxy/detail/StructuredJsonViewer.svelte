<script lang="ts">
    import { onDestroy, tick } from "svelte";
    import { copyText } from "$lib/services/clipboard";
    import {
        appendPointer,
        createStructuredJsonWorker,
        pointerSegments,
        valueAtPointer,
        type JsonSearchResult,
        type JsonStats,
        type JsonValue,
        type StructuredJsonWorker,
    } from "$lib/services/structuredJson";

    let { text }: { text: string } = $props();
    let worker: StructuredJsonWorker | undefined;
    let value = $state<JsonValue>();
    let stats = $state<JsonStats>();
    let loading = $state(true);
    let error = $state("");
    let query = $state("");
    let results = $state<JsonSearchResult[]>([]);
    let searching = $state(false);
    let selectedPath = $state("");
    let rootPath = $state("");
    let expanded = $state(new Set<string>());
    let visibleCounts = $state<Record<string, number>>({});
    let parseVersion = 0;

    let rootValue = $derived(
        value === undefined ? undefined : valueAtPointer(value, rootPath),
    );
    let selectedValue = $derived(
        value === undefined ? undefined : valueAtPointer(value, selectedPath),
    );

    $effect(() => {
        const source = text;
        const version = ++parseVersion;
        worker?.dispose();
        worker = createStructuredJsonWorker();
        loading = true;
        error = "";
        value = undefined;
        results = [];
        worker
            .parse(source)
            .then((parsed) => {
                if (version !== parseVersion) return;
                value = parsed.value;
                stats = parsed.stats;
                rootPath = "";
                selectedPath = "";
                expanded = initialExpansion(parsed.value);
                visibleCounts = {};
                loading = false;
            })
            .catch((cause) => {
                if (version !== parseVersion) return;
                error = String(cause);
                loading = false;
            });
    });

    $effect(() => {
        const searchQuery = query.trim();
        if (!searchQuery || !worker || loading) {
            results = [];
            searching = false;
            return;
        }
        searching = true;
        const timer = window.setTimeout(() => {
            worker
                ?.search(searchQuery)
                .then((nextResults) => {
                    if (query.trim() !== searchQuery) return;
                    results = nextResults;
                    searching = false;
                })
                .catch((cause) => {
                    error = String(cause);
                    searching = false;
                });
        }, 160);
        return () => window.clearTimeout(timer);
    });

    onDestroy(() => worker?.dispose());

    function isContainer(
        node: JsonValue,
    ): node is JsonValue[] | Record<string, JsonValue> {
        return !!node && typeof node === "object";
    }

    function initialExpansion(documentValue: JsonValue) {
        const paths = new Set<string>([""]);
        if (isContainer(documentValue)) {
            for (const [key, child] of Object.entries(documentValue)) {
                if (isContainer(child)) paths.add(appendPointer("", key));
            }
        }
        return paths;
    }

    function summary(node: JsonValue): string {
        if (Array.isArray(node)) return `Array(${node.length})`;
        if (isContainer(node)) return `Object(${Object.keys(node).length})`;
        if (typeof node === "string")
            return JSON.stringify(
                node.length > 160 ? `${node.slice(0, 160)}…` : node,
            );
        return String(node);
    }

    function valueClass(node: JsonValue): string {
        if (node === null) return "null";
        if (Array.isArray(node)) return "array";
        return typeof node;
    }

    function toggle(path: string) {
        const next = new Set(expanded);
        if (next.has(path)) next.delete(path);
        else next.add(path);
        expanded = next;
    }

    function entries(
        node: JsonValue[] | Record<string, JsonValue>,
        path: string,
    ) {
        const all = Object.entries(node);
        return all.slice(0, visibleCounts[path] ?? 100);
    }

    function revealMore(path: string) {
        visibleCounts = {
            ...visibleCounts,
            [path]: (visibleCounts[path] ?? 100) + 100,
        };
    }

    async function reveal(path: string) {
        const parts = pointerSegments(path);
        let pointer = "";
        const next = new Set(expanded);
        next.add("");
        for (const part of parts) {
            pointer = appendPointer(pointer, part);
            next.add(pointer);
            visibleCounts = {
                ...visibleCounts,
                [pointer.slice(0, pointer.lastIndexOf("/"))]:
                    Number.MAX_SAFE_INTEGER,
            };
        }
        expanded = next;
        selectedPath = path;
        rootPath = "";
        await tick();
        document
            .querySelector(`[data-json-pointer="${CSS.escape(path)}"]`)
            ?.scrollIntoView({ block: "center" });
    }

    function isolateSelected() {
        if (selectedValue === undefined || !isContainer(selectedValue)) return;
        rootPath = selectedPath;
        expanded = new Set([rootPath]);
        results = [];
        query = "";
    }

    function resetRoot() {
        rootPath = "";
        selectedPath = "";
        if (value !== undefined) expanded = initialExpansion(value);
    }

    async function copySelectedValue() {
        if (selectedValue !== undefined)
            await copyText(JSON.stringify(selectedValue, null, 2));
    }

    async function copySelectedPath() {
        await copyText(selectedPath || "/");
    }
</script>

{#snippet renderNode(node: JsonValue, key: string, path: string, depth: number)}
    <div
        class="json-tree-node"
        data-json-pointer={path}
        style={`--json-depth:${depth}`}
    >
        <div
            class:selected={selectedPath === path}
            class="json-tree-row"
            role="treeitem"
            aria-selected={selectedPath === path}
        >
            {#if isContainer(node)}
                <button
                    class="json-toggle"
                    aria-label={expanded.has(path)
                        ? "Collapse node"
                        : "Expand node"}
                    onclick={(event) => {
                        event.stopPropagation();
                        toggle(path);
                    }}>{expanded.has(path) ? "▾" : "▸"}</button
                >
            {:else}<span class="json-toggle-placeholder"></span>{/if}
            <button
                class="json-node-select"
                onclick={() => (selectedPath = path)}
            >
                {#if key}<span class="json-key">{key}</span><span
                        class="json-separator">:</span
                    >{/if}
                <span class="json-value {valueClass(node)}"
                    >{summary(node)}</span
                >
            </button>
        </div>
        {#if isContainer(node) && expanded.has(path)}
            <div class="json-tree-children">
                {#each entries(node, path) as [childKey, child]}
                    {@render renderNode(
                        child,
                        childKey,
                        appendPointer(path, childKey),
                        depth + 1,
                    )}
                {/each}
                {#if Object.keys(node).length > (visibleCounts[path] ?? 100)}
                    <button class="json-more" onclick={() => revealMore(path)}
                        >Show 100 more</button
                    >
                {/if}
            </div>
        {/if}
    </div>
{/snippet}

<div class="structured-json-viewer">
    <div class="structured-toolbar">
        <div class="structured-search">
            <input
                aria-label="Search JSON structure"
                placeholder="Find key or value"
                bind:value={query}
            />
            <span>{searching ? "Searching" : `${results.length} matches`}</span>
        </div>
        <span class="json-stats"
            >{stats
                ? `${stats.nodes.toLocaleString()} nodes · ${stats.depth} levels`
                : ""}</span
        >
        <button
            class="small-icon-button"
            aria-label="Copy JSON pointer"
            title="Copy JSON pointer"
            disabled={value === undefined}
            onclick={copySelectedPath}>#</button
        >
        <button
            class="small-icon-button"
            aria-label="Copy selected value"
            title="Copy selected value"
            disabled={selectedValue === undefined}
            onclick={copySelectedValue}>⧉</button
        >
        <button
            class="btn btn-sm"
            disabled={!isContainer(selectedValue as JsonValue)}
            onclick={isolateSelected}>Focus</button
        >
        <button class="btn btn-sm" disabled={!rootPath} onclick={resetRoot}
            >Root</button
        >
    </div>
    <div class="json-pointer-bar">{selectedPath || "/"}</div>
    {#if results.length > 0}
        <div class="json-search-results">
            {#each results.slice(0, 50) as result}
                <button onclick={() => reveal(result.path)}
                    ><code>{result.path || "/"}</code><span
                        >{result.preview}</span
                    ></button
                >
            {/each}
            {#if results.length > 50}<div>
                    Showing 50 of {results.length}
                </div>{/if}
        </div>
    {/if}
    <div class="json-tree" role="tree" aria-label="JSON structure">
        {#if loading}<div class="detail-empty">Parsing JSON…</div>
        {:else if error}<div class="settings-notice error" role="alert">
                {error}
            </div>
        {:else if rootValue !== undefined}{@render renderNode(
                rootValue,
                rootPath ? (pointerSegments(rootPath).at(-1) ?? "") : "",
                rootPath,
                0,
            )}
        {/if}
    </div>
</div>
