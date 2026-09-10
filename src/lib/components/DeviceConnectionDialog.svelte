<script lang="ts">
    import { onDestroy, onMount } from "svelte";
    import QRCode from "qrcode";
    import {
        getTunnelGatewayStatus,
        startTunnelGateway,
        stopTunnelGateway,
        startTunnelPairing,
        confirmTunnelPairing,
        revokeTunnelDevice,
        type TunnelGatewayStatus,
        type PairingSession,
        type TunnelGatewayState,
    } from "$lib/services/deviceGateway";

    let { onclose }: { onclose: () => void } = $props();
    let gateway = $state<TunnelGatewayStatus | null>(null);
    let pairing = $state<PairingSession | null>(null);
    let loading = $state(true);
    let error = $state("");
    let pairError = $state("");
    let pairDeviceId = $state("android-dev");
    let pairDeviceName = $state("Android Device");
    let confirmingPairing = $state(false);
    let timer: number | undefined;
    let countdown = $state(0);
    let countdownTimer: number | undefined;
    let qrUrl = $state("");

    // Render the pairing payload (LAN host + port + code) as a QR image.
    $effect(() => {
        if (!pairing || !gateway) {
            qrUrl = "";
            return;
        }
        const host =
            gateway.host && gateway.host !== "0.0.0.0"
                ? gateway.host
                : window.location.hostname;
        const payload = JSON.stringify({
            v: 1,
            host,
            port: gateway.port,
            code: pairing.code,
        });
        QRCode.toDataURL(payload, {
            width: 180,
            margin: 1,
            color: { dark: "#16181d", light: "#ffffff" },
        })
            .then((value) => {
                qrUrl = value;
            })
            .catch(() => {
                qrUrl = "";
            });
    });

    const POLL_INTERVAL_MS = 2000;

    async function refresh() {
        try {
            gateway = await getTunnelGatewayStatus();
            error = "";
        } catch (cause) {
            error = String(cause);
        } finally {
            loading = false;
        }
    }

    async function startGateway() {
        error = "";
        try {
            await startTunnelGateway({ host: "0.0.0.0", port: 9843 });
            await refresh();
        } catch (cause) {
            error = String(cause);
        }
    }

    async function stopGateway() {
        error = "";
        try {
            await stopTunnelGateway();
            await refresh();
        } catch (cause) {
            error = String(cause);
        }
    }

    async function beginPairing() {
        pairError = "";
        try {
            pairing = await startTunnelPairing();
            countdown = pairing.expiresInSecs;
            pairDeviceId = "android-dev";
            pairDeviceName = "Android Device";
            clearInterval(countdownTimer);
            countdownTimer = window.setInterval(() => {
                countdown -= 1;
                if (countdown <= 0) {
                    pairing = null;
                    clearInterval(countdownTimer);
                }
            }, 1000);
        } catch (cause) {
            pairError = String(cause);
        }
    }

    function cancelPairing() {
        pairing = null;
        pairError = "";
        confirmingPairing = false;
        clearInterval(countdownTimer);
    }

    async function confirmPairing() {
        if (!pairing) return;
        const deviceId = pairDeviceId.trim();
        const deviceName = pairDeviceName.trim();
        if (!deviceId || !deviceName) {
            pairError = "Device ID and name are required";
            return;
        }
        confirmingPairing = true;
        pairError = "";
        try {
            await confirmTunnelPairing(pairing.code, deviceId, deviceName);
            cancelPairing();
            await refresh();
        } catch (cause) {
            pairError = String(cause);
        } finally {
            confirmingPairing = false;
        }
    }

    async function revoke(deviceId: string) {
        await revokeTunnelDevice(deviceId);
        await refresh();
    }

    function stateLabel(s: TunnelGatewayState): string {
        const map: Record<TunnelGatewayState, string> = {
            idle: "Idle",
            starting: "Starting…",
            listening: "Listening",
            pairing: "Pairing",
            connected: "Connected",
            stopping: "Stopping…",
            failed: "Failed",
        };
        return map[s] ?? s;
    }

    function stateColor(s: TunnelGatewayState): string {
        switch (s) {
            case "listening":
            case "pairing":
            case "connected":
                return "#35a678";
            case "starting":
            case "stopping":
                return "#d4a72c";
            case "failed":
                return "#c94b43";
            default:
                return "var(--text-muted)";
        }
    }

    onMount(() => {
        void refresh();
        timer = window.setInterval(refresh, POLL_INTERVAL_MS);
    });
    onDestroy(() => {
        timer && window.clearInterval(timer);
        countdownTimer && window.clearInterval(countdownTimer);
    });
