<script lang="ts">
    import { onDestroy, onMount, type Component } from "svelte";
    import { isTauri } from "@tauri-apps/api/core";
    import { trafficStore } from "$lib/stores/trafficStore";
    import { serviceStore } from "$lib/stores/serviceStore";
    import { certNotice } from "$lib/stores/certNotice.svelte";
    import { settingsStore } from "$lib/stores/settingsStore";
    import { sslProxying } from "$lib/stores/sslProxying.svelte";
    import { themeStore } from "$lib/stores/theme.svelte";
    import { router } from "$lib/stores/router.svelte";
    import { i18n } from "$lib/i18n/index.svelte";
    import AppTitleBar from "$lib/components/shell/AppTitleBar.svelte";
    import AppStatusBar from "$lib/components/shell/AppStatusBar.svelte";
    import NavRail from "$lib/components/shell/NavRail.svelte";
    import ToastHost from "$lib/components/ui/ToastHost.svelte";
    import CertNoticeHost from "$lib/components/ui/CertNoticeHost.svelte";
    import ConfirmDialog from "$lib/components/ui/ConfirmDialog.svelte";
    import PerfOverlay from "$lib/components/ui/PerfOverlay.svelte";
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
        capture: () => import("$lib/components/workbench/CaptureRoute.svelte"),
        settings: () => import("$lib/components/workbench/SettingsRoute.svelte"),
        breakpoints: () =>
            import("$lib/components/workbench/BreakpointsRoute.svelte"),
        rewrite: () => import("$lib/components/workbench/RewriteRoute.svelte"),
        scripts: () => import("$lib/components/workbench/ScriptsRoute.svelte"),
        devices: () => import("$lib/components/workbench/DevicesRoute.svelte"),
    } as const;
    let routeComponent = $state<Record<string, Component>>({});

    const isAndroid = /Android/i.test(navigator.userAgent);
    let mode = $state<"proxy" | "capture">("proxy");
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
        // Load persisted rules/preferences (browser preview seeds the design
        // corpus; Tauri loads the real config via the get_settings command).
        void settingsStore.getState().loadSettings();
        // Proactively warn when HTTPS inspection is on but the root CA is not
        // trusted (browsers fail closed without emitting any TLS alert).
        let lastSslProxying: boolean | undefined;
        let lastHostsKey: string | undefined;
        const unsubSettings = settingsStore.subscribe((state) => {
            if (!state.loading) {
                const hostsKey = state.settings.ssl_proxying_hosts.join("\u0000");
                if (hostsKey !== lastHostsKey) {
                    lastHostsKey = hostsKey;
                    sslProxying.seed(state.settings.ssl_proxying_hosts);
                }
            }
            if (state.loading || state.settings.ssl_proxying_enabled === lastSslProxying) {
                return;
            }
            lastSslProxying = state.settings.ssl_proxying_enabled;
            void certNotice.checkCaTrust(state.settings.ssl_proxying_enabled);
        });
        onDestroy(() => unsubSettings());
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
        void certNotice.startListening();
        let stopBridge: (() => void) | undefined;
        const bridgeStart = startupNow();
        startAppCommandBridge().then((stop) => {
            stopBridge = stop;
            startupMark("app_command_bridge_ready", bridgeStart);
        });

        const stopModeProxy = onAppCommand("mode-proxy", () =>
            serviceStore.getState().setMode("proxy"),
        );
        const stopModeCapture = onAppCommand("mode-capture", () =>
            serviceStore.getState().setMode("capture"),
        );
        const stopStart = onAppCommand("tray-action-start", () => {
            if (!serviceStore.getState().isRunning)
                void serviceStore.getState().start();
        });
        const stopStop = onAppCommand("tray-action-stop", () => {
            if (serviceStore.getState().isRunning)
                void serviceStore.getState().stop();
        });
        const stopToggleCapture = onAppCommand("toggle-capture", () => {
            const service = serviceStore.getState();
            if (service.isRunning) void service.stop();
            else void service.start();
        });
        const stopCertGuide = onAppCommand("cert-guide", () => {
            router.goto("settings");
        });
        const stopToggleTheme = onAppCommand("toggle-theme", () => {
            themeStore.toggle();
        });

        const stopService = serviceStore.subscribe((s) => {
            mode = s.currentMode === "capture" ? "capture" : "proxy";
        });
        startupMark("app_on_mount_complete", mountStart);
        markShellReady();
        return () => {
            stopBridge?.();
            stopModeProxy();
            stopModeCapture();
            stopStart();
            stopStop();
            stopToggleCapture();
            stopCertGuide();
            stopToggleTheme();
            stopService();
            unsubRecordsReady?.();
        };
    });

    // Browser preview keeps bilingual design corpus names in sync with the
    // active language (no-op in Tauri).
    $effect(() => {
        const lang = i18n.lang;
        settingsStore.getState().reseedPreview(lang);
    });

    // Keep rail route and service capture mode in sync (proxy <-> capture).
    $effect(() => {
        const current = router.route;
        if (current === "proxy" || current === "capture") {
            const want = current === "capture" ? "capture" : "proxy";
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
                {#if routeComponent[router.route]}
                    {@const CurrentRoute = routeComponent[router.route]}
                    <CurrentRoute />
                {/if}
            </div>
        </div>
        {#if router.route !== "scripts"}
            <AppStatusBar />
        {/if}

        <BreakpointDialog />
        <ConfirmDialog />
        <ToastHost />
        <PerfOverlay />
        <CertNoticeHost />
    </div>
{/if}
