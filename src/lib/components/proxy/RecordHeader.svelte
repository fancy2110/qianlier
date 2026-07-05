<script lang="ts">
    import { onDestroy } from "svelte";
    import { trafficStore } from "$lib/stores/trafficStore";
    import { copyText } from "$lib/services/clipboard";
    import {
        buildRecordCurl,
        buildRecordUrl,
    } from "$lib/services/trafficRecordActions";
    import { invoke } from "@tauri-apps/api/core";
    import { loadTrafficDetail } from "$lib/services/trafficDetail";
    import { bodyContentText } from "$lib/utils/bodyContent";
    import type { ProxyTrafficDetail } from "$lib/types/traffic";
    import { onAppCommand } from "$lib/services/appCommands";

    let { onback }: { onback?: () => void } = $props();

    let selectedId = $state(trafficStore.getState().selectedId);
    let records = $state(trafficStore.getState().records);

    const unsubscribe = trafficStore.subscribe((s) => {
        selectedId = s.selectedId;
        records = s.records;
    });
    onDestroy(unsubscribe);
    const stopReplayCommand = onAppCommand("replay-selected", handleReplay);
    const stopEscapeCommand = onAppCommand(
        "escape",
        () => (showReplay = false),
    );
    onDestroy(() => {
        stopReplayCommand();
        stopEscapeCommand();
    });

    let record = $derived(records.find((r) => r.id === selectedId));
    let method = $derived(record?.method || "");
    let title = $derived(record?.host || "");
    let path = $derived(record?.path || "");
    let sc = $derived(record?.statusCode);
    let tls = $derived(record?.tlsEnabled);
    let duration = $derived(record?.durationMs);
    let protocol = $derived(record?.protocol || "");
    let responseSize = $derived(record?.responseSize);

    let toastMessage = $state("");
    let toastVisible = $state(false);
    let toastTimer: ReturnType<typeof setTimeout> | undefined;
    let showReplay = $state(false);
    let replayLoading = $state(false);
    let replayMethod = $state("GET");
    let replayUrl = $state("");
    let replayHeaders = $state("{}");
    let replayBody = $state("");
    let includeSensitiveHeaders = $state(false);

    function showToast(msg: string) {
        toastMessage = msg;
        toastVisible = true;
        if (toastTimer) clearTimeout(toastTimer);
        toastTimer = setTimeout(() => {
            toastVisible = false;
        }, 2000);
    }

    function formatSize(size: number | undefined): string {
        if (size === undefined) return "—";
        if (size < 1024) return `${size} B`;
        if (size < 1048576) return `${(size / 1024).toFixed(1)} KB`;
        return `${(size / 1048576).toFixed(1)} MB`;
    }

    async function handleCopyUrl() {
        if (!record) return;
        try {
            await copyText(buildRecordUrl(record));
            showToast("URL copied");
        } catch (error) {
            showToast(`Copy failed: ${String(error)}`);
        }
    }

    async function handleCopyCurl() {
        if (!record) return;
        try {
            await copyText(buildRecordCurl(record));
            showToast("cURL command copied");
        } catch (error) {
            showToast(`Copy failed: ${String(error)}`);
        }
    }

    async function handleReplay() {
        if (!record) return;
        replayLoading = true;
        try {
            const detail = (await loadTrafficDetail(
                record.id,
            )) as ProxyTrafficDetail;
            replayMethod = detail.request.method;
            replayUrl = buildRecordUrl(record);
            replayHeaders = JSON.stringify(detail.request.headers, null, 2);
            replayBody = bodyContentText(detail.request.body?.content);
            includeSensitiveHeaders = false;
            showReplay = true;
        } catch (e) {
            showToast(`Replay editor failed: ${e}`);
        } finally {
            replayLoading = false;
        }
    }

    async function submitReplay(edited: boolean) {
        if (!record) return;
        try {
            const input: Record<string, unknown> = {
                source_id: record.id,
                include_sensitive_headers: includeSensitiveHeaders,
            };
            if (edited) {
                input.method = replayMethod;
                input.url = replayUrl;
                input.headers = JSON.parse(replayHeaders);
                input.body = { encoding: "text", data: replayBody };
            }
            await invoke("replay_request", { input });
            showToast("Request replayed");
            showReplay = false;
            await trafficStore.getState().loadRecords();
        } catch (e) {
            showToast(`Replay failed: ${e}`);
        }
    }
</script>

{#if record}
    <div class="request-header">
        <button
            class="small-icon-button mobile-back"
            aria-label="Back to sessions"
            title="Back to sessions"
            onclick={onback}>‹</button
        >
        <span class="method {method.toLowerCase()}">{method}</span>
        <span class="request-target" title={`${title}${path}`}>
            <strong>{title}</strong><span>{path}</span>
        </span>
        <span class="request-summary">
            {#if sc}
                <span class="status s{Math.floor(sc / 100)}">{sc}</span>
            {/if}
            {#if tls}
                <span class="lock" aria-label="TLS secured" title="TLS secured"
                    >TLS</span
                >
            {/if}
            <span>{protocol}</span>
            <span>{formatSize(responseSize)}</span>
            {#if duration}
                <span class="duration">{duration}ms</span>
            {/if}
        </span>
        <span class="request-actions">
            <button
                class="small-icon-button"
                aria-label="Copy URL"
                title="Copy URL"
                onclick={handleCopyUrl}>⧉</button
            >
            <button
                class="small-icon-button curl-copy"
                aria-label="Copy as cURL"
                title="Copy as cURL"
                onclick={handleCopyCurl}>&gt;_</button
            >
            <button
                class="small-icon-button"
                aria-label="Replay request"
                title="Replay request"
                disabled={replayLoading}
                onclick={handleReplay}>↻</button
            >
        </span>
    </div>
{/if}

{#if showReplay}
    <div class="replay-backdrop">
        <dialog class="replay-dialog" open aria-label="Replay request editor">
            <header>
                <strong>Replay Request</strong><button
                    class="small-icon-button"
                    aria-label="Close replay editor"
                    onclick={() => (showReplay = false)}>×</button
                >
            </header>
            <div class="replay-fields">
                <input
                    class="field"
                    aria-label="Replay method"
                    bind:value={replayMethod}
                />
                <input
                    class="field"
                    aria-label="Replay URL"
                    bind:value={replayUrl}
                />
                <label
                    ><span>Headers</span><textarea
                        class="field"
                        bind:value={replayHeaders}></textarea></label
                >
                <label
                    ><span>Body</span><textarea
                        class="field"
                        bind:value={replayBody}></textarea></label
                >
                <label class="replay-sensitive"
                    ><input
                        type="checkbox"
                        bind:checked={includeSensitiveHeaders}
                    /> Include credentials and cookies</label
                >
            </div>
            <footer>
                <button class="btn btn-sm" onclick={() => submitReplay(false)}
                    >Replay Original</button
                ><button
                    class="btn btn-sm primary"
                    onclick={() => submitReplay(true)}>Edit &amp; Replay</button
                >
            </footer>
        </dialog>
    </div>
{/if}

{#if toastVisible}
    <div class="toast">{toastMessage}</div>
{/if}
