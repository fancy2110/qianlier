<script lang="ts">
    import { onDestroy } from "svelte";
    import { trafficStore } from "$lib/stores/trafficStore";
    import {
        loadTrafficDetail,
        getCachedTrafficDetail,
    } from "$lib/services/trafficDetail";
    import type { TrafficDetail, ProxyTrafficDetail } from "$lib/types/traffic";
    import HeaderList from "../detail/HeaderList.svelte";
    import BodyViewer from "../detail/BodyViewer.svelte";

    let selectedId = $state(trafficStore.getState().selectedId);
    let records = $state(trafficStore.getState().records);
    const unsubscribe = trafficStore.subscribe((s) => {
        selectedId = s.selectedId;
        records = s.records;
    });
    onDestroy(unsubscribe);

    let record = $derived(records.find((r) => r.id === selectedId));
    let detail = $state<TrafficDetail | null>(null);
    let loading = $state(false);
    let error = $state("");
    let requestVersion = 0;

    $effect(() => {
        const id = selectedId;
        const version = ++requestVersion;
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
            .then((data) => {
                if (version === requestVersion) {
                    detail = data;
                    loading = false;
                }
            })
            .catch((cause) => {
                if (version === requestVersion) {
                    error = String(cause);
                    loading = false;
                }
            });
    });

    let response = $derived(
        (detail as ProxyTrafficDetail | null)?.response ?? null,
    );
    let statusCode = $derived(response?.status_code ?? null);
    let statusText = $derived(response?.status_text ?? "");
    let headers = $derived(response?.headers ?? {});
    let body = $derived(response?.body ?? null);
    let httpVersion = $derived(
        (detail as ProxyTrafficDetail | null)?.metadata?.http_version ??
            "HTTP/1.1",
    );

    function statusClass(code: number): string {
        if (code < 200) return "status-info";
        if (code < 300) return "status-ok";
        if (code < 400) return "status-redirect";
        if (code < 500) return "status-client-err";
        return "status-server-err";
    }

    const bookmarks = [
        { id: "general", label: "General" },
        { id: "headers", label: "Headers" },
        { id: "body", label: "Body" },
    ];
    let active = $state("general");
</script>

{#if !record || record.type !== "Proxy"}
    <div class="empty">Select a Proxy record to view response details</div>
{:else if loading}
    <div class="empty">Loading…</div>
{:else if error}
    <div class="empty" style="color:var(--red)">{error}</div>
{:else if !response}
    <div class="detail-empty response-missing">
        Response details are unavailable. The session may still be in progress
        or was restored without full persistence.
    </div>
{:else}
    <div class="bm-layout">
        <div class="bm-nav" aria-label="Response sections" role="tablist">
            {#each bookmarks as bm}
                <button
                    class="bm-item"
                    class:active={active === bm.id}
                    role="tab"
                    aria-selected={active === bm.id}
                    onclick={() => (active = bm.id)}
                >
                    <span>{bm.label}</span>
                    {#if bm.id === "headers"}<small
                            >{Object.keys(headers).length}</small
                        >{/if}
                    {#if bm.id === "body"}<small>{body?.size ?? 0} B</small
                        >{/if}
                </button>
            {/each}
        </div>

        <div class="bm-content" role="tabpanel">
            {#if active === "general"}
                <div class="bm-pane">
                    <header class="bm-pane-header">
                        <div>
                            <h3>General</h3>
                            <span>{httpVersion}</span>
                        </div>
                    </header>
                    <section class="message-summary">
                        <div class="summary-field summary-status">
                            <span>Status</span>
                            {#if statusCode}
                                <strong class="status-line">
                                    <span
                                        class="status-code {statusClass(
                                            statusCode,
                                        )}">{statusCode}</span
                                    >
                                    <span>{statusText}</span>
                                </strong>
                            {:else}
                                <strong>—</strong>
                            {/if}
                        </div>
                        <div class="summary-field">
                            <span>HTTP Version</span><strong
                                >{httpVersion}</strong
                            >
                        </div>
                        <div class="summary-field summary-wide">
                            <span>Content Type</span><code
                                >{response?.content_type ?? "—"}</code
                            >
                        </div>
                        <div class="summary-field">
                            <span>Content Length</span><span
                                >{response?.content_length ?? body?.size ?? 0} bytes</span
                            >
                        </div>
                        <div class="summary-field">
                            <span>Encoding</span><span
                                >{body?.encoding ?? "—"}</span
                            >
                        </div>
                    </section>
                </div>
            {:else if active === "headers"}
                <div class="bm-pane">
                    <header class="bm-pane-header">
                        <div>
                            <h3>Response Headers</h3>
                            <span>{Object.keys(headers).length} fields</span>
                        </div>
                    </header>
                    <section class="bm-section-content">
                        <HeaderList {headers} emptyText="No response headers" />
                    </section>
                </div>
            {:else if active === "body"}
                <div class="bm-pane bm-pane-fill">
                    <header class="bm-pane-header">
                        <div>
                            <h3>Response Body</h3>
                            <span
                                >{response?.content_type ??
                                    "No content type"}</span
                            >
                        </div>
                    </header>
                    <section class="bm-section-content">
                        {#if response?.body_omitted}
                            <div class="body-omitted">
                                This response exceeded the in-memory buffering
                                limit and was forwarded without capturing its
                                body{response?.content_length != null
                                    ? ` (declared ${response.content_length} bytes)`
                                    : ""}. The request completed normally; only
                                inspection of the body was skipped.
                            </div>
                        {/if}
                        <BodyViewer
                            {body}
                            contentType={response?.content_type ?? null}
                            emptyText="No response body"
                        />
                    </section>
                </div>
            {/if}
        </div>
    </div>
{/if}

<style>
    .status-line {
        display: inline-flex;
        align-items: center;
        gap: 8px;
    }
    .status-code {
        font-weight: 800;
    }
    .body-omitted {
        margin: 0 0 10px;
        padding: 8px 10px;
        border: 1px solid var(--border);
        border-left: 3px solid var(--amber);
        border-radius: 6px;
        color: var(--amber);
        font-size: 12px;
        line-height: 1.5;
    }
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
</style>
