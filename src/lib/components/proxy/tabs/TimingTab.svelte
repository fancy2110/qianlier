<script lang="ts">
    import { onDestroy } from "svelte";
    import { trafficStore } from "$lib/stores/trafficStore";
    import {
        loadTrafficDetail,
        getCachedTrafficDetail,
    } from "$lib/services/trafficDetail";
    import type {
        TrafficDetail,
        ProxyTrafficDetail,
        TimingRecord,
    } from "$lib/types/traffic";

    interface TimingPhase {
        label: string;
        key: string;
        cssClass: string;
        startMs: number;
        endMs: number;
        durationMs: number;
    }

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

    let timing = $derived(
        (detail as ProxyTrafficDetail | null)?.timing ?? null,
    );

    let totalMs = $derived(
        timing?.total_duration_ms ?? record?.durationMs ?? 0,
    );
    let maxMs = $derived(totalMs > 0 ? totalMs : 1);
    let phasesList = $derived.by((): TimingPhase[] => {
        if (!timing) return [];
        const start = timing.start_time;
        const total = timing.total_duration_ms ?? 0;

        const calcDuration = (end: number | null, prev: number): number => {
            if (end === null || end <= prev) return 0;
            return end - prev;
        };

        let cursor = start;
        const dnsEnd = timing.dns_end;
        const connectEnd = timing.connect_end;
        const tlsEnd = timing.tls_end;
        const ttfb = timing.ttfb;
        const endTime = timing.end_time;

        const dnsDur = dnsEnd ? calcDuration(dnsEnd, cursor) : 0;
        const dnsEndMs = dnsEnd ? dnsDur : 0;
        if (dnsEnd) cursor = dnsEnd;

        const connectDur = connectEnd ? calcDuration(connectEnd, cursor) : 0;
        const connectEndMs = dnsEndMs + connectDur;
        if (connectEnd) cursor = connectEnd;

        const tlsDur = tlsEnd ? calcDuration(tlsEnd, cursor) : 0;
        const tlsEndMs = connectEndMs + tlsDur;
        if (tlsEnd) cursor = tlsEnd;

        const ttfbDur = ttfb ? calcDuration(ttfb, cursor) : 0;
        const ttfbEndMs = tlsEndMs + ttfbDur;
        if (ttfb) cursor = ttfb;

        const downloadDur = endTime ? calcDuration(endTime, cursor) : 0;
        const totalDur =
            total > 0
                ? total
                : dnsDur + connectDur + tlsDur + ttfbDur + downloadDur;

        return [
            {
                label: "DNS",
                key: "dns",
                cssClass: "dns",
                startMs: 0,
                endMs: dnsEndMs,
                durationMs: dnsDur,
            },
            {
                label: "Connect",
                key: "tcp",
                cssClass: "tcp",
                startMs: dnsEndMs,
                endMs: connectEndMs,
                durationMs: connectDur,
            },
            {
                label: "TLS",
                key: "tls",
                cssClass: "tls",
                startMs: connectEndMs,
                endMs: tlsEndMs,
                durationMs: tlsDur,
            },
            {
                label: "TTFB",
                key: "ttfb",
                cssClass: "ttfb",
                startMs: tlsEndMs,
                endMs: ttfbEndMs,
                durationMs: ttfbDur,
            },
            {
                label: "Download",
                key: "download",
                cssClass: "download",
                startMs: ttfbEndMs,
                endMs: totalDur,
                durationMs: downloadDur,
            },
        ];
    });

    function pct(ms: number): string {
        return ((ms / maxMs) * 100).toFixed(1) + "%";
    }

    function fmtMs(ms: number): string {
        return ms > 0 ? ms.toFixed(0) + "ms" : "—";
    }

    function leftPct(startMs: number): string {
        return ((startMs / maxMs) * 100).toFixed(1) + "%";
    }
</script>

{#if !record || record.type !== "Proxy"}
    <div class="empty">Select a Proxy record to view timing</div>
{:else if loading}
    <div class="empty">Loading timing data…</div>
{:else if error}
    <div class="empty text-red">Error: {error}</div>
{:else}
    <div class="timing-tab">
        <section class="detail-section">
            <header class="detail-section-heading">
                <h3>Timing Summary</h3>
            </header>
            <div class="timing-summary">
                <div class="timing-metric timing-total">
                    <span>Total</span>
                    <strong>{totalMs > 0 ? totalMs + "ms" : "—"}</strong>
                </div>
                {#each phasesList as phase}
                    <div class="timing-metric">
                        <span>{phase.label}</span>
                        <strong>{fmtMs(phase.durationMs)}</strong>
                    </div>
                {/each}
            </div>
        </section>

        <section class="detail-section timing-waterfall-section">
            <header class="detail-section-heading"><h3>Waterfall</h3></header>
            {#if phasesList.length === 0}
                <div class="empty text-sm">No timing data available</div>
            {:else}
                <div class="waterfall">
                    {#each phasesList as phase}
                        <div class="timing-row">
                            <span class="timing-label">{phase.label}</span>
                            <div class="bar-shell">
                                <span
                                    class="bar {phase.cssClass}"
                                    style="margin-left: {leftPct(
                                        phase.startMs,
                                    )}; width: {pct(phase.durationMs)}"
                                ></span>
                            </div>
                            <span class="duration"
                                >{fmtMs(phase.durationMs)}</span
                            >
                        </div>
                    {/each}
                </div>
            {/if}
        </section>
    </div>
{/if}

<style>
    .timing-tab {
        display: flex;
        flex-direction: column;
        gap: var(--space-4);
        height: 100%;
        padding: var(--space-3);
        overflow-y: auto;
        min-height: 0;
    }
    .timing-tab :global(.detail-section) {
        border: 0;
        background: transparent;
    }
    .timing-summary {
        display: grid;
        grid-template-columns: repeat(auto-fit, minmax(104px, 1fr));
        column-gap: var(--space-4);
    }
    .timing-metric {
        min-width: 0;
        min-height: 36px;
        display: flex;
        align-items: baseline;
        justify-content: space-between;
        gap: var(--space-2);
        padding: var(--space-2) 0;
        border: 0;
    }
    .timing-metric span {
        color: var(--text-muted);
        font-size: 11px;
    }
    .timing-metric strong {
        color: var(--text);
        font-family: var(--mono);
        font-size: 11px;
        font-variant-numeric: tabular-nums;
    }
    .timing-total strong {
        color: var(--blue);
    }
    .timing-waterfall-section {
        min-height: 0;
    }
    .waterfall {
        display: flex;
        flex-direction: column;
        gap: 2px;
    }
    .text-sm {
        font-size: 11px;
    }
    .text-red {
        color: var(--red);
    }
</style>
