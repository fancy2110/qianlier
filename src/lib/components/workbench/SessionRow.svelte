<script lang="ts">
    import type { TrafficRecord } from "$lib/types/traffic";

    let {
        record,
        selected = false,
        diffPick = false,
        onclick,
        oncontextmenu,
        ondblclick,
    }: {
        record: TrafficRecord;
        selected?: boolean;
        diffPick?: boolean;
        onclick?: (e: MouseEvent) => void;
        oncontextmenu?: (e: MouseEvent) => void;
        ondblclick?: (e: MouseEvent) => void;
    } = $props();

    const method = $derived(record.method || "");
    const host = $derived(record.host || "");
    const path = $derived(record.path || "");
    const sc = $derived(record.statusCode ?? 0);
    const isTunnel = $derived(
        record.sourceType === "tunnel" || !!record.deviceId,
    );
    const isGql = $derived(!!record.graphqlOperation);
    const statusClass = $derived(sc >= 100 ? `sc-${Math.floor(sc / 100)}` : "sc-0");
</script>

<button
    class="srow"
    class:selected
    class:diff-pick={diffPick}
    onclick={(e) => onclick?.(e)}
    oncontextmenu={(e) => {
        e.preventDefault();
        oncontextmenu?.(e);
    }}
    ondblclick={(e) => ondblclick?.(e)}
    title={`${host}${path}`}
>
    <span class="mtd {method}">{method || "•"}</span>
    <span class="srow-main">
        <span class="srow-path">
            <span class="ptext">{path || host}</span>
        </span>
        <span class="srow-meta">
            <span class="srow-host">{host}</span>
            {#if isTunnel}
                <span class="srow-badges">
                    <span class="mini-badge tunnel">
                        {record.deviceName || record.deviceId || "device"}
                    </span>
                </span>
            {/if}
            {#if isGql}
                <span class="srow-badges">
                    <span class="mini-badge gql">GQL</span>
                </span>
            {/if}
        </span>
    </span>
    <span class="srow-status {statusClass}">{sc > 0 ? sc : "—"}</span>
</button>
