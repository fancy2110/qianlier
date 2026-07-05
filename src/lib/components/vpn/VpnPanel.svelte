<script lang="ts">
    import { onMount, onDestroy } from "svelte";
    import { vpnStore, type VpnStatus } from "$lib/stores/vpnStore";

    let status = $state<VpnStatus | null>(vpnStore.getState().status);
    let loading = $state(vpnStore.getState().loading);
    let error = $state(vpnStore.getState().error);

    const unsubscribe = vpnStore.subscribe((s) => {
        status = s.status;
        loading = s.loading;
        error = s.error;
    });

    onMount(() => {
        vpnStore.getState().startPolling();
    });

    onDestroy(() => {
        unsubscribe();
        vpnStore.getState().stopPolling();
    });
</script>

<div class="mode-panel scrollable">
    <div class="mode-panel-toolbar vpn-monitor-toolbar">
        <span class="eyebrow">System Tunnels</span>
        <span class="count">{status?.interfaces.length ?? 0} detected</span>
        <div class="toolbar-spacer"></div>
        <button
            class="btn btn-sm"
            disabled={loading}
            onclick={() => vpnStore.getState().refresh()}
        >
            {loading ? "Refreshing…" : "Refresh"}
        </button>
    </div>
    {#if loading && !status}
        <div class="empty">Loading VPN status…</div>
    {:else if error && !status}
        <div class="empty text-red">Error: {error}</div>
    {:else}
        {#if status?.interfaces && status.interfaces.length > 0}
            <div class="section-label">Tunnels</div>
            <div class="card-grid">
                {#each status.interfaces as iface}
                    <div class="card">
                        <div class="flex justify-between items-center mb-2">
                            <span class="tunnel-title"
                                >{iface.protocol} · {iface.name}</span
                            >
                            <span
                                class="pill"
                                class:success={iface.status === "Active"}
                                class:muted={iface.status !== "Active"}
                            >
                                {iface.status}
                            </span>
                        </div>
                        <div class="inline-meta">
                            {#if iface.endpoint !== "—"}<span
                                    >Endpoint: {iface.endpoint}</span
                                >{/if}
                            {#if iface.encryption !== "—"}<span
                                    >Encryption: {iface.encryption}</span
                                >{/if}
                            <span>Handshake: {iface.handshake}</span>
                            {#if iface.transfer !== "—"}<span
                                    class="text-[var(--color-green)]"
                                    >Transfer: {iface.transfer}</span
                                >{/if}
                        </div>
                        {#if iface.warning}
                            <div class="danger-text mt-1">{iface.warning}</div>
                        {/if}
                    </div>
                {/each}
            </div>
        {:else}
            <div class="empty vpn-empty">
                No active system VPN tunnels detected.
            </div>
        {/if}
    {/if}
</div>
