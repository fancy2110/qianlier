<script lang="ts">
    import { onMount } from "svelte";
    import { isTauri } from "@tauri-apps/api/core";
    import { trafficStore } from "$lib/stores/trafficStore";
    import { serviceStore } from "$lib/stores/serviceStore";
    import { settingsStore } from "$lib/stores/settingsStore";
    import { themeStore } from "$lib/stores/theme.svelte";
    import { router } from "$lib/stores/router.svelte";
    import { i18n } from "$lib/i18n/index.svelte";
    import AppTitleBar from "$lib/components/shell/AppTitleBar.svelte";
    import AppStatusBar from "$lib/components/shell/AppStatusBar.svelte";
    import NavRail from "$lib/components/shell/NavRail.svelte";
    import ToastHost from "$lib/components/ui/ToastHost.svelte";
    import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
    import WorkbenchRoute from "$lib/components/workbench/WorkbenchRoute.svelte";
    import BreakpointsRoute from "$lib/components/workbench/BreakpointsRoute.svelte";
    import RewriteRoute from "$lib/components/workbench/RewriteRoute.svelte";
    import ScriptsRoute from "$lib/components/workbench/ScriptsRoute.svelte";
    import DevicesRoute from "$lib/components/workbench/DevicesRoute.svelte";
    import PcapRoute from "$lib/components/workbench/PcapRoute.svelte";
    import DeviceConnectionDialog from "$lib/components/DeviceConnectionDialog.svelte";
    import SettingsRoute from "$lib/components/workbench/SettingsRoute.svelte";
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
        // Load persisted rules/preferences (browser preview seeds the design
        // corpus; Tauri loads the real config via the get_settings command).
        void settingsStore.getState().loadSettings();
        // Hide the prototype's decorative traffic lights inside the real
        // native window; macOS shows its own via titleBarStyle "Overlay".
        document.documentElement.classList.toggle("tauri", isTauri());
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

    // Browser preview keeps bilingual design corpus names in sync with the
    // active language (no-op in Tauri).
    $effect(() => {
        const lang = i18n.lang;
        settingsStore.getState().reseedPreview(lang);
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

</script>

{#if isAndroid}
    <AndroidTunnelDemo />
{:else}
    <div class="app" class:no-statusbar={router.route === "scripts"}>
        <AppTitleBar />
        <div class="shell">
            <NavRail />
            <div class="route-host">
                {#if router.route === "proxy"}
                    <WorkbenchRoute ondevices={() => (showDevices = true)} />
                {:else if router.route === "pcap"}
                    <PcapRoute />
                {:else if router.route === "settings"}
                    <SettingsRoute />
                {:else if router.route === "breakpoints"}
                    <BreakpointsRoute />
                {:else if router.route === "rewrite"}
                    <RewriteRoute />
                {:else if router.route === "scripts"}
                    <ScriptsRoute />
                {:else if router.route === "devices"}
                    <DevicesRoute />
                {/if}
            </div>
        </div>
        {#if router.route !== "scripts"}
            <AppStatusBar />
        {/if}

        {#if showDevices}
            <DeviceConnectionDialog onclose={() => (showDevices = false)} />
        {/if}
        <BreakpointDialog />
        <ConfirmDialog />
        <ToastHost />
    </div>
{/if}
