<script lang="ts">
    import { onDestroy } from "svelte";
    import { trafficStore } from "$lib/stores/trafficStore";
    import { i18n } from "$lib/i18n/index.svelte";
    import type { TrafficRecord } from "$lib/types/traffic";

    let diffIds = $state(trafficStore.getState().diffIds);
    let records = $state(trafficStore.getState().records);

    const unsubscribe = trafficStore.subscribe((s) => {
        diffIds = s.diffIds;
        records = s.records;
    });
    onDestroy(unsubscribe);

    function parent(id: string | undefined): TrafficRecord | undefined {
        if (!id) return undefined;
        const record = records.find((r) => r.id === id);
        const originId = record?.replay?.originId;
        return originId
            ? (records.find((r) => r.id === originId) ?? record)
            : record;
    }

    const recordA = $derived(parent(diffIds?.[0]));
    // Pending second pick ([id,id]): fall back to the next unrelated record,
    // mirroring the prototype's auto target while the user picks one.
    const recordB = $derived(
        parent(diffIds?.[1] !== diffIds?.[0] ? diffIds?.[1] : fallbackId()),
    );
    const pending = $derived(diffIds !== null && diffIds[0] === diffIds[1]);

    function fallbackId(): string | undefined {
        const first = diffIds?.[0];
        return records.find((r) => r.id !== first && !r.replay)?.id
            ?? records.find((r) => r.id !== first)?.id;
    }

    function label(r: TrafficRecord | undefined, fallback: string): string {
        if (!r) return fallback;
        return `${r.method ?? "GET"} ${r.host ?? ""}${r.path ?? ""}`;
    }

    function formatSize(size: number | undefined): string {
        if (size == null) return "0 B";
        if (size < 1024) return `${size} B`;
        if (size < 1048576) return `${(size / 1024).toFixed(1)} KB`;
        return `${(size / 1048576).toFixed(2)} MB`;
    }

    function statusCell(r: TrafficRecord | undefined): string {
        if (!r) return "—";
        return r.statusCode ? String(r.statusCode) : "101";
    }

    function durationCell(r: TrafficRecord | undefined): string {
        return r?.durationMs ? `${r.durationMs} ms` : "—";
    }

    function tlsCell(r: TrafficRecord | undefined): string {
        return r?.tlsEnabled ? "TLS" : "—";
    }

    function sourceCell(r: TrafficRecord | undefined): string {
        if (!r) return "—";
        return r.sourceType === "tunnel"
            ? `${i18n.t("src.device")}${r.deviceName ?? r.deviceId ?? ""}`
            : i18n.t("src.local");
    }

    interface DiffRow {
        field: string;
        a: string;
        b: string;
        mono: boolean;
        differ: boolean;
    }

    const rows = $derived.by<DiffRow[]>(() => {
        const a = recordA;
        const b = recordB;
        const raw: [string, string, string, boolean][] = [
            ["Status", statusCell(a), statusCell(b), true],
            ["HTTP", a?.protocol ?? "—", b?.protocol ?? "—", true],
            ["Duration", durationCell(a), durationCell(b), true],
            ["Response", formatSize(a?.responseSize), formatSize(b?.responseSize), true],
            ["Request", formatSize(a?.requestSize), formatSize(b?.requestSize), true],
            ["TLS", tlsCell(a), tlsCell(b), true],
            [i18n.t("wb.diffSource"), sourceCell(a), sourceCell(b), false],
        ];
        return raw.map(([field, av, bv, mono]) => ({
            field,
            a: av,
            b: bv,
            mono,
            differ: av !== bv,
        }));
    });

    function exitDiff() {
        trafficStore.getState().clearDiffSelect();
    }
</script>

{#if diffIds}
    <div class="diff-banner">
        {i18n.t("wb.diffBanner")}
        {#if pending}<span class="rp-delta">· {i18n.t("wb.pickSecond")}</span>{/if}
        <button class="hbtn" aria-label="Exit compare" onclick={exitDiff}>
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                <path d="M6 6l12 12M18 6 6 18" />
            </svg>
        </button>
    </div>
    <div class="tab-body">
        <div class="diff-grid">
            <div class="diff-col"><h4>{label(recordA, i18n.t("wb.sessA"))}</h4></div>
            <div class="diff-col"><h4>{label(recordB, i18n.t("wb.sessB"))}</h4></div>
        </div>
        <table class="diff-table">
            <thead>
                <tr>
                    <th>{i18n.t("wb.col.field")}</th>
                    <th>{i18n.t("wb.sessA")}</th>
                    <th>{i18n.t("wb.sessB")}</th>
                </tr>
            </thead>
            <tbody>
                {#each rows as row (row.field)}
                    <tr>
                        <td class="hk">{row.field}</td>
                        <td class={row.mono ? "mono" : ""} style:color={row.differ ? "var(--warn)" : "var(--fg)"}>{row.a}</td>
                        <td class={row.mono ? "mono" : ""} style:color={row.differ ? "var(--warn)" : "var(--fg)"}>{row.b}</td>
                    </tr>
                {/each}
            </tbody>
        </table>
    </div>
{/if}
