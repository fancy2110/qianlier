<script lang="ts">
    import { serviceStore } from "$lib/stores/serviceStore";
    import { trafficStore } from "$lib/stores/trafficStore";
    import { i18n } from "$lib/i18n/index.svelte";
    import { toast } from "$lib/stores/toast.svelte";
    import { invoke } from "@tauri-apps/api/core";
    import { onDestroy } from "svelte";
    import { settingsStore } from "$lib/stores/settingsStore";
    import { systemProxy } from "$lib/stores/systemProxy.svelte";
    import DevicePicker from "./DevicePicker.svelte";
    import ScopePicker from "./ScopePicker.svelte";

    let isRunning = $state(serviceStore.getState().isRunning);
    let status = $state(serviceStore.getState().status);
    let harBusy = $state(false);
    let fileInput = $state<HTMLInputElement | null>(null);

    const unsubService = serviceStore.subscribe((s) => {
        isRunning = s.isRunning;
        status = s.status;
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
        const next = !systemProxy.managed;
        try {
            await systemProxy.setManaged(next);
            toast(
                next
                    ? i18n.t("sysproxy.toastOn", { endpoint: systemProxy.endpoint })
                    : i18n.t("sysproxy.toastOff"),
            );
        } catch (e) {
            toast(String(e));
        }
    }

    const sysProxyTitle = $derived(
        systemProxy.managed
            ? i18n.t("sysproxy.on", { endpoint: systemProxy.endpoint })
            : i18n.t("sysproxy.off"),
    );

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
    <DevicePicker />
    <ScopePicker />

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
        <span class="tb-sep" aria-hidden="true"></span>

        <label class="sysmini" title={sysProxyTitle}>
            <span class="switch">
                <input
                    type="checkbox"
                    checked={systemProxy.managed}
                    disabled={systemProxy.busy}
                    onchange={toggleSystemProxy}
                    aria-label={i18n.t("sysproxy.label")}
                />
                <span class="track"></span>
            </span>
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
