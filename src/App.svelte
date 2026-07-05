<script lang="ts">
    import { onMount } from "svelte";
    import { trafficStore } from "$lib/stores/trafficStore";
    import { serviceStore } from "$lib/stores/serviceStore";
    import TitleBar from "$lib/components/TitleBar.svelte";
    import Toolbar from "$lib/components/Toolbar.svelte";
    import StatusBar from "$lib/components/StatusBar.svelte";
    import ProxyPanel from "$lib/components/proxy/ProxyPanel.svelte";
    import PcapPanel from "$lib/components/pcap/PcapPanel.svelte";
    import DeviceConnectionDialog from "$lib/components/DeviceConnectionDialog.svelte";
    import SettingsPage from "$lib/components/SettingsPage.svelte";
    import BreakpointDialog from "$lib/components/BreakpointDialog.svelte";
    import AndroidTunnelDemo from "$lib/components/mobile/AndroidTunnelDemo.svelte";
    import {
        onAppCommand,
        startAppCommandBridge,
    } from "$lib/services/appCommands";

    type Mode = "proxy" | "pcap";
    let mode: Mode = $state("proxy");
    let showSettings = $state(false);
    let showDevices = $state(false);
    const isAndroid = /Android/i.test(navigator.userAgent);

    onMount(() => {
        if (isAndroid) return;
        if (serviceStore.getState().currentMode === "vpn") {
            void serviceStore.getState().setMode("proxy");
        }
        trafficStore.getState().startListening();
        serviceStore.getState().startListening();
        let stopBridge: (() => void) | undefined;
        startAppCommandBridge().then((stop) => (stopBridge = stop));
        const stopEscape = onAppCommand("escape", () => (showSettings = false));

        const stopService = serviceStore.subscribe((s) => {
            mode = s.currentMode === "pcap" ? "pcap" : "proxy";
        });
        return () => {
            stopBridge?.();
            stopEscape();
            stopService();
        };
    });
</script>

{#if isAndroid}
    <AndroidTunnelDemo />
{:else}
    <div class="flex flex-col h-screen bg-[var(--color-bg)]">
        <TitleBar onsettings={() => (showSettings = true)} />
        <Toolbar ondevices={() => (showDevices = true)} />
        <main class="flex-1 overflow-hidden">
            {#if mode === "proxy"}
                <ProxyPanel />
            {:else if mode === "pcap"}
                <PcapPanel />
            {/if}
        </main>
        <StatusBar />

        {#if showSettings}
            <SettingsPage onclose={() => (showSettings = false)} />
        {/if}
        {#if showDevices}
            <DeviceConnectionDialog onclose={() => (showDevices = false)} />
        {/if}
        <BreakpointDialog />
    </div>
{/if}
