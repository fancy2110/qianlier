<script lang="ts">
    import { onDestroy, onMount } from "svelte";
    import QRCode from "qrcode";
    import { isTauri } from "@tauri-apps/api/core";
    import { i18n } from "$lib/i18n/index.svelte";
    import { toast } from "$lib/stores/toast.svelte";
    import { confirmDialog } from "$lib/stores/confirm.svelte";
    import {
        getTunnelGatewayStatus,
        getLocalLanIp,
        startTunnelGateway,
        stopTunnelGateway,
        revokeTunnelDevice,
        type TunnelGatewayStatus,
    } from "$lib/services/deviceGateway";
    import { invoke } from "$lib/utils/ipc";
    import DeviceConnectionDialog from "$lib/components/DeviceConnectionDialog.svelte";
    import { deviceStatus } from "$lib/stores/deviceStatus.svelte";
    import { settingsStore } from "$lib/stores/settingsStore";
    import {
        designDevices,
        designGatewayPort,
        designHttpPort,
        designLanHost,
        type DesignDevice,
    } from "$lib/fixtures/design/devices";

    const preview = !isTauri();

    let gateway = $state<TunnelGatewayStatus | null>(null);
    let error = $state("");
    let showPairDialog = $state(false);
    let certQr = $state("");
    let timer: ReturnType<typeof setInterval> | undefined;

    // Browser-preview fixture cards (mutated in memory only).
    let previewDevices = $state<DesignDevice[]>(
        designDevices.map((d) => ({ ...d })),
    );

    // Real detected LAN IPv4 in Tauri; preview pins the design address so the
    // QR/cert URL matches the delivered mock.
    let lanHost = $state<string | null>(preview ? designLanHost : null);
    // The QR must point at the port the proxy actually listens on; the user
    // can change it in Settings.
    let httpPort = $state(
        preview ? designHttpPort : (settingsStore.getState().settings.http_port ?? 8080),
    );
    const unsubscribeSettings = preview
        ? () => {}
        : settingsStore.subscribe((state) => {
              httpPort = state.settings.http_port ?? 8080;
          });
    const gatewayPort = designGatewayPort;
    const certUrl = $derived(
        lanHost ? `http://${lanHost}:${httpPort}/cert` : "",
    );

    async function refresh() {
        try {
            gateway = await getTunnelGatewayStatus();
            error = "";
        } catch (cause) {
            if (isTauri()) error = String(cause);
        }
    }

    async function toggleGateway() {
        try {
            const running = ["listening", "pairing", "connected", "starting"].includes(
                gateway?.state ?? "",
            );
            if (running) await stopTunnelGateway();
            else await startTunnelGateway({ host: "0.0.0.0", port: gatewayPort });
            await refresh();
        } catch (cause) {
            toast(String(cause));
        }
    }

    async function revokeDevice(id: string, name: string, sub = "") {
        const ok = await confirmDialog({
            title: i18n.t("dev.discTitle"),
            message: `${name}${sub ? ` · ${sub}` : ""}\n${i18n.t("dev.discMsg")}`,
            confirmText: i18n.t("dev.discOk"),
        });
        if (!ok) return;
        if (preview) {
            previewDevices = previewDevices.map((d) =>
                d.id === id ? { ...d, connected: false } : d,
            );
            toast(i18n.t("dev.tunnelOff"));
            return;
        }
        try {
            await revokeTunnelDevice(id);
            await refresh();
        } catch (cause) {
            toast(String(cause));
        }
    }

    function togglePreviewDevice(device: DesignDevice) {
        previewDevices = previewDevices.map((d) =>
            d.id === device.id ? { ...d, connected: !d.connected } : d,
        );
        toast(
            device.connected
                ? i18n.t("dev.tunnelOff")
                : i18n.t("dev.tunnelOn"),
        );
    }

    async function copyGateway() {
        const text = `${lanHost ?? designLanHost}:${httpPort}`;
        try {
            await navigator.clipboard.writeText(text);
            toast(`${i18n.t("dev.gwCopied")}`);
        } catch {
            toast(text);
        }
    }

    async function downloadCert() {
        if (!isTauri()) {
            if (certUrl) toast(certUrl);
            return;
        }
        try {
            await invoke("copy_cert_to_downloads");
            toast(i18n.t("dev.certSaved"));
        } catch (cause) {
            toast(String(cause));
        }
    }

    function addDevice() {
        if (preview) {
            toast(i18n.t("dev.addTip"));
            return;
        }
        showPairDialog = true;
    }

    const gwRunning = $derived(
        ["listening", "pairing", "connected"].includes(gateway?.state ?? ""),
    );
    const liveDevices = $derived(gateway?.devices ?? []);
    const onlineCount = $derived(
        preview
            ? previewDevices.filter((d) => d.connected).length
            : liveDevices.filter((d) => d.connected).length,
    );
    const deviceTotal = $derived(
        preview ? previewDevices.length : liveDevices.length,
    );

    $effect(() => {
        deviceStatus.setStatus(onlineCount, deviceTotal);
        deviceStatus.gatewayPort = gatewayPort;
        deviceStatus.gatewayHost = "0.0.0.0";
    });

    onMount(() => {
        if (!preview) {
            void refresh();
            timer = setInterval(() => void refresh(), 3000);
            getLocalLanIp()
                .then((ip) => {
                    lanHost = ip;
                })
                .catch(() => {
                    lanHost = null;
                });
        }
    });
    onDestroy(() => {
        timer && clearInterval(timer);
        unsubscribeSettings();
    });

    $effect(() => {
        const url = certUrl;
        if (!url) {
            certQr = "";
            return;
        }
        QRCode.toDataURL(url, {
            width: 192,
            margin: 1,
            color: preview
                ? { dark: "#000000", light: "#ffffff" }
                : { dark: "#16181d", light: "#ffffff" },
        })
            .then((dataUrl) => (certQr = dataUrl))
            .catch(() => (certQr = ""));
    });

    function fmtBytes(n: number): string {
        if (n >= 1_048_576) return `${(n / 1_048_576).toFixed(1)} MB`;
        if (n >= 1024) return `${(n / 1024).toFixed(1)} KB`;
        return `${n} B`;
    }
