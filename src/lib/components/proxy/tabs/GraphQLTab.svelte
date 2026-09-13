<script lang="ts">
    import { onDestroy } from "svelte";
    import { trafficStore } from "$lib/stores/trafficStore";
    import {
        loadTrafficDetail,
        getCachedTrafficDetail,
    } from "$lib/services/trafficDetail";
    import type { TrafficDetail, ProxyTrafficDetail } from "$lib/types/traffic";
    import { bodyRecordText, parseBodyJson } from "$lib/utils/bodyContent";

    let selectedId = $state(trafficStore.getState().selectedId);
    let records = $state(trafficStore.getState().records);
    const _unsub = trafficStore.subscribe((s) => {
        selectedId = s.selectedId;
        records = s.records;
    });
    onDestroy(() => _unsub());
    let record = $derived(records.find((r) => r.id === selectedId));

    let detail = $state<TrafficDetail | null>(null);
    let loading = $state(false);
    let error = $state("");
    let variablesOpen = $state(false);

    $effect(() => {
        const id = selectedId;
        if (!id || record?.type !== "Proxy") {
            detail = null;
            loading = false;
            return;
        }
        const cached = getCachedTrafficDetail(id);
        if (cached !== undefined) {
            detail = cached;
            loading = false;
            return;
        }
        detail = null;
        loading = true;
        error = "";
        loadTrafficDetail(id)
            .then((d) => {
                detail = d;
                loading = false;
            })
            .catch((e) => {
                error = String(e);
                loading = false;
            });
    });

    // ─── GraphQL parsed data ───

    let gqlQuery = $derived.by(() => {
        const d = detail as ProxyTrafficDetail | null;
        if (d?.graphql_query) return d.graphql_query;
        return extractFromBody(d, "query") ?? "";
    });

    let gqlVariables = $derived.by(() => {
        const d = detail as ProxyTrafficDetail | null;
        if (d?.graphql_variables) {
            try {
                const parsed = JSON.parse(d.graphql_variables);
                return JSON.stringify(parsed, null, 2);
            } catch {
                return d.graphql_variables;
            }
        }
        const vars = extractFromBody(d, "variables");
        return vars ? JSON.stringify(vars, null, 2) : "";
    });

    let gqlOperationName = $derived.by(() => {
        const d = detail as ProxyTrafficDetail | null;
        if (d?.graphql_operation_name) return d.graphql_operation_name;
        return extractFromBody(d, "operationName") ?? "";
    });

    let gqlOpType = $derived.by(() => {
        if (!gqlQuery) return "Query";
        const trimmed = gqlQuery.trimStart();
        if (trimmed.startsWith("mutation")) return "Mutation";
        if (trimmed.startsWith("subscription")) return "Subscription";
        return "Query";
    });

    // ─── Response parsing ───

    let responseBody = $derived.by(
        () => (detail as ProxyTrafficDetail | null)?.response?.body ?? null,
    );

    let responseData = $derived.by(() => {
        const parsed = parseBodyJson(responseBody);
        if (parsed && typeof parsed === "object") {
            const parsedObject = parsed as Record<string, unknown>;
            if (
                parsedObject.data !== undefined ||
                parsedObject.errors !== undefined
            ) {
                const parts: string[] = [];
                if (parsedObject.data) {
                    parts.push(
                        "/* data */\n" +
                            JSON.stringify(parsedObject.data, null, 2),
                    );
                }
                if (parsedObject.errors) {
                    parts.push(
                        "/* errors */\n" +
                            JSON.stringify(parsedObject.errors, null, 2),
                    );
                }
                return parts.join("\n\n");
            }
            return JSON.stringify(parsedObject, null, 2);
        }
        return bodyRecordText(responseBody);
    });

    let hasResponseErrors = $derived.by(() => {
        const parsed = parseBodyJson(responseBody);
        if (parsed && typeof parsed === "object" && "errors" in parsed) {
            const parsedObject = parsed as Record<string, unknown>;
            return (
                Array.isArray(parsedObject.errors) &&
                parsedObject.errors.length > 0
            );
        }
        return false;
    });

    // ─── Helpers ───

    function extractFromBody(
        d: ProxyTrafficDetail | null,
        key: string,
    ): any | undefined {
        const parsed = parseBodyJson(d?.request?.body);
        if (parsed && typeof parsed === "object" && key in parsed) {
            return (parsed as Record<string, unknown>)[key];
        }
        return undefined;
    }

    function statusClass(code: number): string {
        if (code < 200) return "status-info";
        if (code < 300) return "status-ok";
        if (code < 400) return "status-redirect";
        if (code < 500) return "status-client-err";
        return "status-server-err";
    }
</script>

