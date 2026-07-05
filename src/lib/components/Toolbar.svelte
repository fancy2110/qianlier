<script lang="ts">
    import { serviceStore } from "$lib/stores/serviceStore";
    import { trafficStore } from "$lib/stores/trafficStore";
    import type { NetworkMode } from "$lib/types/traffic";

    import { onMount } from "svelte";

    let { ondevices }: { ondevices: () => void } = $props();

    const modes: { key: NetworkMode; label: string; endpoint: string }[] = [
        { key: "proxy", label: "Proxy", endpoint: "127.0.0.1:8080" },
        { key: "pcap", label: "PCAP", endpoint: "en0 · live capture" },
    ];

    let currentMode = $state<NetworkMode>(serviceStore.getState().currentMode);
    let isRunning = $state(serviceStore.getState().isRunning);
    let status = $state(serviceStore.getState().status);
    let endpoint = $derived(
        modes.find((mode) => mode.key === currentMode)?.endpoint || "",
    );
    let isTransitioning = $derived(
        status === "Starting" || status === "Stopping",
    );
    let actionLabel = $derived.by(() => {
        if (status === "Starting") return "Starting";
        if (status === "Stopping") return "Stopping";
        if (status === "Failed") return "Retry";
        if (isRunning) return "Stop";
        return currentMode === "pcap" ? "PCAP Panel" : "Start";
    });

    onMount(() =>
        serviceStore.subscribe((state) => {
            currentMode = state.currentMode;
            isRunning = state.isRunning;
            status = state.status;
        }),
    );

    function selectMode(mode: NetworkMode) {
        serviceStore.getState().setMode(mode);
        trafficStore.getState().loadRecords();
    }

    function toggleRunning() {
        if (isTransitioning) return;
        if (isRunning) {
            serviceStore.getState().stop();
        } else if (currentMode === "pcap") {
            // PCAP capture starts from the PCAP panel with device selection
            return;
        } else {
            serviceStore.getState().start();
        }
    }
</script>

<div class="toolbar">
    <div class="segmented" aria-label="Capture mode">
        {#each modes as m}
            <button
                class="segment"
                class:active={currentMode === m.key}
                onclick={() => selectMode(m.key)}
            >
                {m.label}
            </button>
        {/each}
    </div>

    <div class="status-pill">
        <span class="live-dot" class:idle={!isRunning}></span>
        <span class="status-endpoint">{endpoint}</span>
    </div>
    <div class="toolbar-spacer"></div>
    <button class="btn" onclick={ondevices} title="Connected devices">
        <span aria-hidden="true">⌁</span>
        Devices
    </button>
    <div class="toolbar-actions">
        <button
            class="btn"
            class:primary={!isRunning}
            disabled={isTransitioning || (currentMode === "pcap" && !isRunning)}
            onclick={toggleRunning}
            title={currentMode === "pcap" && !isRunning
                ? "Select device in PCAP panel first"
                : ""}
        >
            {#if status === "Starting" || status === "Stopping"}
                <span aria-hidden="true">…</span>
            {:else if isRunning}
                <span aria-hidden="true">■</span>
            {:else}
                <span aria-hidden="true">▶</span>
            {/if}
            {actionLabel}
        </button>
    </div>
</div>
