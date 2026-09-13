<script lang="ts">
    import { onDestroy } from "svelte";
    import { trafficStore } from "$lib/stores/trafficStore";
    import {
        loadTrafficDetail,
        getCachedTrafficDetail,
    } from "$lib/services/trafficDetail";
    import type { ProxyTrafficDetail, TrafficDetail } from "$lib/types/traffic";

    let selectedId = $state(trafficStore.getState().selectedId);
    let records = $state(trafficStore.getState().records);
    const unsubscribe = trafficStore.subscribe((state) => {
        selectedId = state.selectedId;
        records = state.records;
    });
    onDestroy(unsubscribe);

    let record = $derived(
        records.find((candidate) => candidate.id === selectedId),
    );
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
        // Render a cached detail immediately (no loading flash); only a
        // never-seen record enters the loading state.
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
                if (version !== requestVersion) return;
                detail = data;
                loading = false;
            })
            .catch((cause) => {
                if (version !== requestVersion) return;
                error = String(cause);
                loading = false;
            });
    });

    let proxyDetail = $derived(detail as ProxyTrafficDetail | null);
    let response = $derived(proxyDetail?.response ?? null);
    let metadata = $derived(proxyDetail?.metadata ?? null);
    let timing = $derived(proxyDetail?.timing ?? null);

    function formatSize(size: number | null | undefined): string {
        if (size === null || size === undefined) return "—";
        if (size < 1024) return `${size} B`;
        if (size < 1048576) return `${(size / 1024).toFixed(1)} KB`;
        return `${(size / 1048576).toFixed(1)} MB`;
    }
</script>

{#if !record || record.type !== "Proxy"}
    <div class="empty">Select a Proxy record to view details</div>
{:else if loading}
    <div class="empty">Loading overview…</div>
{:else if error}
    <div class="empty text-red">Error: {error}</div>
{:else}
    <div class="detail-stack overview-tab">
        <section class="detail-section">
            <header class="detail-section-heading"><h3>General</h3></header>
            <div class="detail-rows">
                <div class="detail-row detail-row-wide">
                    <strong>Request URL</strong><code
                        >{proxyDetail?.request.uri ?? "—"}</code
                    >
                </div>
                <div class="detail-row">
                    <strong>Method</strong><span
                        >{proxyDetail?.request.method ??
                            record.method ??
                            "—"}</span
                    >
                </div>
                <div class="detail-row">
                    <strong>Status</strong><span
                        >{response
                            ? `${response.status_code} ${response.status_text}`
                            : "Pending"}</span
                    >
                </div>
                <div class="detail-row">
                    <strong>HTTP Version</strong><span
                        >{metadata?.http_version ?? "—"}</span
                    >
                </div>
                <div class="detail-row">
                    <strong>Total Duration</strong><span
                        >{timing?.total_duration_ms ??
                            record.durationMs ??
                            0}ms</span
                    >
                </div>
                <div class="detail-row">
                    <strong>Response Size</strong><span
                        >{formatSize(
                            response?.content_length ?? response?.body?.size,
                        )}</span
                    >
                </div>
            </div>
        </section>

        <section class="detail-section">
            <header class="detail-section-heading"><h3>Connection</h3></header>
            <div class="detail-rows">
                <div class="detail-row">
                    <strong>Client</strong><code
                        >{metadata?.client_addr ?? "—"}</code
                    >
                </div>
                <div class="detail-row">
                    <strong>Server</strong><code
                        >{metadata?.server_addr ?? "—"}</code
                    >
                </div>
                <div class="detail-row">
                    <strong>TLS</strong><span
                        >{metadata?.tls_enabled ? "Enabled" : "Disabled"}</span
                    >
                </div>
                <div class="detail-row">
                    <strong>TLS Version</strong><span
                        >{metadata?.tls_version ?? "—"}</span
                    >
                </div>
                <div class="detail-row">
                    <strong>Cipher Suite</strong><code
                        >{metadata?.cipher_suite ?? "—"}</code
                    >
                </div>
            </div>
        </section>

        <section class="detail-section">
            <header class="detail-section-heading"><h3>Capture</h3></header>
            <div class="detail-rows">
                <div class="detail-row">
                    <strong>Request Body</strong><span
                        >{formatSize(proxyDetail?.request.body?.size)}</span
                    >
                </div>
                <div class="detail-row">
                    <strong>Response Body</strong><span
                        >{formatSize(response?.body?.size)}</span
                    >
                </div>
                <div class="detail-row">
                    <strong>Tags</strong><span
                        >{metadata?.tags.length
                            ? metadata.tags.join(", ")
                            : "—"}</span
                    >
                </div>
                <div class="detail-row">
                    <strong>Notes</strong><span>{metadata?.notes || "—"}</span>
                </div>
            </div>
        </section>
    </div>
{/if}

<style>
    .text-red {
        color: var(--red);
    }
</style>
