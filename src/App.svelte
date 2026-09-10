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
    import { startupMark, startupNow } from "$lib/utils/startupPerf";

    type Mode = "proxy" | "pcap";
    let mode: Mode = $state("proxy");
    let showSettings = $state(false);
    let showDevices = $state(false);
    const isAndroid = /Android/i.test(navigator.userAgent);
    startupMark("app_module_evaluated");

    onMount(() => {
        const mountStart = startupNow();
        startupMark("app_on_mount_start", mountStart);
        if (isAndroid) return;
        if (serviceStore.getState().currentMode === "vpn") {
            void serviceStore.getState().setMode("proxy");
        }
        const trafficStart = startupNow();
        trafficStore
            .getState()
            .startListening()
            .finally(() =>
                startupMark("traffic_start_listening_returned", trafficStart),
            );
        const serviceStart = startupNow();
        serviceStore
            .getState()
            .startListening()
            .finally(() =>
                startupMark("service_start_listening_returned", serviceStart),
            );
        let stopBridge: (() => void) | undefined;
        const bridgeStart = startupNow();
        startAppCommandBridge().then((stop) => {
            stopBridge = stop;
            startupMark("app_command_bridge_ready", bridgeStart);
        });
        const stopEscape = onAppCommand("escape", () => (showSettings = false));

        const stopModeProxy = onAppCommand("mode-proxy", () =>
            serviceStore.getState().setMode("proxy"),
        );
        const stopModePcap = onAppCommand("mode-pcap", () =>
            serviceStore.getState().setMode("pcap"),
        );
        const stopStart = onAppCommand("tray-action-start", () => {
            if (!serviceStore.getState().isRunning)
                void serviceStore.getState().start();
        });
        const stopStop = onAppCommand("tray-action-stop", () => {
            if (serviceStore.getState().isRunning)
                void serviceStore.getState().stop();
        });

        const stopService = serviceStore.subscribe((s) => {
            mode = s.currentMode === "pcap" ? "pcap" : "proxy";
        });
        startupMark("app_on_mount_complete", mountStart);
        return () => {
            stopBridge?.();
            stopEscape();
            stopModeProxy();
            stopModePcap();
            stopStart();
            stopStop();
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
