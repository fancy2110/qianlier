<script lang="ts">
    import { serviceStore } from "$lib/stores/serviceStore";
    import { trafficStore } from "$lib/stores/trafficStore";

    interface TrafficStats {
        uploadBytes: number;
        downloadBytes: number;
    }

    // Derive traffic stats from all records
    function computeStats(): TrafficStats {
        const records = trafficStore.getState().records;
        let downloadBytes = 0;
        let uploadBytes = 0;
        for (const r of records) {
            downloadBytes += r.responseSize ?? 0;
            // Estimate upload for write methods (POST/PUT/PATCH) as ~10% of response
            if (
                r.method &&
                ["POST", "PUT", "PATCH"].includes(r.method.toUpperCase())
            ) {
                uploadBytes += (r.responseSize ?? 0) * 0.15;
            }
        }
        return { uploadBytes: Math.round(uploadBytes), downloadBytes };
    }

    function formatBytes(b: number): string {
        if (b === 0) return "0B";
        if (b < 1024) return `${b}B`;
        if (b < 1048576) return `${(b / 1024).toFixed(1)}KB`;
        if (b < 1073741824) return `${(b / 1048576).toFixed(1)}MB`;
        return `${(b / 1073741824).toFixed(2)}GB`;
    }

    let recordCount = $state(0);
    let statusText = $state("Idle");
    let dotColor = $state("var(--color-text-dim)");
    let dropped = $state(0);
    let traffic = $state<TrafficStats>({ uploadBytes: 0, downloadBytes: 0 });

    const statusColor: Record<string, string> = {
        Running: "var(--color-green)",
        Starting: "var(--color-amber)",
        Stopping: "var(--color-amber)",
        Failed: "var(--color-red)",
        Idle: "var(--color-text-dim)",
    };

    function refresh() {
        const s = serviceStore.getState();
        const t = trafficStore.getState();

        recordCount = t.records.length;
        statusText = s.status || "Idle";
        dotColor = statusColor[statusText] || "var(--color-text-dim)";
        dropped = s.droppedCount;
        traffic = computeStats();
    }

    // Initial refresh
    refresh();

    // Subscribe to both stores
    const unsub1 = trafficStore.subscribe(() => refresh());
    const unsub2 = serviceStore.subscribe(() => refresh());

    import { onDestroy } from "svelte";
    onDestroy(() => {
        unsub1();
        unsub2();
    });

    let countStr = $derived(
        recordCount === 0
            ? "0 requests"
            : recordCount === 1
              ? "1 request"
              : `${recordCount} requests`,
    );
    let upStr = $derived(formatBytes(traffic.uploadBytes));
    let downStr = $derived(formatBytes(traffic.downloadBytes));
</script>

<div class="statusbar">
    <div class="statusbar-left">
        <span class="live-dot" style="background:{dotColor}"></span>
        <span class="font-medium" style="color:{dotColor}">{statusText}</span>
        <span class="statusbar-separator" aria-hidden="true"></span>
        <span>{countStr}</span>
    </div>
    <div class="statusbar-right">
        {#if dropped > 0}
            <span class="status warn" role="status">Dropped: {dropped}</span>
        {/if}
        <span class="statusbar-transfer">↑ {upStr} ↓ {downStr}</span>
    </div>
</div>
