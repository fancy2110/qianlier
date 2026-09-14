<script lang="ts">
    import { detailStore } from "$lib/stores/detailStore.svelte";
    import { i18n } from "$lib/i18n/index.svelte";
    import type { ProxyTrafficDetail, TimingRecord } from "$lib/types/traffic";

    const record = $derived(detailStore.record);
    const detail = $derived(detailStore.detail as ProxyTrafficDetail | null);
    const timing = $derived(detail?.timing ?? null);
    const totalMs = $derived(record?.durationMs ?? timing?.total_duration_ms ?? 0);

    interface Phase {
        key: string;
        label: string;
        ms: number;
    }

    function phaseDurations(t: TimingRecord): Phase[] {
        const start = t.start_time;
        const dns = t.dns_end ? Math.max(0, t.dns_end - start) : 0;
        const tcp =
            t.connect_end && t.dns_end
                ? Math.max(0, t.connect_end - t.dns_end)
                : 0;
        const tls =
            t.tls_end && t.connect_end
                ? Math.max(0, t.tls_end - t.connect_end)
                : 0;
        const requestEnd = Math.max(t.tls_end ?? t.connect_end ?? start, start);
        const responseStart =
            t.response_time ?? (t.end_time !== null ? t.end_time : start);
        const ttfb = Math.max(0, responseStart - requestEnd);
        const dl =
            t.end_time !== null
                ? Math.max(0, t.end_time - responseStart)
                : 0;
        return [
            { key: "dns", label: "DNS", ms: dns },
            { key: "tcp", label: "Connect", ms: tcp },
            { key: "tls", label: "TLS", ms: tls },
            { key: "ttfb", label: "TTFB", ms: ttfb },
            { key: "dl", label: "Download", ms: dl },
        ];
    }

    const phases = $derived(timing ? phaseDurations(timing) : []);
    const sumMs = $derived(phases.reduce((n, p) => n + p.ms, 0));
    const scaleTotal = $derived(Math.max(sumMs, 1));

    interface Bar extends Phase {
        left: string;
        width: string;
    }
    let bars = $derived.by<Bar[]>(() => {
        let cursor = 0;
        return phases.map((phase) => {
            const left = (cursor / scaleTotal) * 100;
            const width = Math.max((phase.ms / scaleTotal) * 100, 0.6);
            cursor += phase.ms;
            return { ...phase, left: left.toFixed(2), width: width.toFixed(2) };
        });
    });
</script>

{#if !totalMs}
    <div class="empty-state">
        <p>{i18n.t("wb.timingLongConn")}</p>
    </div>
{:else if timing}
    <div class="timing-summary">
        <div class="tm total">
            <span>Total</span><strong>{totalMs} ms</strong>
        </div>
        {#each phases as phase (phase.key)}
            <div class="tm">
                <span>{phase.label}</span>
                <strong>{phase.ms || "—"}</strong>
            </div>
        {/each}
    </div>

    <div class="dsec">
        <h3>Waterfall</h3>
        <div class="waterfall">
            {#each bars as bar (bar.key)}
                <div class="wf-row">
                    <span class="wf-label">{bar.label}</span>
                    <div class="wf-track">
                        <div
                            class="wf-bar {bar.key}"
                            style={`margin-left:${bar.left}%;width:${bar.width}%`}
                        ></div>
                    </div>
                    <span class="wf-dur">{bar.ms} ms</span>
                </div>
            {/each}
        </div>
    </div>
{/if}
