<script lang="ts">
    import type { TrafficRecord } from "$lib/types/traffic";

    let {
        record,
        selected = false,
        diffSelected = false,
        hideHost = false,
        onclick,
        oncontextmenu,
    }: {
        record: TrafficRecord;
        selected?: boolean;
        diffSelected?: boolean;
        hideHost?: boolean;
        onclick?: (e: MouseEvent) => void;
        oncontextmenu?: (e: MouseEvent) => void;
    } = $props();

    let host = $derived(record.host || "");
    let path = $derived(record.path || "");
    let sc = $derived(record.statusCode);
    let isTunnel = $derived(
        record.sourceType === "tunnel" || !!record.deviceId,
    );
    let tunnelLabel = $derived(
        record.deviceName || record.deviceId || "device",
    );
    let inspectionLabel = $derived(record.inspectionMode);

    function statusClass(c: number): string {
        if (c >= 200 && c < 300) return "s2";
        if (c >= 300 && c < 400) return "s3";
        if (c >= 400 && c < 500) return "s4";
        if (c >= 500) return "s5";
        return "";
    }
</script>

<button
    class="record-row"
    class:compact={hideHost}
    class:selected
    class:diff-selected={diffSelected}
    onclick={(e) => onclick?.(e)}
    oncontextmenu={(e) => {
        e.preventDefault();
        oncontextmenu?.(e);
    }}
    title={`${host}${path}`}
>
    <span class="record-target">
        {#if !hideHost}
            <span class="host">{host}</span><!--
   -->{/if}<span class="path"
            >{path}</span
        >
        {#if isTunnel}
            <span class="tunnel-badge" title="Tunnel: {tunnelLabel}"
                >📱 {tunnelLabel}</span
            >
        {/if}
        {#if inspectionLabel}
            <span
                class="inspection-badge"
                class:passthrough={inspectionLabel === "tls_passthrough"}
                >{inspectionLabel}</span
            >
        {/if}
    </span>
    <span class="status {sc ? statusClass(sc) : ''}">{sc ?? "—"}</span>
</button>
