<script lang="ts">
    import { onDestroy, onMount } from "svelte";
    import QRCode from "qrcode";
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
    import { invoke, isTauri } from "@tauri-apps/api/core";
    import DeviceConnectionDialog from "$lib/components/DeviceConnectionDialog.svelte";

    let gateway = $state<TunnelGatewayStatus | null>(null);
    let error = $state("");
    let showPairDialog = $state(false);
    let certQr = $state("");
    let timer: ReturnType<typeof setInterval> | undefined;

    // Real primary LAN IPv4 detected on mount (the proxy HTTP port serves
    // /cert). Null until detected; the UI shows a placeholder rather than a
    // fabricated address that would point the device QR/cert URL nowhere.
    const httpPort = 8080;
    const gatewayPort = 9843;
    let lanHost = $state<string | null>(null);
    const certUrl = $derived(
        lanHost ? `http://${lanHost}:${httpPort}/cert` : "",
    );

    function fmtBytes(n: number): string {
        if (n >= 1_048_576) return `${(n / 1_048_576).toFixed(1)} MB`;
        if (n >= 1024) return `${(n / 1024).toFixed(1)} KB`;
        return `${n} B`;
    }

    async function refresh() {
        try {
            gateway = await getTunnelGatewayStatus();
            error = "";
        } catch (cause) {
            // Non-Tauri preview: leave empty rather than throwing each poll.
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

    async function revoke(id: string, name: string) {
        const ok = await confirmDialog({
            title: i18n.t("dev.discTitle"),
            message: `${name} — ${i18n.t("dev.discMsg")}`,
            confirmText: i18n.t("dev.discOk"),
        });
        if (!ok) return;
        try {
            await revokeTunnelDevice(id);
            await refresh();
        } catch (cause) {
            toast(String(cause));
        }
    }

    async function copyGateway() {
        if (!lanHost) return;
        const text = `${lanHost}:${httpPort}`;
        try {
            await navigator.clipboard.writeText(text);
            toast(`${i18n.t("dev.gwCopied")}: ${text}`);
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

    const gwRunning = $derived(
        ["listening", "pairing", "connected"].includes(gateway?.state ?? ""),
    );
    const devices = $derived(gateway?.devices ?? []);
    const onlineCount = $derived(devices.filter((d) => d.connected).length);

    onMount(() => {
        void refresh();
        timer = setInterval(() => void refresh(), 3000);
        if (isTauri()) {
            getLocalLanIp()
                .then((ip) => {
                    lanHost = ip;
                })
                .catch(() => {
                    lanHost = null;
                });
        }
    });
    onDestroy(() => timer && clearInterval(timer));

    // Regenerate the cert QR whenever the detected LAN address changes.
    $effect(() => {
        const url = certUrl;
        if (!url) {
            certQr = "";
            return;
        }
        QRCode.toDataURL(url, {
            width: 192,
            margin: 1,
            color: { dark: "#16181d", light: "#ffffff" },
        })
            .then((dataUrl) => (certQr = dataUrl))
            .catch(() => (certQr = ""));
    });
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
            <button
                class="tbtn"
                class:primary={!gwRunning}
                onclick={toggleGateway}
            >
                {gwRunning ? i18n.t("dev.stopGw") : i18n.t("dev.startGw")}
            </button>
            <button class="tbtn primary" onclick={() => (showPairDialog = true)}>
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
            {#each devices as d (d.deviceId)}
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
                        <button class="tbtn danger" onclick={() => revoke(d.deviceId, d.deviceName)}>
                            {i18n.t("dev.disconnect")}
                        </button>
                    </div>
                </div>
            {/each}
            {#if devices.length === 0}
                <div class="dev-empty">{i18n.t("dev.empty")}</div>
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