</script>

<div
    class="dialog-backdrop"
    role="presentation"
    onclick={(event) => event.currentTarget === event.target && onclose()}
>
    <dialog class="device-dialog" open aria-label="Remote device debugging">
        <header>
            <div>
                <h2>Remote Device Debugging</h2>
                <p>Pair mobile devices for traffic inspection</p>
            </div>
            <button
                class="icon-button"
                aria-label="Close"
                title="Close"
                onclick={onclose}>×</button
            >
        </header>

        {#if loading}
            <div class="dialog-state">Loading…</div>
        {:else if error && !gateway}
            <div class="dialog-state error">{error}</div>

            <!-- Gateway not started — show start button -->
            <div class="action-bar">
                <button class="primary-button" onclick={startGateway}>
                    Enable Remote Debugging
                </button>
            </div>
        {:else if gateway}
            <!-- Gateway status row -->
            <section class="endpoint-row">
                <div>
                    <span>Gateway</span>
                    <strong>{gateway.host}:{gateway.port}</strong>
                </div>
                <span
                    class="state-badge"
                    style="--dot-color: {stateColor(gateway.state)}"
                >
                    <i></i>{stateLabel(gateway.state)}
                </span>
            </section>

            <!-- Controls -->
            <div class="action-bar">
                {#if gateway.state === "idle" || gateway.state === "failed"}
                    <button class="primary-button" onclick={startGateway}>
                        Start Gateway
                    </button>
                {:else if gateway.state === "listening" || gateway.state === "pairing" || gateway.state === "connected"}
                    <button class="primary-button" onclick={beginPairing}>
                        Start Pairing
                    </button>
                    <button class="secondary-button" onclick={stopGateway}>
                        Disable
                    </button>
                {/if}
                {#if gateway.state === "failed" && gateway.error}
                    <div class="error-text">{gateway.error}</div>
                {/if}
            </div>

            <!-- Pairing section -->
            {#if pairing}
                <section class="pairing-section">
                    <h3>Pairing Code</h3>
                    <div class="pairing-code-row">
                        {#if qrUrl}
                            <img
                                class="pairing-qr"
                                src={qrUrl}
                                width="180"
                                height="180"
                                alt="Pairing QR code"
                            />
                        {/if}
                        <div>
                            <div class="pairing-code">{pairing.code}</div>
                            <p class="pairing-timer">
                                Expires in {countdown}s
                            </p>
                            <p class="pairing-endpoint">
                                Manual endpoint: <code
                                    >{gateway.host === "0.0.0.0"
                                        ? window.location.hostname
                                        : gateway.host}:{gateway.port}</code
                                >
                            </p>
                            <p class="pairing-hint">
                                Scan with the mobile app, or enter the code and
                                endpoint manually.
                            </p>
                        </div>
                    </div>
                    <div class="pairing-form">
                        <label>
                            <span>Device ID</span>
                            <input bind:value={pairDeviceId} />
                        </label>
                        <label>
                            <span>Name</span>
                            <input bind:value={pairDeviceName} />
                        </label>
                    </div>
                    <div class="pairing-actions">
                        <button
                            class="primary-button"
                            disabled={confirmingPairing}
                            onclick={confirmPairing}
                        >
                            Authorize Device
                        </button>
                        <button
                            class="secondary-button"
                            disabled={confirmingPairing}
                            onclick={cancelPairing}
                        >
                            Cancel
                        </button>
                    </div>
                </section>
                {#if pairError}
                    <div class="error-text">{pairError}</div>
                {/if}
            {/if}

            <!-- Device list -->
            <section class="device-list">
                <div class="section-heading">
                    <span>Paired devices</span><b>{gateway.devices.length}</b>
                </div>
                {#if gateway.devices.length === 0}
                    <div class="dialog-state">
                        {#if gateway.state === "pairing"}
                            Waiting for device to connect…
                        {:else}
                            No paired devices. Start pairing to add one.
                        {/if}
                    </div>
                {:else}
                    {#each gateway.devices as device (device.deviceId)}
                        <article>
                            <span
                                class:online={device.connected}
                                class="device-dot"
                            ></span>
                            <div class="device-identity">
                                <strong>{device.deviceName}</strong>
                                <small>{device.deviceId}</small>
                            </div>
                            <div class="device-stats">
                                <strong
                                    >{device.connected
                                        ? "Connected"
                                        : "Offline"}</strong
                                >
                                <small>{device.activeStreams} streams</small>
                            </div>
                            <button
                                class="icon-button danger"
                                aria-label={`Revoke ${device.deviceName}`}
                                title="Revoke device"
                                onclick={() => revoke(device.deviceId)}
                                >×</button
                            >
                        </article>
                    {/each}
                {/if}
            </section>
        {/if}
    </dialog>
</div>

<style>
    .dialog-backdrop {
        position: fixed;
        inset: 0;
        z-index: 1200;
        display: grid;
        place-items: center;
        background: rgb(19 25 32 / 0.32);
    }
    .device-dialog {
        position: static;
        width: min(520px, calc(100vw - 32px));
        max-height: min(640px, calc(100vh - 32px));
        margin: 0;
        padding: 0;
        overflow-y: auto;
        border: 1px solid var(--border);
        border-radius: 8px;
        background: var(--panel);
        color: var(--text);
        box-shadow: 0 18px 48px rgb(0 0 0 / 0.22);
    }
    header {
        height: 56px;
        display: flex;
        align-items: center;
        justify-content: space-between;
        padding: 0 16px;
        border-bottom: 1px solid var(--border);
    }
    h2,
    h3,
    p {
        margin: 0;
    }
    h2 {
        font-size: 14px;
        line-height: 20px;
    }
    h3 {
        font-size: 12px;
        color: var(--text-muted);
        margin-bottom: 8px;
    }
    header p {
        color: var(--text-muted);
        font-size: 11px;
    }
    .icon-button {
        width: 28px;
        height: 28px;
        border: 0;
        border-radius: 5px;
        background: transparent;
        color: var(--text-muted);
        font-size: 18px;
        cursor: pointer;
    }
    .icon-button:hover {
        background: var(--panel-raised);
        color: var(--text);
    }
    .icon-button.danger:hover {
        background: #c94b4330;
        color: #b63c35;
    }

    .action-bar {
        display: flex;
        align-items: center;
        gap: 8px;
        padding: 12px 16px;
        border-bottom: 1px solid var(--border);
        flex-wrap: wrap;
    }
    .primary-button {
        height: 32px;
        padding: 0 14px;
        border: 0;
        border-radius: 5px;
        background: var(--accent, #3574f0);
        color: #fff;
        font-size: 12px;
        font-weight: 600;
        cursor: pointer;
    }
    .primary-button:hover {
        opacity: 0.88;
    }
    .secondary-button {
        height: 32px;
        padding: 0 14px;
        border: 1px solid var(--border);
        border-radius: 5px;
        background: transparent;
        color: var(--text);
        font-size: 12px;
        cursor: pointer;
    }
    .secondary-button:hover {
        background: var(--panel-raised);
    }

    .endpoint-row {
        height: 64px;
        display: flex;
        align-items: center;
        justify-content: space-between;
        padding: 0 16px;
        border-bottom: 1px solid var(--border);
    }
    .endpoint-row div span,
    .endpoint-row div strong {
        display: block;
    }
    .endpoint-row span {
        color: var(--text-muted);
        font-size: 11px;
    }
    .endpoint-row strong {
        margin-top: 3px;
        font:
            600 12px ui-monospace,
            SFMono-Regular,
            Menlo,
            monospace;
    }
    .state-badge {
        display: flex;
        align-items: center;
        gap: 6px;
        text-transform: capitalize;
        font-size: 12px;
    }
    .state-badge i,
    .device-dot {
        width: 7px;
        height: 7px;
        border-radius: 50%;
        background: var(--dot-color, var(--text-muted));
    }
    .device-dot.online {
        background: #35a678;
    }

    .pairing-section {
        padding: 16px;
        border-bottom: 1px solid var(--border);
        text-align: center;
    }
    .pairing-code {
        font:
            700 32px ui-monospace,
            SFMono-Regular,
            Menlo,
            monospace;
        letter-spacing: 6px;
        color: var(--accent, #3574f0);
        margin-bottom: 8px;
    }
    .pairing-code-row {
        display: flex;
        align-items: flex-start;
        gap: 20px;
        margin: 12px 0;
    }
    .pairing-qr {
        border-radius: 6px;
        border: 1px solid var(--border);
        background: #fff;
        padding: 6px;
        flex-shrink: 0;
    }
    .pairing-hint {
        font-size: 11px;
        color: var(--text-muted);
        max-width: 260px;
        line-height: 1.5;
    }
    .pairing-timer {
        font-size: 12px;
        color: var(--text-muted);
        margin-bottom: 8px;
    }
    .pairing-endpoint {
        font-size: 11px;
        color: var(--text-muted);
        margin-bottom: 12px;
    }
    .pairing-endpoint code {
        background: var(--panel-raised);
        padding: 1px 6px;
        border-radius: 3px;
        font-size: 11px;
    }
    .pairing-form {
        display: grid;
        grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
        gap: 8px;
        margin-bottom: 12px;
        text-align: left;
    }
    .pairing-form label {
        display: grid;
        gap: 4px;
        min-width: 0;
        color: var(--text-muted);
        font-size: 11px;
    }
    .pairing-form input {
        height: 28px;
        min-width: 0;
        border: 1px solid var(--border);
        border-radius: 4px;
        background: var(--bg);
        color: var(--text);
        padding: 0 8px;
        font-size: 12px;
    }
    .pairing-actions {
        display: flex;
        justify-content: center;
        gap: 8px;
    }
    button:disabled {
        opacity: 0.55;
        cursor: default;
    }

    .device-list {
        padding: 12px 16px 16px;
    }
    .section-heading {
        height: 28px;
        display: flex;
        align-items: center;
        gap: 6px;
        color: var(--text-muted);
        font-size: 11px;
    }
    .section-heading b {
        font-weight: 600;
    }
    article {
        min-height: 52px;
        display: grid;
        grid-template-columns: 8px minmax(0, 1fr) 88px 28px;
        align-items: center;
        gap: 10px;
        padding: 6px 8px;
        border-top: 1px solid var(--border-soft);
    }
    .device-identity,
    .device-stats {
        min-width: 0;
    }
    article strong,
    article small {
        display: block;
    }
    article strong {
        font-size: 12px;
    }
    article small {
        margin-top: 2px;
        overflow: hidden;
        color: var(--text-muted);
        font-size: 10px;
        text-overflow: ellipsis;
        white-space: nowrap;
    }
    .device-stats {
        text-align: right;
    }

    .dialog-state {
        padding: 36px 16px;
        color: var(--text-muted);
        text-align: center;
        font-size: 12px;
    }
    .dialog-state.error,
    .error-text {
        color: #c94b43;
    }
    .error-text {
        font-size: 11px;
        padding: 0 16px 8px;
    }
</style>