{#if !record || record.type !== "Proxy"}
    <div class="empty">Select a GraphQL record to view details</div>
{:else if loading}
    <div class="empty">Loading GraphQL details…</div>
{:else if error}
    <div class="empty text-red">Error: {error}</div>
{:else}
    <div class="gql-tab">
        <!-- Operation header -->
        <section class="card">
            <div class="op-header">
                <span class="op-type {gqlOpType.toLowerCase()}"
                    >{gqlOpType}</span
                >
                {#if gqlOperationName}
                    <span class="op-name">{gqlOperationName}</span>
                {:else}
                    <span class="op-name text-dim">(anonymous)</span>
                {/if}
                {#if record.graphqlOperation}
                    <span class="op-label">{record.graphqlOperation}</span>
                {/if}
            </div>
        </section>

        <!-- Query document -->
        <section class="card">
            <h3 class="card-title">Query</h3>
            {#if gqlQuery}
                <pre class="body-content"><code>{gqlQuery}</code></pre>
            {:else}
                <div class="empty text-sm">
                    No query extracted — raw body may be available in Request
                    tab
                </div>
            {/if}
        </section>

        <!-- Variables (collapsible) -->
        <section class="card">
            <button
                class="card-title collapsible-header"
                onclick={() => (variablesOpen = !variablesOpen)}
            >
                <span class="chevron" class:open={variablesOpen}>▶</span>
                Variables
                {#if gqlVariables}
                    <span class="text-dim"
                        >{gqlVariables.split("\n").length} lines</span
                    >
                {/if}
            </button>
            {#if variablesOpen}
                {#if gqlVariables}
                    <pre class="body-content"><code>{gqlVariables}</code></pre>
                {:else}
                    <div class="empty text-sm">No variables</div>
                {/if}
            {/if}
        </section>

        <!-- Response -->
        <section class="card">
            <h3 class="card-title">
                Response
                {#if (detail as ProxyTrafficDetail | null)?.response}
                    {@const resp = (detail as ProxyTrafficDetail | null)!
                        .response!}
                    <span class="text-dim"
                        >({resp.status_code} {resp.status_text})</span
                    >
                {/if}
            </h3>
            {#if responseBody}
                {#if hasResponseErrors}
                    <div class="error-banner">
                        ⚠ GraphQL response contains errors
                    </div>
                {/if}
                <pre class="body-content"><code>{responseData}</code></pre>
            {:else}
                <div class="empty text-sm">No response body</div>
            {/if}
        </section>

        <!-- Request info card (quick reference) -->
        <section class="card">
            <h3 class="card-title">Request Info</h3>
            <div class="kv-row">
                <span class="kv-key">Method</span>
                <span class="kv-val">{record.method}</span>
            </div>
            <div class="kv-row">
                <span class="kv-key">URL</span>
                <span class="kv-val mono">{record.host}{record.path}</span>
            </div>
            <div class="kv-row">
                <span class="kv-key">Status</span>
                {#if record.statusCode}
                    <span class="kv-val {statusClass(record.statusCode)}"
                        >{record.statusCode}</span
                    >
                {:else}
                    <span class="kv-val text-dim">—</span>
                {/if}
            </div>
            {#if record.durationMs !== undefined}
                <div class="kv-row">
                    <span class="kv-key">Duration</span>
                    <span class="kv-val mono">{record.durationMs}ms</span>
                </div>
            {/if}
        </section>
    </div>
{/if}

<style>
    .gql-tab {
        display: flex;
        flex-direction: column;
        gap: 12px;
    }

    /* Operation header */
    .op-header {
        display: flex;
        align-items: center;
        gap: 10px;
        flex-wrap: wrap;
    }
    .op-type {
        display: inline-block;
        padding: 2px 10px;
        border-radius: var(--radius-sm);
        font-weight: 700;
        font-size: 11px;
        text-transform: uppercase;
        font-family: var(--mono);
    }
    .op-type.query {
        background: rgba(79, 140, 255, 0.15);
        color: var(--blue);
    }
    .op-type.mutation {
        background: rgba(245, 184, 75, 0.15);
        color: var(--amber);
    }
    .op-type.subscription {
        background: rgba(167, 139, 250, 0.15);
        color: var(--violet);
    }
    .op-name {
        font-size: 13px;
        font-weight: 650;
        color: var(--text);
        font-family: var(--mono);
    }
    .op-label {
        font-size: 10px;
        color: var(--text-muted);
        background: var(--panel-soft);
        border-radius: 999px;
        padding: 2px 8px;
        font-family: var(--mono);
    }

    /* Collapsible header */
    .collapsible-header {
        display: flex;
        align-items: center;
        gap: 6px;
        cursor: pointer;
        background: none;
        border: none;
        width: 100%;
        text-align: left;
        font: inherit;
        padding: 0;
    }
    .collapsible-header:hover {
        color: var(--text);
    }
    .chevron {
        display: inline-block;
        font-size: 8px;
        transition: transform 0.15s ease;
        color: var(--text-dim);
    }
    .chevron.open {
        transform: rotate(90deg);
    }

    /* Error banner */
    .error-banner {
        padding: 8px 12px;
        margin-bottom: 10px;
        border: 1px solid rgba(248, 113, 113, 0.25);
        border-radius: var(--radius-sm);
        background: rgba(248, 113, 113, 0.08);
        color: var(--red);
        font-size: 11px;
        font-weight: 600;
    }

    /* Body content (reused pattern) */
    .body-content {
        background: var(--panel-soft);
        border-radius: var(--radius-sm);
        padding: 10px;
        max-height: 400px;
        overflow: auto;
        font-family: var(--mono);
        font-size: 11px;
        line-height: 1.5;
        white-space: pre-wrap;
        word-break: break-all;
        color: var(--text);
        margin: 0;
    }
    .body-content code {
        font-family: inherit;
        white-space: inherit;
    }

    /* Status colors */
    .status-ok {
        color: var(--green);
    }
    .status-redirect {
        color: var(--amber);
    }
    .status-client-err {
        color: var(--amber);
    }
    .status-server-err {
        color: var(--red);
    }
    .status-info {
        color: var(--cyan);
    }

    .mono {
        font-family: var(--mono);
        font-size: 11px;
    }

    .text-sm {
        font-size: 11px;
    }
    .text-red {
        color: var(--red);
    }
    .text-dim {
        color: var(--text-dim);
        font-weight: 400;
        text-transform: none;
    }
</style>
