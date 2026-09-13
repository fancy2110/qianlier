<script lang="ts">
    import { onMount } from "svelte";
    import { trafficStore } from "$lib/stores/trafficStore";
    import { serviceStore } from "$lib/stores/serviceStore";
    import { themeStore } from "$lib/stores/theme.svelte";
    import { router } from "$lib/stores/router.svelte";
    import { i18n } from "$lib/i18n/index.svelte";
    import AppTitleBar from "$lib/components/shell/AppTitleBar.svelte";
    import AppStatusBar from "$lib/components/shell/AppStatusBar.svelte";
    import NavRail from "$lib/components/shell/NavRail.svelte";
    import ModulePlaceholder from "$lib/components/shell/ModulePlaceholder.svelte";
    import ToastHost from "$lib/components/ui/ToastHost.svelte";
    import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
    import Toolbar from "$lib/components/Toolbar.svelte";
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

    const isAndroid = /Android/i.test(navigator.userAgent);
    let showDevices = $state(false);
    let mode = $state<"proxy" | "pcap">("proxy");
    startupMark("app_module_evaluated");

    onMount(() => {
        const mountStart = startupNow();
        startupMark("app_on_mount_start", mountStart);
        themeStore.init();
        i18n.reflectDocument();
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
            stopModeProxy();
            stopModePcap();
            stopStart();
            stopStop();
            stopService();
        };
    });

    // Keep rail route and service capture mode in sync (proxy <-> pcap).
    $effect(() => {
        const current = router.route;
        if (current === "proxy" || current === "pcap") {
            const want = current === "pcap" ? "pcap" : "proxy";
            if (serviceStore.getState().currentMode !== want && !isAndroid) {
                void serviceStore.getState().setMode(want);
            }
        }
    });

    const placeholders = {
        breakpoints: { title: i18n.t("nav.breakpoints") },
        rewrite: { title: i18n.t("nav.rewrite") },
        scripts: { title: i18n.t("nav.scripts") },
        devices: { title: i18n.t("nav.devices") },
    };
</script>

{#if isAndroid}
    <AndroidTunnelDemo />
{:else}
    <div class="app">
        <AppTitleBar />
        <div class="shell">
            <NavRail />
            <div class="route-host">
                {#if router.route === "proxy" || router.route === "pcap"}
                    <Toolbar ondevices={() => (showDevices = true)} />
                    <div class="route-content">
                        {#if router.route === "pcap" || mode === "pcap"}
                            <PcapPanel />
                        {:else}
                            <ProxyPanel />
                        {/if}
                    </div>
                {:else if router.route === "settings"}
                    <SettingsPage onclose={() => router.goto("proxy")} />
                {:else if router.route === "breakpoints"}
                    <ModulePlaceholder {...placeholders.breakpoints} />
                {:else if router.route === "rewrite"}
                    <ModulePlaceholder {...placeholders.rewrite} />
                {:else if router.route === "scripts"}
                    <ModulePlaceholder {...placeholders.scripts} />
                {:else if router.route === "devices"}
                    <ModulePlaceholder {...placeholders.devices} />
                {/if}
            </div>
        </div>
        <AppStatusBar />

        {#if showDevices}
            <DeviceConnectionDialog onclose={() => (showDevices = false)} />
        {/if}
        <BreakpointDialog />
        <ConfirmDialog />
        <ToastHost />
    </div>
{/if}

<style>
    .route-content {
        flex: 1;
        min-height: 0;
        display: flex;
        flex-direction: column;
        overflow: hidden;
    }
</style>
