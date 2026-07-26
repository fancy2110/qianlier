<script lang="ts">
    import { onMount } from "svelte";
    import {
        emptyNetworkStatus,
        emptyTunnelStatus,
        getNetworkStatus,
        getTunnelStatus,
        listenNetworkStatusChanged,
        startTunnel,
        stopTunnel,
        type NetworkStatus,
        type TunnelStatus,
    } from "$lib/services/tunnelClient";

    let status: TunnelStatus = $state({ ...emptyTunnelStatus });
    let networkStatus: NetworkStatus = $state({ ...emptyNetworkStatus });
    let busy = $state(false);
    let message = $state("");
    const capturing = $derived(
        status.state === "capturing" || status.state === "starting",
    );

    onMount(() => {
        let active = true;
        let networkUnlisten: { unregister: () => Promise<void> } | null = null;
        const refreshNetwork = async () => {
            try {
                console.log("[AndroidTunnelDemo] calling getNetworkStatus()");
                const next = await getNetworkStatus();
                if (active) {
                    networkStatus = next;
                    console.log(
                        "[AndroidTunnelDemo] networkStatus updated:",
                        next.deviceNetworks.length,
                        "networks",
                    );
                }
            } catch (error) {
                console.error("[AndroidTunnelDemo] getNetworkStatus failed:", error);
                if (active) message = String(error);
            }
        };
        const refresh = async () => {
            try {
                const next = await getTunnelStatus();
                if (active) status = next;
            } catch (error) {
                if (active) message = String(error);
            }
        };
        void refreshNetwork();
        void listenNetworkStatusChanged((next) => {
            console.log(
                "[AndroidTunnelDemo] network-status-changed event received:",
                next.deviceNetworks.length,
                "networks",
            );
            if (active) networkStatus = next;
        }).then((listener) => {
            networkUnlisten = listener;
        });
        void refresh();
        const timer = window.setInterval(refresh, 2000);
        return () => {
            active = false;
            window.clearInterval(timer);
            void networkUnlisten?.unregister();
        };
    });

    async function toggleCapture() {
        busy = true;
        message = "";
        try {
            status = capturing ? await stopTunnel() : await startTunnel();
        } catch (error) {
            message = String(error);
            status = await getTunnelStatus().catch(() => status);
        } finally {
            busy = false;
        }
    }

    function formatBytes(bytes: number) {
        if (bytes < 1024) return `${bytes} B`;
        if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
        return `${(bytes / 1024 / 1024).toFixed(1)} MB`;
    }

    function formatNetworks() {
        if (networkStatus.deviceNetworks.length === 0) return "Detecting";
        return networkStatus.deviceNetworks
            .map((network) => {
                const subnet = network.subnet ?? `${network.address}/${network.prefixLength}`;
                return `${network.interfaceName} ${network.address} (${subnet})`;
            })
            .join(", ");
    }
</script>

<svelte:head><title>Qianlier Tunnel Demo</title></svelte:head>

