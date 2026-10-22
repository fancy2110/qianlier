<script lang="ts">
    import { onDestroy, onMount } from "svelte";
    import { trafficStore } from "$lib/stores/trafficStore";
    import { copyText } from "$lib/services/clipboard";
    import {
        buildRecordCurl,
        buildRecordUrl,
    } from "$lib/services/trafficRecordActions";
    import type { TrafficRecord } from "$lib/types/traffic";
    import { dispatchAppCommand } from "$lib/services/appCommands";
    import { i18n } from "$lib/i18n/index.svelte";
    import { sessionMarks } from "$lib/stores/sessionMarks.svelte";
    import { sslProxying } from "$lib/stores/sslProxying.svelte";
    import { APP_VERSION } from "$lib/version";

    let {
        record,
        x,
        y,
        onclose,
    }: {
        record: TrafficRecord;
        x: number;
        y: number;
        onclose: () => void;
    } = $props();

    let menuElement: HTMLDivElement;
    let feedback = $state("");
    let feedbackIsError = $state(false);
    let busy = $state(false);
    let closeTimer: ReturnType<typeof setTimeout> | undefined;

    const menuWidth = 224;
    const menuHeight = 372;
    let adjustedX = $derived(
        Math.max(
            8,
            Math.min(
                x,
                (typeof window !== "undefined" ? window.innerWidth : 1920) -
                    menuWidth -
                    8,
            ),
        ),
    );
    let adjustedY = $derived(
        Math.max(
            8,
            Math.min(
                y,
                (typeof window !== "undefined" ? window.innerHeight : 1080) -
                    menuHeight -
                    8,
            ),
        ),
    );

    onMount(() => {
        menuElement.querySelector<HTMLButtonElement>(".context-item")?.focus();
    });

    onDestroy(() => {
        if (closeTimer) clearTimeout(closeTimer);
    });

    async function copyValue(value: string, label: string) {
        busy = true;
        feedback = "";
        try {
            await copyText(value);
            feedback = `${label} copied`;
            feedbackIsError = false;
            closeTimer = setTimeout(onclose, 550);
        } catch (error) {
            feedback = `Copy failed: ${String(error)}`;
            feedbackIsError = true;
            busy = false;
        }
    }

    function focusHost() {
        trafficStore.getState().setSearch(record.host);
        onclose();
    }

    function replay() {
        onclose();
        dispatchAppCommand("replay-selected");
    }

    function toggleFav() {
        sessionMarks.toggleFav(record.id);
        onclose();
    }

    function openTags() {
        onclose();
        dispatchAppCommand("focus-notes");
    }

    let isHttps = $derived(
        Boolean(record.tlsEnabled) ||
            Boolean(record.tlsVersion) ||
            buildRecordUrl(record).startsWith("https://") ||
            record.method === "CONNECT",
    );
    let hostDecrypted = $derived(
        sslProxying.isDecrypted(record.host || ""),
    );

    async function toggleHostDecryption() {
        busy = true;
        feedback = "";
        try {
            await sslProxying.toggleHost(record.host || "");
            onclose();
        } catch (error) {
            feedback = `Failed: ${String(error)}`;
            feedbackIsError = true;
            busy = false;
        }
    }

    function exportHar() {
        try {
            const har = {
                log: {
                    version: "1.2",
                    creator: { name: "Qianlier", version: APP_VERSION },
                    entries: [
                        {
                            startedDateTime: new Date().toISOString(),
                            request: {
                                method: record.method || "GET",
                                url: buildRecordUrl(record),
                                bodySize: 0,
                            },
                            response: {
                                status: record.statusCode || 0,
                                bodySize: record.responseSize || 0,
                            },
                            time: record.durationMs || 0,
                        },
                    ],
                },
            };
            const blobUrl = URL.createObjectURL(
                new Blob([JSON.stringify(har, null, 2)], {
                    type: "application/json",
                }),
            );
            const link = document.createElement("a");
            link.href = blobUrl;
            link.download = `${record.host || "record"}-${Date.now()}.har`;
            link.click();
            URL.revokeObjectURL(blobUrl);
            onclose();
        } catch (error) {
            feedback = `Export failed: ${String(error)}`;
            feedbackIsError = true;
        }
    }

    function handleKeydown(event: KeyboardEvent) {
        if (event.key === "Escape") {
            onclose();
            return;
        }

        if (!["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key))
            return;
        const items = Array.from(
            menuElement.querySelectorAll<HTMLButtonElement>(
                ".context-item:not(:disabled)",
            ),
        );
        if (!items.length) return;
        event.preventDefault();
        const current = items.indexOf(
            document.activeElement as HTMLButtonElement,
        );
        const next =
            event.key === "Home"
                ? 0
                : event.key === "End"
                  ? items.length - 1
                  : event.key === "ArrowDown"
                    ? (current + 1 + items.length) % items.length
                    : (current - 1 + items.length) % items.length;
        items[next]?.focus();
    }

    function handleBackdropClick(event: MouseEvent) {
        if (event.target === event.currentTarget) onclose();
    }
</script>

<svelte:window onkeydown={handleKeydown} />

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
    class="context-menu-backdrop"
    onclick={handleBackdropClick}
    onkeydown={undefined}
>
    <div
        bind:this={menuElement}
        class="context-menu"
        style="left:{adjustedX}px; top:{adjustedY}px;"
        role="menu"
        aria-label="Session actions"
    >
        <header class="context-heading">
            <strong>{record.host || "Session"}</strong>
            <span>{record.path || "/"}</span>
        </header>

        <div class="context-group" aria-label="Copy actions">
            <button
                class="context-item"
                role="menuitem"
                disabled={busy}
                onclick={() => copyValue(buildRecordUrl(record), "URL")}
            >
                <span class="context-icon" aria-hidden="true">⧉</span>
                <span class="context-label"
                    ><strong>{i18n.t("ctx.copyUrl")}</strong></span
                >
            </button>
            <button
                class="context-item"
                role="menuitem"
                disabled={busy}
                onclick={() => copyValue(buildRecordCurl(record), "cURL")}
            >
                <span class="context-icon context-code" aria-hidden="true"
                    >›_</span
                >
                <span class="context-label"
                    ><strong>{i18n.t("ctx.copyCurl")}</strong></span
                >
            </button>
        </div>

        {#if isHttps}
            <div class="context-divider"></div>
            <div class="context-group" aria-label="HTTPS decryption">
                <button
                    class="context-item"
                    role="menuitem"
                    disabled={busy}
                    onclick={toggleHostDecryption}
                >
                    <span class="context-icon" aria-hidden="true">
                        {#if hostDecrypted}
                            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><rect x="5" y="11" width="14" height="9" rx="2" /><path d="M8 11V8a4 4 0 0 1 8 0v3" /></svg>
                        {:else}
                            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><rect x="5" y="11" width="14" height="9" rx="2" /><path d="M8 11V8a4 4 0 0 1 8 0v3" /><path d="M9.9 13.9l4.2 4.2M14.1 13.9l-4.2 4.2" /></svg>
                        {/if}
                    </span>
                    <span class="context-label">
                        <strong>{hostDecrypted ? i18n.t("ctx.sslDisable") : i18n.t("ctx.sslEnable")}</strong>
                    </span>
                </button>
            </div>
        {/if}

        <div class="context-divider"></div>

        <div class="context-group" aria-label="Session actions">
            <button
                class="context-item"
                role="menuitem"
                disabled={busy}
                onclick={replay}
            >
                <span class="context-icon" aria-hidden="true">↻</span>
                <span class="context-label"
                    ><strong>{i18n.t("ctx.replay")}</strong></span
                >
            </button>
            <button
                class="context-item"
                role="menuitem"
                disabled={busy}
                onclick={toggleFav}
            >
                <span class="context-icon" aria-hidden="true">
                    <svg viewBox="0 0 24 24" fill={sessionMarks.isFav(record.id) ? "currentColor" : "none"} stroke="currentColor" stroke-width="1.7"><path d="M12 3.2l2.6 5.3 5.9.9-4.3 4.1 1 5.8L12 16.5l-5.2 2.8 1-5.8-4.3-4.1 5.9-.9z" /></svg>
                </span>
                <span class="context-label"
                    ><strong>{sessionMarks.isFav(record.id) ? i18n.t("ctx.unfav") : i18n.t("ctx.fav")}</strong></span
                >
            </button>
            <button
                class="context-item"
                role="menuitem"
                disabled={busy}
                onclick={openTags}
            >
                <span class="context-icon" aria-hidden="true">#</span>
                <span class="context-label"
                    ><strong>{i18n.t("ctx.tag")}</strong></span
                >
            </button>
            <button
                class="context-item"
                role="menuitem"
                disabled={busy}
                onclick={focusHost}
            >
                <span class="context-icon" aria-hidden="true">◎</span>
                <span class="context-label"
                    ><strong>{i18n.t("ctx.focusHost")}</strong></span
                >
            </button>
            <button
                class="context-item"
                role="menuitem"
                disabled={busy}
                onclick={exportHar}
            >
                <span class="context-icon" aria-hidden="true">↓</span>
                <span class="context-label"
                    ><strong>{i18n.t("ctx.exportHar")}</strong></span
                >
            </button>
        </div>

        {#if feedback}
            <div
                class="context-feedback"
                class:error={feedbackIsError}
                role="status"
            >
                {feedback}
            </div>
        {/if}
    </div>
</div>

<style>
    .context-menu-backdrop {
        position: fixed;
        inset: 0;
        z-index: 50;
        padding: 0;
        border: 0;
        background: transparent;
        cursor: default;
    }

    .context-menu {
        position: fixed;
        z-index: 51;
        width: 224px;
        padding: 6px;
        border: 1px solid var(--border);
        border-radius: 8px;
        background: color-mix(in srgb, var(--panel-raised) 94%, transparent);
        box-shadow:
            0 16px 42px rgba(0, 0, 0, 0.42),
            0 2px 8px rgba(0, 0, 0, 0.24);
        backdrop-filter: blur(16px);
    }

    .context-heading {
        min-width: 0;
        display: flex;
        flex-direction: column;
        gap: 2px;
        padding: 6px 8px 8px;
    }

    .context-heading strong,
    .context-heading span {
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
    }

    .context-heading strong {
        color: var(--text);
        font-size: 11px;
        font-weight: 700;
    }

    .context-heading span {
        color: var(--text-dim);
        font-family: var(--mono);
        font-size: 9px;
    }

    .context-group {
        display: flex;
        flex-direction: column;
        gap: 2px;
    }

    .context-item {
        width: 100%;
        min-height: 42px;
        display: flex;
        align-items: center;
        gap: 9px;
        padding: 5px 7px;
        border: 0;
        border-radius: 5px;
        background: transparent;
        color: var(--text);
        text-align: left;
        cursor: default;
        transition:
            background 0.1s ease,
            color 0.1s ease;
    }

    .context-item:hover,
    .context-item:focus-visible {
        outline: 0;
        background: var(--blue);
        color: white;
    }

    .context-item:disabled {
        opacity: 0.65;
    }

    .context-icon {
        width: 24px;
        height: 24px;
        flex: 0 0 24px;
        display: inline-flex;
        align-items: center;
        justify-content: center;
        border-radius: 4px;
        background: var(--panel-soft);
        color: var(--text-muted);
        font-family: var(--mono);
        font-size: 13px;
        font-weight: 650;
    }

    .context-code {
        font-size: 10px;
    }

    .context-item:hover .context-icon,
    .context-item:focus-visible .context-icon {
        background: rgba(255, 255, 255, 0.18);
        color: white;
    }

    .context-label {
        min-width: 0;
        display: flex;
        flex-direction: column;
        gap: 1px;
    }

    .context-label strong {
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
    }

    .context-label strong {
        font-size: 11px;
        font-weight: 650;
    }

    .context-divider {
        height: 1px;
        margin: 5px 7px;
        background: var(--border-soft);
    }

    .context-feedback {
        margin: 5px 2px 1px;
        padding: 6px 8px;
        border-radius: 4px;
        background: rgba(54, 211, 153, 0.1);
        color: var(--green);
        font-size: 10px;
    }

    .context-feedback.error {
        background: rgba(255, 90, 101, 0.1);
        color: var(--red);
    }
</style>
