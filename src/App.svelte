<script lang="ts">
    import { onMount, type Component } from "svelte";
    import { isTauri } from "@tauri-apps/api/core";
    import { trafficStore } from "$lib/stores/trafficStore";
    import { serviceStore } from "$lib/stores/serviceStore";
    import { themeStore } from "$lib/stores/theme.svelte";
    import { router } from "$lib/stores/router.svelte";
    import { i18n } from "$lib/i18n/index.svelte";
    import AppTitleBar from "$lib/components/shell/AppTitleBar.svelte";
    import AppStatusBar from "$lib/components/shell/AppStatusBar.svelte";
    import NavRail from "$lib/components/shell/NavRail.svelte";
    import ToastHost from "$lib/components/ui/ToastHost.svelte";
    import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
    import DeviceConnectionDialog from "$lib/components/DeviceConnectionDialog.svelte";
    import BreakpointDialog from "$lib/components/BreakpointDialog.svelte";
    import AndroidTunnelDemo from "$lib/components/mobile/AndroidTunnelDemo.svelte";
    import {
        onAppCommand,
        startAppCommandBridge,
    } from "$lib/services/appCommands";
    import { startupMark, startupNow } from "$lib/utils/startupPerf";
    import { markRecordsReady, markShellReady } from "$lib/utils/splash";

    // Route views are code-split: only the initial proxy workbench is part of
    // the entry chunk; each other route loads its chunk on first navigation.
    const routeModules = {
        proxy: () => import("$lib/components/workbench/WorkbenchRoute.svelte"),
        pcap: () => import("$lib/components/workbench/PcapRoute.svelte"),
        settings: () => import("$lib/components/workbench/SettingsRoute.svelte"),
        breakpoints: () =>
            import("$lib/components/workbench/BreakpointsRoute.svelte"),
        rewrite: () => import("$lib/components/workbench/RewriteRoute.svelte"),
        scripts: () => import("$lib/components/workbench/ScriptsRoute.svelte"),
        devices: () => import("$lib/components/workbench/DevicesRoute.svelte"),
    } as const;
    let routeComponent = $state<Record<string, Component>>({});

    const isAndroid = /Android/i.test(navigator.userAgent);
    let showDevices = $state(false);
    let mode = $state<"proxy" | "pcap">("proxy");
    let unsubRecordsReady: (() => void) | undefined;
    startupMark("app_module_evaluated");

    // Load the initial route chunk (and any later navigated one) on demand.
    $effect(() => {
        const name = router.route;
        if (name in routeModules && !(name in routeComponent)) {
            routeModules[name as keyof typeof routeModules]().then((mod) => {
                routeComponent[name] = mod.default as Component;
            });
        }
    });

    onMount(() => {
        const mountStart = startupNow();
        startupMark("app_on_mount_start", mountStart);
        themeStore.init();
        i18n.reflectDocument();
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
            .finally(() => {
                startupMark("traffic_start_listening_returned", trafficStart);
            });
        // The store fires loadRecords without awaiting; the splash waits for
        // that first load (success or fallback) via this store callback.
        unsubRecordsReady = trafficStore.subscribe((state) => {
            if (state.recordsLoaded) markRecordsReady();
        });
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
        markShellReady();
        return () => {
            stopBridge?.();
            stopModeProxy();
            stopModePcap();
            stopStart();
            stopStop();
            stopService();
            unsubRecordsReady?.();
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

</script>

{#if isAndroid}
    <AndroidTunnelDemo />
{:else}
    <div class="app">
        <AppTitleBar />
        <div class="shell">
            <NavRail />
            <div class="route-host">
                {#if routeComponent[router.route]}
                    {@const CurrentRoute = routeComponent[router.route]}
                    {#if router.route === "proxy"}
                        <CurrentRoute
                            ondevices={() => (showDevices = true)}
                        />
                    {:else}
                        <CurrentRoute />
                    {/if}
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