<main class="mobile-shell">
    <header>
        <div class="app-mark" aria-hidden="true"><span></span></div>
        <div>
            <h1>Qianlier</h1>
            <p>Android packet tunnel validation</p>
        </div>
        <span class:active={capturing} class="state">{status.state}</span>
    </header>

    <section class="hero">
        <div class:active={capturing} class="signal" aria-hidden="true">
            <span></span><span></span><span></span>
        </div>
        <h2>
            {capturing
                ? "Device traffic is entering the tunnel"
                : "Capture every app connection"}
        </h2>
        <p>
            {capturing
                ? "This validation build reads packets only. Stop capture to restore normal networking."
                : "Android will ask for VPN permission. Qianlier uses it only to create a local debugging tunnel."}
        </p>
        <button class:stop={capturing} onclick={toggleCapture} disabled={busy}
            >{busy
                ? "Working…"
                : capturing
                  ? "Stop capture"
                  : "Authorize and capture"}</button
        >
    </section>

    <section class="network-card" aria-label="Current network environment">
        <div class="section-title">
            <h3>Network environment</h3>
            <span>{networkStatus.deviceNetworks.length} active</span>
        </div>
        <dl>
            <div>
                <dt>Current</dt>
                <dd>{formatNetworks()}</dd>
            </div>
        </dl>
    </section>

    <section class="metrics" aria-label="Capture metrics">
        <article>
            <span>Packets</span><strong
                >{status.packets.toLocaleString()}</strong
            >
        </article>
        <article>
            <span>Captured</span><strong>{formatBytes(status.bytes)}</strong>
        </article>
        <article>
            <span>IPv4 / IPv6</span><strong
                >{status.ipv4Packets} / {status.ipv6Packets}</strong
            >
        </article>
        <article>
            <span>TCP / UDP</span><strong
                >{status.tcpPackets} / {status.udpPackets}</strong
            >
        </article>
    </section>

    <section class="last-packet">
        <div class="section-title">
            <h3>Latest packet</h3>
            <span>{status.tcpPackets + status.udpPackets} classified</span>
        </div>
        <dl>
            <div>
                <dt>Protocol</dt>
                <dd>{status.lastProtocol ?? "—"}</dd>
            </div>
            <div>
                <dt>Source</dt>
                <dd>{status.lastSource ?? "Waiting for traffic"}</dd>
            </div>
            <div>
                <dt>Destination</dt>
                <dd>{status.lastDestination ?? "—"}</dd>
            </div>
            <div>
                <dt>Permission</dt>
                <dd>{status.permissionGranted ? "Granted" : "Not granted"}</dd>
            </div>
        </dl>
    </section>
    {#if message || status.error}<p class="error" role="alert">
            {message || status.error}
        </p>{/if}
</main>

<style>
    :global(html),
    :global(body),
    :global(#app) {
        background: #f3f4f6 !important;
        color-scheme: light;
    }
    .mobile-shell {
        min-height: 100dvh;
        max-width: 680px;
        margin: 0 auto;
        padding: max(22px, env(safe-area-inset-top)) 20px
            max(24px, env(safe-area-inset-bottom));
        background: #f3f4f6;
        color: #1d2733;
    }
    header {
        display: grid;
        grid-template-columns: 44px 1fr auto;
        align-items: center;
        gap: 12px;
    }
    h1,
    h2,
    h3,
    p {
        margin: 0;
    }
    h1 {
        font-size: 18px;
        font-weight: 650;
    }
    header p {
        margin-top: 2px;
        color: #707985;
        font-size: 12px;
    }
    .app-mark {
        position: relative;
        width: 44px;
        height: 44px;
        border-radius: 10px;
        background: #26394d;
        box-shadow:
            inset 0 0 0 1px #ffffff24,
            0 4px 12px #21344924;
    }
    .app-mark::before,
    .app-mark::after,
    .app-mark span {
        content: "";
        position: absolute;
        border: 2px solid #b9d6d3;
        border-left-color: transparent;
        border-bottom-color: transparent;
        border-radius: 50%;
        transform: rotate(-45deg);
    }
    .app-mark::before {
        inset: 10px;
    }
    .app-mark::after {
        inset: 16px;
    }
    .app-mark span {
        inset: 21px;
        border-width: 1.5px;
        background: #e4b875;
    }
    .state {
        padding: 5px 8px;
        border-radius: 6px;
        background: #e2e5e9;
        color: #65707b;
        font-size: 11px;
        font-weight: 650;
        text-transform: capitalize;
    }
    .state.active {
        background: #d6ece7;
        color: #276c5f;
    }
    .hero {
        display: flex;
        flex-direction: column;
        align-items: center;
        padding: 46px 10px 34px;
        text-align: center;
    }
    .signal {
        position: relative;
        width: 116px;
        height: 116px;
        margin-bottom: 26px;
        border-radius: 50%;
        background: #e1e6eb;
        border: 1px solid #d2d8df;
    }
    .signal::before {
        content: "";
        position: absolute;
        inset: 23px;
        border-radius: 50%;
        background: #f8f9fa;
        border: 1px solid #cbd3da;
    }
    .signal span {
        position: absolute;
        left: 50%;
        top: 50%;
        width: 7px;
        height: 7px;
        margin: -3.5px;
        border-radius: 50%;
        background: #8a96a1;
    }
    .signal span:nth-child(2) {
        width: 38px;
        height: 1px;
        margin: 0;
        border-radius: 0;
        transform-origin: left;
        transform: rotate(-35deg);
    }
    .signal span:nth-child(3) {
        width: 1px;
        height: 38px;
        margin: 0;
        border-radius: 0;
        transform-origin: top;
        transform: rotate(35deg);
    }
    .signal.active {
        background: #d8ebe7;
        border-color: #bad8d1;
        box-shadow: 0 0 0 12px #d9e7e43d;
    }
    .signal.active span {
        background: #2d7c6d;
    }
    h2 {
        max-width: 420px;
        font-size: 24px;
        line-height: 1.2;
        font-weight: 650;
    }
    .hero p {
        max-width: 470px;
        margin-top: 12px;
        color: #69737e;
        font-size: 14px;
        line-height: 1.55;
    }
    button {
        min-width: 188px;
        height: 44px;
        margin-top: 24px;
        border: 0;
        border-radius: 7px;
        background: #276e63;
        color: white;
        font: inherit;
        font-size: 14px;
        font-weight: 650;
        box-shadow: 0 5px 14px #1d60532e;
    }
    button.stop {
        background: #9f4f4a;
    }
    button:disabled {
        opacity: 0.6;
    }
    .metrics {
        display: grid;
        grid-template-columns: repeat(2, 1fr);
        gap: 1px;
        overflow: hidden;
        border: 1px solid #d8dde2;
        border-radius: 8px;
        background: #d8dde2;
    }
    article {
        min-height: 88px;
        padding: 17px;
        background: #fff;
    }
    article span {
        display: block;
        color: #78818c;
        font-size: 12px;
    }
    article strong {
        display: block;
        margin-top: 8px;
        font-size: 20px;
        font-weight: 620;
    }
    .network-card,
    .last-packet {
        margin-top: 18px;
        padding: 18px;
        border: 1px solid #d8dde2;
        border-radius: 8px;
        background: #fff;
    }
    .section-title {
        display: flex;
        align-items: baseline;
        justify-content: space-between;
        gap: 12px;
    }
    h3 {
        font-size: 14px;
        font-weight: 650;
    }
    .section-title span {
        color: #8a929c;
        font-size: 11px;
    }
    dl {
        margin: 14px 0 0;
    }
    dl div {
        display: grid;
        grid-template-columns: 92px minmax(0, 1fr);
        gap: 12px;
        padding: 9px 0;
        border-top: 1px solid #edf0f2;
    }
    dt {
        color: #7a838d;
        font-size: 12px;
    }
    dd {
        min-width: 0;
        margin: 0;
        overflow-wrap: anywhere;
        text-align: right;
        font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
        font-size: 12px;
    }
    .error {
        margin-top: 14px;
        padding: 10px 12px;
        border-radius: 6px;
        background: #f6e3e1;
        color: #8d3e3a;
        font-size: 12px;
    }
    @media (min-width: 560px) {
        .metrics {
            grid-template-columns: repeat(4, 1fr);
        }
    }
</style>
