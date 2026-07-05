<script lang="ts">
    import { onDestroy, onMount } from "svelte";
    import {
        getTunnelGatewayStatus,
        revokeTunnelDevice,
        type TunnelGatewayStatus,
    } from "$lib/services/deviceGateway";

    let { onclose }: { onclose: () => void } = $props();
    let gateway = $state<TunnelGatewayStatus | null>(null);
    let loading = $state(true);
    let error = $state("");
    let timer: number | undefined;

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

    async function revoke(deviceId: string) {
        await revokeTunnelDevice(deviceId);
        await refresh();
    }

    onMount(() => {
        void refresh();
        timer = window.setInterval(refresh, 1000);
    });
    onDestroy(() => timer && window.clearInterval(timer));
</script>

<div
    class="dialog-backdrop"
    role="presentation"
    onclick={(event) => event.currentTarget === event.target && onclose()}
>
    <dialog class="device-dialog" open aria-label="Connected devices">
        <header>
            <div>
                <h2>Devices</h2>
                <p>Remote traffic gateway</p>
            </div>
            <button
                class="icon-button"
                aria-label="Close devices"
                title="Close"
                onclick={onclose}>×</button
            >
        </header>

        {#if loading}
            <div class="dialog-state">Loading gateway…</div>
        {:else if error}
            <div class="dialog-state error">{error}</div>
        {:else if gateway}
            <section class="endpoint-row">
                <div>
                    <span>Gateway</span><strong
                        >{gateway.host}:{gateway.port}</strong
                    >
                </div>
                <span class="listening"><i></i>{gateway.state}</span>
            </section>

            <section class="device-list">
                <div class="section-heading">
                    <span>Paired devices</span><b>{gateway.devices.length}</b>
                </div>
                {#if gateway.devices.length === 0}
                    <div class="dialog-state">Waiting for a paired device</div>
                {:else}
                    {#each gateway.devices as device (device.deviceId)}
                        <article>
                            <span
                                class:online={device.connected}
                                class="device-dot"
                            ></span>
                            <div class="device-identity">
                                <strong>{device.deviceName}</strong><small
                                    >{device.deviceId}</small
                                >
                            </div>
                            <div class="device-stats">
                                <strong
                                    >{device.connected
                                        ? "Connected"
                                        : "Offline"}</strong
                                ><small>{device.activeStreams} streams</small>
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
        max-height: min(620px, calc(100vh - 32px));
        margin: 0;
        padding: 0;
        overflow: hidden;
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
    p {
        margin: 0;
    }
    h2 {
        font-size: 14px;
        line-height: 20px;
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
    }
    .icon-button:hover {
        background: var(--panel-raised);
        color: var(--text);
    }
    .icon-button.danger:hover {
        background: #c94b4330;
        color: #b63c35;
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
    .listening {
        display: flex;
        align-items: center;
        gap: 6px;
        text-transform: capitalize;
    }
    .listening i,
    .device-dot {
        width: 7px;
        height: 7px;
        border-radius: 50%;
        background: var(--color-text-muted);
    }
    .listening i,
    .device-dot.online {
        background: #35a678;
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
    .dialog-state.error {
        color: #b63c35;
    }
</style>
