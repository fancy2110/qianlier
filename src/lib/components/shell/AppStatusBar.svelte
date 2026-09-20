<script lang="ts">
    import { serviceStore } from "$lib/stores/serviceStore";
    import { trafficStore } from "$lib/stores/trafficStore";
    import { settingsStore } from "$lib/stores/settingsStore";
    import { router } from "$lib/stores/router.svelte";
    import { deviceStatus } from "$lib/stores/deviceStatus.svelte";
    import { captureStatus } from "$lib/stores/captureStatus.svelte";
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
    let down = $state(0);
    let up = $state(0);
    let tunnelPresent = $state(false);
    let activeRuleCount = $state(0);

    function refresh(): void {
        const s = serviceStore.getState();
        const t = trafficStore.getState();
        const visible = t.records.filter((r) => !r.replay);
        recordCount = visible.length;
        running = s.isRunning;
        statusText = s.status || "";
        dropped = s.droppedCount;
        let downloadBytes = 0;
        let uploadBytes = 0;
        for (const r of visible) {
            downloadBytes += r.responseSize ?? 0;
            uploadBytes += r.requestSize ?? 0;
        }
        down = downloadBytes;
        up = uploadBytes;
        tunnelPresent = visible.some((r) => r.sourceType === "tunnel");
        const settings = settingsStore.getState().settings;
        // Rewrite-chain count excludes breakpoint rules (shown on their own
        // page): map + rewrite + dns + preview throttle. Prototype shows 5.
        activeRuleCount =
            settings.map_rules.filter((r) => r.enabled).length +
            settings.rewrite_rules.filter((r) => r.enabled).length +
            settings.dns_spoof_rules.filter((r) => r.enabled).length;
    }

    refresh();
    const unsubTraffic = trafficStore.subscribe(() => refresh());
    const unsubService = serviceStore.subscribe(() => refresh());
    const unsubSettings = settingsStore.subscribe(() => refresh());

    import { onDestroy } from "svelte";
    onDestroy(() => {
        unsubTraffic();
        unsubService();
        unsubSettings();
    });

    const downStr = $derived(formatBytes(down));
    const route = $derived(router.route);
</script>

<footer class="statusbar">
    {#if route === "breakpoints"}
        <span class="sb-group">
            <span class="live-dot running" aria-hidden="true"></span>
            <span class="sb-ok">{i18n.t("bp.armed")}</span>
        </span>
        <span class="sb-sep" aria-hidden="true"></span>
        <span>{i18n.t("bp.pipelineNote")}</span>
    {:else if route === "rewrite"}
        <span class="sb-group">
            <span class="live-dot" class:running={activeRuleCount > 0} aria-hidden="true"></span>
            <span class:sb-ok={activeRuleCount > 0}>
                {i18n.t("rw.onCount", { n: activeRuleCount })}
            </span>
        </span>
        <span class="sb-sep" aria-hidden="true"></span>
        <span>{i18n.t("rw.scope")}</span>
    {:else if route === "devices"}
        <span class="sb-group">
            <span
                class="live-dot"
                class:running={deviceStatus.online > 0}
                aria-hidden="true"
            ></span>
            <span class:sb-ok={deviceStatus.online > 0}>
                {i18n.t("dev.sb", {
                    on: deviceStatus.online,
                    n: deviceStatus.total,
                })}
            </span>
        </span>
        <span class="sb-sep" aria-hidden="true"></span>
        <span>{i18n.t("dev.gateway", {
            port: deviceStatus.gatewayPort,
            host: deviceStatus.gatewayHost,
        })}</span>
    {:else if route === "capture"}
        <span class="sb-group">
            <span
                class="live-dot"
                class:running={captureStatus.running}
                aria-hidden="true"
            ></span>
            <span class:sb-ok={captureStatus.running} class:sb-warn={!captureStatus.running && statusText === "Failed"}>
                {captureStatus.running ? i18n.t("capture.running") : i18n.t("capture.idle")}
            </span>
        </span>
        {#if captureStatus.iface}
            <span class="sb-sep" aria-hidden="true"></span>
            <span class="mono">{captureStatus.iface}</span>
        {/if}
        <span class="sb-sep" aria-hidden="true"></span>
        <span>{captureStatus.filter || i18n.t("capture.noFilter")}</span>
        {#if captureStatus.selectedNo != null}
            <div class="sb-right">
                <span>{i18n.t("capture.sel", { n: captureStatus.selectedNo })}</span>
            </div>
        {/if}
    {:else if route === "settings"}
        <span>{i18n.t("set.foot")}</span>
        <span class="sb-sep" aria-hidden="true"></span>
        <span class="mono">~/Library/Application Support/Qianlier/config.toml</span>
    {:else}
        <span class="sb-group">
            <span
                class="live-dot"
                class:running={running}
                aria-hidden="true"
            ></span>
            <span class:sb-ok={running} class:sb-warn={!running && statusText === "Failed"}>
                {running
                    ? i18n.t("status.running")
                    : (statusText || i18n.t("status.idle"))}
            </span>
        </span>
        <span class="sb-sep" aria-hidden="true"></span>
        <span>{i18n.t("status.requests", { n: recordCount })}</span>
        <span class="sb-sep" aria-hidden="true"></span>
        <span>{tunnelPresent ? i18n.t("wb.srcTunnel") : i18n.t("status.sourceLocal")}</span>
        <div class="sb-right">
            {#if dropped > 0}
                <span class="sb-warn" role="status">Dropped: {dropped}</span>
            {/if}
            <span>↑ {formatBytes(up)}</span>
            <span>↓ {downStr}</span>
        </div>
    {/if}
</footer>
