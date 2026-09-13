<script lang="ts">
    import { serviceStore } from "$lib/stores/serviceStore";
    import { trafficStore } from "$lib/stores/trafficStore";
    import { i18n } from "$lib/i18n/index.svelte";

    function formatBytes(b: number): string {
        if (b === 0) return "0 KB";
        if (b < 1024) return `${b} B`;
        if (b < 1048576) return `${(b / 1024).toFixed(1)} KB`;
        if (b < 1073741824) return `${(b / 1048576).toFixed(1)} MB`;
        return `${(b / 1073741824).toFixed(2)} GB`;
    }

    let recordCount = $state(0);
    let running = $state(false);
    let statusText = $state("");
    let dropped = $state(0);
    let up = $state(0);
    let down = $state(0);

    function refresh(): void {
        const s = serviceStore.getState();
        const t = trafficStore.getState();
        recordCount = t.records.length;
        running = s.isRunning;
        statusText = s.status || "";
        dropped = s.droppedCount;
        let downloadBytes = 0;
        let uploadBytes = 0;
        for (const r of t.records) {
            downloadBytes += r.responseSize ?? 0;
            if (
                r.method &&
                ["POST", "PUT", "PATCH"].includes(r.method.toUpperCase())
            ) {
                uploadBytes += (r.responseSize ?? 0) * 0.15;
            }
        }
        up = Math.round(uploadBytes);
        down = downloadBytes;
    }

    refresh();
    const unsubTraffic = trafficStore.subscribe(() => refresh());
    const unsubService = serviceStore.subscribe(() => refresh());

    import { onDestroy } from "svelte";
    onDestroy(() => {
        unsubTraffic();
        unsubService();
    });

    const upStr = $derived(formatBytes(up));
    const downStr = $derived(formatBytes(down));
</script>

<footer class="statusbar">
    <span class="sb-group">
        <span
            class="live-dot"
            class:running={running}
            aria-hidden="true"
        ></span>
        <span class:sb-ok={running} class:sb-warn={!running && statusText === "Failed"}>
            {running ? i18n.t("status.running") : (statusText || i18n.t("status.idle"))}
        </span>
    </span>
    <span class="sb-sep" aria-hidden="true"></span>
    <span>{i18n.t("status.requests", { n: recordCount })}</span>
    <span class="sb-sep" aria-hidden="true"></span>
    <span>{i18n.t("status.sourceLocal")}</span>
    <div class="sb-right">
        {#if dropped > 0}
            <span class="sb-warn" role="status">Dropped: {dropped}</span>
        {/if}
        <span>↑ {upStr}</span>
        <span>↓ {downStr}</span>
    </div>
</footer>