</script>

<div class="page">
    <div class="page-head">
        <div>
            <h1>{i18n.t("dev.title")}</h1>
            <p>{i18n.t("dev.subtitle")}</p>
        </div>
        <div class="head-actions">
            <button class="tbtn" onclick={copyGateway}>
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                    <rect x="9" y="9" width="11" height="11" rx="2" />
                    <path d="M5 15V5a2 2 0 0 1 2-2h10" />
                </svg>
                <span class="lbl">{i18n.t("dev.copyGw")}</span>
            </button>
            {#if !preview}
                <button class="tbtn" class:primary={!gwRunning} onclick={toggleGateway}>
                    {gwRunning ? i18n.t("dev.stopGw") : i18n.t("dev.startGw")}
                </button>
            {/if}
            <button class="tbtn primary" onclick={addDevice}>
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                    <path d="M12 5v14M5 12h14" />
                </svg>
                <span class="lbl">{i18n.t("dev.add")}</span>
            </button>
        </div>
    </div>

    <div class="page-body">
        {#if error}
            <div class="empty-state" style="margin-bottom:14px">
                <p>{error}</p>
            </div>
        {/if}

        <div class="dev-grid">
            {#if preview}
                {#each previewDevices as d (d.id)}
                    <div class="dev-card">
                        <div class="dev-top">
                            <span class="dev-ico">
                                {#if d.kind === "ios"}
                                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                                        <rect x="7.5" y="3" width="9" height="18" rx="2.4" />
                                        <path d="M11.2 4.6h1.6" />
                                    </svg>
                                {:else if d.kind === "emulator"}
                                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                                        <rect x="3" y="4" width="18" height="14" rx="2" />
                                        <path d="M8 21h8M12 18v3" />
                                    </svg>
                                {:else}
                                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                                        <rect x="7" y="2.5" width="10" height="19" rx="2.2" />
                                        <path d="M11 18.5h2" />
                                    </svg>
                                {/if}
                            </span>
                            <div style="min-width:0">
                                <div class="dev-name">{d.name}</div>
                                <div class="dev-sub">{d.sub}</div>
                            </div>
                            <label class="switch" style="margin-left:auto">
                                <input
                                    type="checkbox"
                                    checked={d.connected}
                                    onchange={() => togglePreviewDevice(d)}
                                />
                                <span class="track"></span>
                            </label>
                        </div>
                        <div class="dev-meta">
                            <div class="dm">
                                <span class="k">{i18n.t("dev.proxy")}</span>
                                <span class="v">{d.proxy}</span>
                            </div>
                            <div class="dm">
                                <span class="k">{i18n.t("dev.ca")}</span>
                                <span class="ca-state {d.caTrusted ? "ok" : "no"}">
                                    <span class="dot"></span>{d.caTrusted
                                        ? i18n.t("dev.caOk")
                                        : i18n.t("dev.caNo")}
                                </span>
                            </div>
                            <div class="dm">
                                <span class="k">{i18n.t("dev.traffic")}</span>
                                <span class="v">{d.traffic}</span>
                            </div>
                            <div class="dm">
                                <span class="k">{i18n.t("dev.requests")}</span>
                                <span class="v">{d.requests}</span>
                            </div>
                        </div>
                        <div class="dev-foot">
                            <button
                                class="tbtn danger"
                                onclick={() => revokeDevice(d.id, d.name, d.sub)}
                            >
                                {i18n.t("dev.disconnect")}
                            </button>
                        </div>
                    </div>
                {/each}
            {:else}
                {#each liveDevices as d (d.deviceId)}
                    <div class="dev-card">
                        <div class="dev-top">
                            <span class="dev-ico">
                                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                                    <rect x="6" y="2" width="12" height="20" rx="2.5" />
                                    <path d="M11 18h2" />
                                </svg>
                            </span>
                            <div style="min-width:0">
                                <div class="dev-name">{d.deviceName}</div>
                                <div class="dev-sub">{d.deviceId}</div>
                            </div>
                            <span class="badge gateway-state" class:ok={d.connected}>
                                {d.connected ? i18n.t("dev.online") : i18n.t("dev.offline")}
                            </span>
                        </div>
                        <div class="dev-meta">
                            <div class="dm">
                                <span class="k">{i18n.t("dev.streams")}</span>
                                <span class="v">{d.activeStreams}</span>
                            </div>
                            <div class="dm">
                                <span class="k">{i18n.t("dev.traffic")}</span>
                                <span class="v">↓{fmtBytes(d.bytesReceived)} ↑{fmtBytes(d.bytesSent)}</span>
                            </div>
                        </div>
                        <div class="dev-foot">
                            <button
                                class="tbtn danger"
                                onclick={() => revokeDevice(d.deviceId, d.deviceName)}
                            >
                                {i18n.t("dev.disconnect")}
                            </button>
                        </div>
                    </div>
                {/each}
                {#if liveDevices.length === 0}
                    <div class="dev-empty">{i18n.t("dev.empty")}</div>
                {/if}
            {/if}
        </div>

        <div class="setup-grid" style="margin-top:22px">
            <div class="panel">
                <div class="panel-head"><h2>{i18n.t("dev.setupWifi")}</h2></div>
                <div style="padding:6px 16px 14px">
                    <ol class="steps">
                        <li><span>{i18n.t("dev.s1")}</span></li>
                        <li>
                            <span>
                                {i18n.t("dev.s2")}
                                <small>{lanHost ? `${lanHost}:${httpPort}` : i18n.t("dev.lanPending")}</small>
                            </span>
                        </li>
                        <li>
                            <span>
                                {i18n.t("dev.s3")}
                                <small>{certUrl || i18n.t("dev.lanPending")}</small>
                            </span>
                        </li>
                        <li><span>{i18n.t("dev.s4")}</span></li>
                        <li><span>{i18n.t("dev.s5")}</span></li>
                        <li><span>{i18n.t("dev.s6")}</span></li>
                    </ol>
                </div>
            </div>
            <div style="display:flex;flex-direction:column;gap:16px">
                <div class="panel">
                    <div class="panel-head"><h2>{i18n.t("dev.cert")}</h2></div>
                    <div style="padding:14px 16px">
                        <div class="cert-box">
                            {#if certQr}
                                <img class="qr" src={certQr} width="96" height="96" alt="CA cert QR" />
                            {/if}
                            <div style="min-width:0">
                                <div class="cert-url">{certUrl || i18n.t("dev.lanPending")}</div>
                                <div style="font-size:11px;color:var(--faint);margin-top:3px">
                                    {i18n.t("dev.certHint")}
                                </div>
                            </div>
                            <button class="tbtn" onclick={downloadCert}>
                                {i18n.t("dev.download")}
                            </button>
                        </div>
                    </div>
                </div>
                <div class="panel">
                    <div class="panel-head"><h2>{i18n.t("dev.emulator")}</h2></div>
                    <div style="padding:14px 16px;display:flex;flex-direction:column;gap:10px">
                        <div class="gw-code">
                            <span><b>Android Emulator</b> — 10.0.2.2:{httpPort}</span>
                            <span>{i18n.t("dev.emuNote")}</span>
                        </div>
                        <div class="gw-code">
                            <span><b>TLS Gateway</b> — 0.0.0.0:{gatewayPort}</span>
                            <span>{i18n.t("dev.gwNote")}</span>
                        </div>
                    </div>
                </div>
            </div>
        </div>
    </div>
</div>

{#if showPairDialog}
    <DeviceConnectionDialog onclose={() => (showPairDialog = false)} />
{/if}
