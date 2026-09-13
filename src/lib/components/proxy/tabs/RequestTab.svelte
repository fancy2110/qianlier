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

    let proxyDetail = $derived(detail as ProxyTrafficDetail | null);
    let request = $derived(proxyDetail?.request ?? null);
    let headers = $derived(request?.headers ?? {});
    let body = $derived(request?.body ?? null);
    let httpVersion = $derived(
        proxyDetail?.metadata?.http_version ?? "HTTP/1.1",
    );

    const bookmarks = [
        { id: "general", label: "General" },
        { id: "headers", label: "Headers" },
        { id: "body", label: "Body" },
    ];
    let active = $state("general");
</script>

{#if !record || record.type !== "Proxy"}
    <div class="empty">Select a Proxy record to view request details</div>
{:else if loading}
    <div class="empty">Loading…</div>
{:else if error}
    <div class="empty" style="color:var(--red)">{error}</div>
{:else}
    <div class="bm-layout">
        <div class="bm-nav" aria-label="Request sections" role="tablist">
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
                            <span
                                >{request?.method ?? record.method ?? "—"} · {httpVersion}</span
                            >
                        </div>
                    </header>
                    <section class="message-summary">
                        <div class="summary-field summary-wide">
                            <span>Request URL</span><code
                                >{request?.uri ?? "—"}</code
                            >
                        </div>
                        <div class="summary-field">
                            <span>Method</span><strong
                                >{request?.method ??
                                    record.method ??
                                    "—"}</strong
                            >
                        </div>
                        <div class="summary-field">
                            <span>HTTP Version</span><strong
                                >{httpVersion}</strong
                            >
                        </div>
                        <div class="summary-field">
                            <span>Scheme</span><span
                                >{request?.scheme ?? "—"}</span
                            >
                        </div>
                        <div class="summary-field">
                            <span>Host</span><span>{request?.host ?? "—"}</span>
                        </div>
                        <div class="summary-field summary-wide">
                            <span>Path</span><code>{request?.path ?? "—"}</code>
                        </div>
                        {#if request?.query}
                            <div class="summary-field summary-wide">
                                <span>Query</span><code>{request.query}</code>
                            </div>
                        {/if}
                        <div class="summary-field">
                            <span>Content Type</span><span
                                >{request?.content_type ?? "—"}</span
                            >
                        </div>
                        <div class="summary-field">
                            <span>Content Length</span><span
                                >{request?.content_length ?? body?.size ?? 0} bytes</span
                            >
                        </div>
                    </section>
                </div>
            {:else if active === "headers"}
                <div class="bm-pane">
                    <header class="bm-pane-header">
                        <div>
                            <h3>Request Headers</h3>
                            <span>{Object.keys(headers).length} fields</span>
                        </div>
                    </header>
                    <section class="bm-section-content">
                        <HeaderList {headers} emptyText="No request headers" />
                    </section>
                </div>
            {:else if active === "body"}
                <div class="bm-pane bm-pane-fill">
                    <header class="bm-pane-header">
                        <div>
                            <h3>Request Body</h3>
                            <span
                                >{request?.content_type ??
                                    "No content type"}</span
                            >
                        </div>
                    </header>
                    <section class="bm-section-content">
                        <BodyViewer
                            {body}
                            contentType={request?.content_type ?? null}
                            emptyText="No request body"
                        />
                    </section>
                </div>
            {/if}
        </div>
    </div>
{/if}
