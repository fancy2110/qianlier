<script lang="ts">
    import { serviceStore } from "$lib/stores/serviceStore";
    import { trafficStore } from "$lib/stores/trafficStore";
    import { i18n } from "$lib/i18n/index.svelte";
    import { toast } from "$lib/stores/toast.svelte";
    import { invoke } from "@tauri-apps/api/core";
    import { onDestroy, onMount } from "svelte";
    import type { SystemProxyStatus } from "$lib/types/settings";
    import { settingsStore } from "$lib/stores/settingsStore";

    let { ondevices }: { ondevices: () => void } = $props();

    let isRunning = $state(serviceStore.getState().isRunning);
    let status = $state(serviceStore.getState().status);
    let harBusy = $state(false);
    let fileInput = $state<HTMLInputElement | null>(null);
    let sysProxyOn = $state(false);
    let sysProxyBusy = $state(false);
    let proxyService = $state("Wi-Fi");

    const unsubService = serviceStore.subscribe((s) => {
        isRunning = s.isRunning;
        status = s.status;
    });

    onMount(async () => {
        try {
            const sp = await invoke<SystemProxyStatus>(
                "get_system_proxy_status",
            );
            sysProxyOn = !!sp.managed;
            if (sp.managed?.service) proxyService = sp.managed.service;
            else if (sp.services.length > 0) proxyService = sp.services[0];
        } catch {
            /* system proxy unavailable on this platform */
        }
    });

    onDestroy(() => {
        unsubService();
        unsubSettings();
    });

    let httpPort = $state(settingsStore.getState().settings.http_port ?? 8080);
    const unsubSettings = settingsStore.subscribe((s) => {
        httpPort = s.settings.http_port ?? 8080;
    });
    const endpoint = $derived(`127.0.0.1:${httpPort}`);
    const transitioning = $derived(
        status === "Starting" || status === "Stopping",
    );

    function toggleCapture() {
        if (transitioning) return;
        if (isRunning) void serviceStore.getState().stop();
        else void serviceStore.getState().start();
    }

    async function exportHar() {
        if (harBusy) return;
        harBusy = true;
        try {
            await trafficStore.getState().exportHar();
        } catch (e) {
            console.error("HAR export failed", e);
        } finally {
            harBusy = false;
        }
    }

    function triggerImport() {
        fileInput?.click();
    }

    async function onImportFile(event: Event) {
        const input = event.currentTarget as HTMLInputElement;
        const file = input.files?.[0];
        input.value = "";
        if (!file) return;
        harBusy = true;
        try {
            const count = await trafficStore
                .getState()
                .importHar(await file.text());
            toast(`Imported ${count} HAR entries`);
        } catch (e) {
            console.error("HAR import failed", e);
        } finally {
            harBusy = false;
        }
    }

    async function toggleSystemProxy() {
        if (sysProxyBusy) return;
        const next = !sysProxyOn;
        sysProxyBusy = true;
        try {
            if (next) {
                await invoke("enable_system_proxy", {
                    service: proxyService,
                });
                toast(i18n.t("sysproxy.toastOn"));
            } else {
                await invoke("disable_system_proxy");
                toast(i18n.t("sysproxy.toastOff"));
            }
            sysProxyOn = next;
        } catch (e) {
            toast(String(e));
        } finally {
            sysProxyBusy = false;
        }
    }

    const capLabel = $derived(
        isRunning ? i18n.t("cap.stop") : i18n.t("cap.start"),
    );
    const capTitle = $derived(
        isRunning ? i18n.t("cap.stopTitle") : i18n.t("cap.startTitle"),
    );
</script>

<div class="toolbar">
    <span class="endpoint">
        <span class="live-dot" class:running={isRunning} aria-hidden="true"></span>
        <span>{isRunning ? i18n.t("status.running") : i18n.t("status.idle")}</span>
        <code>{endpoint}</code>
    </span>

    <div class="toolbar-right">
        <button
            class="tbtn"
            onclick={triggerImport}
            disabled={harBusy}
            title={i18n.t("wb.importHar")}
        >
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                <path d="M12 16V4M7.5 8.5 12 4l4.5 4.5" />
                <path d="M4 16v3.5A1.5 1.5 0 0 0 5.5 21h13a1.5 1.5 0 0 0 1.5-1.5V16" />
            </svg>
            <span class="lbl">{i18n.t("wb.import")}</span>
        </button>
        <button
            class="tbtn"
            onclick={exportHar}
            disabled={harBusy}
            title={i18n.t("wb.exportHar")}
        >
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                <path d="M12 4v12M7.5 11.5 12 16l4.5-4.5" />
                <path d="M4 16v3.5A1.5 1.5 0 0 0 5.5 21h13a1.5 1.5 0 0 0 1.5-1.5V16" />
            </svg>
            <span class="lbl">HAR</span>
        </button>
        <button class="tbtn" onclick={ondevices} title={i18n.t("nav.devices")}>
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                <rect x="7" y="2.5" width="10" height="19" rx="2.2" />
                <path d="M11 18.5h2" />
            </svg>
            <span class="lbl">{i18n.t("nav.devices")}</span>
        </button>

        <span class="tb-sep" aria-hidden="true"></span>

        <label class="sysmini" title={i18n.t("sysproxy.label")}>
            <input
                type="checkbox"
                checked={sysProxyOn}
                disabled={sysProxyBusy}
                onchange={toggleSystemProxy}
            />
            <span class="switch" aria-hidden="true"><span class="track"></span></span>
            <span class="sysmini-label">{i18n.t("sysproxy.short")}</span>
        </label>

        <button
            class="tbtn"
            class:capture-start={!isRunning}
            class:capture-stop={isRunning}
            onclick={toggleCapture}
            title={capTitle}
        >
            {#if transitioning}
                <span class="lbl">…</span>
            {:else if isRunning}
                <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                    <rect x="6.5" y="6.5" width="11" height="11" rx="1.5" />
                </svg>
            {:else}
                <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                    <path d="M8 5.5v13l11-6.5z" />
                </svg>
            {/if}
            <span class="lbl">{capLabel}</span>
        </button>
    </div>

    <input
        bind:this={fileInput}
        type="file"
        accept=".har,application/json"
        style="display:none"
        onchange={onImportFile}
    />
</div>
