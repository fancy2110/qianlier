<script lang="ts">
    import { onDestroy } from "svelte";
    import { mapRecords, trafficStore } from "$lib/stores/trafficStore";
    import { copyText } from "$lib/services/clipboard";
    import {
        buildRecordCurl,
        buildRecordUrl,
    } from "$lib/services/trafficRecordActions";
    import { invoke, isTauri } from "@tauri-apps/api/core";
    import { loadTrafficDetail } from "$lib/services/trafficDetail";
    import { bodyContentText } from "$lib/utils/bodyContent";
    import type { ProxyTrafficDetail } from "$lib/types/traffic";
    import { onAppCommand } from "$lib/services/appCommands";
    import { i18n } from "$lib/i18n/index.svelte";
    import { toast } from "$lib/stores/toast.svelte";
    import { sessionMarks } from "$lib/stores/sessionMarks.svelte";

    let { onback }: { onback?: () => void } = $props();

    const REPLAY_METHODS = ["GET", "POST", "PUT", "PATCH", "DELETE", "HEAD", "OPTIONS"] as const;
    function normalizeMethod(m: string): (typeof REPLAY_METHODS)[number] {
        const upper = (m || "GET").toUpperCase();
        return (REPLAY_METHODS as readonly string[]).includes(upper)
            ? (upper as (typeof REPLAY_METHODS)[number])
            : "GET";
    }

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
    const isWs = $derived(
        !!record?.ws_frame || (record?.ws_frames?.length ?? 0) > 0,
    );
    const methodClass = $derived((record?.method ?? "get").toUpperCase());
    const statusClass = $derived(
        record?.statusCode ? `sc-${Math.floor(record.statusCode / 100)}` : "sc-0",
    );
    const statusText = $derived(
        isWs
            ? "101 Switching Protocols"
            : record?.statusCode
              ? `${record.statusCode}${record.statusText ? ` ${record.statusText}` : ""}`
              : "—",
    );
    const tlsVersion = $derived(
        record?.tlsEnabled ? (record.tlsVersion ?? "TLS") : record?.tlsVersion,
    );
    const sourceLabel = $derived(
        record?.sourceType === "tunnel"
            ? `${i18n.t("src.device")}${record.deviceName ?? record.deviceId ?? ""}`
            : i18n.t("src.local"),
    );

    function formatSize(size: number | undefined): string {
        if (size == null) return "—";
        if (size < 1024) return `${size} B`;
        if (size < 1048576) return `${(size / 1024).toFixed(1)} KB`;
        return `${(size / 1048576).toFixed(2)} MB`;
    }

    let showReplay = $state(false);
    let replayLoading = $state(false);
    let replayMethod = $state("GET");
    let replayUrl = $state("");
    let replayHeadersJson = $state("{}");
    let headerRows = $state<{ k: string; v: string }[]>([]);
    let headerMode = $state<"form" | "json">("form");
    let headerError = $state("");
    let replayBody = $state("");
    let includeSensitiveHeaders = $state(false);

    function flatHeaders(headers: Record<string, string[]>): Record<string, string> {
        return Object.fromEntries(
            Object.entries(headers).map(([key, values]) => [key, values.join(", ")]),
        );
    }

    function collectFormHeaders(): Record<string, string> {
        const out: Record<string, string> = {};
        for (const row of headerRows) {
            const key = row.k.trim();
            if (key) out[key] = row.v;
        }
        return out;
    }

    function rowsFromObject(obj: Record<string, string>): { k: string; v: string }[] {
        const keys = Object.keys(obj);
        return (keys.length ? keys : [""]).map((key) => ({
            k: key,
            v: keys.length ? obj[key] : "",
        }));
    }

    function setHeaderMode(next: "form" | "json") {
        if (next === headerMode) return;
        if (next === "json") {
            replayHeadersJson = JSON.stringify(collectFormHeaders(), null, 2);
            headerMode = "json";
            headerError = "";
        } else {
            try {
                const parsed = JSON.parse(replayHeadersJson || "{}") as Record<string, unknown>;
                const flat: Record<string, string> = {};
                for (const [key, value] of Object.entries(parsed)) {
                    flat[key] = Array.isArray(value) ? value.join(", ") : String(value);
                }
                headerRows = rowsFromObject(flat);
                headerMode = "form";
                headerError = "";
            } catch {
                headerError = i18n.t("wb.badHeaders");
            }
        }
    }

    function addHeaderRow() {
        headerRows = [...headerRows, { k: "", v: "" }];
    }

    function removeHeaderRow(index: number) {
        headerRows = headerRows.filter((_, i) => i !== index);
    }

    function editedHeaders(): Record<string, unknown> | null {
        if (headerMode === "json") {
            try {
                return JSON.parse(replayHeadersJson || "{}") as Record<string, unknown>;
            } catch {
                headerError = i18n.t("wb.badHeaders");
                return null;
            }
        }
        return collectFormHeaders();
    }

    async function handleCopyUrl() {
        if (!record) return;
        try {
            await copyText(buildRecordUrl(record));
            toast(i18n.t("wb.copyUrlDone"));
        } catch (error) {
            toast(String(error));
        }
    }

    async function handleCopyCurl() {
        if (!record) return;
        try {
            await copyText(buildRecordCurl(record));
            toast(i18n.t("wb.copyCurlDone"));
        } catch (error) {
            toast(String(error));
        }
    }

    function toggleFav() {
        if (!record) return;
        const on = sessionMarks.toggleFav(record.id);
        toast(on ? i18n.t("wb.favAdded") : i18n.t("wb.favRemoved"));
    }

    async function handleReplay() {
        if (!record) return;
        replayLoading = true;
        try {
            const detail = (await loadTrafficDetail(
                record.id,
            )) as ProxyTrafficDetail;
            if (!detail || detail.type !== "proxy") {
                toast(i18n.t("wb.replayDetailMissing"));
                return;
            }
            replayMethod = normalizeMethod(detail.request.method);
            replayUrl = buildRecordUrl(record);
            const flat = flatHeaders(detail.request.headers);
            headerRows = rowsFromObject(flat);
            replayHeadersJson = JSON.stringify(flat, null, 2);
            headerMode = "form";
            headerError = "";
            replayBody = bodyContentText(detail.request.body?.content);
            includeSensitiveHeaders = false;
            showReplay = true;
        } catch (e) {
            toast(`Replay editor failed: ${String(e)}`);
        } finally {
            replayLoading = false;
        }
    }

    async function submitReplay(edited: boolean) {
        if (!record) return;
        if (!isTauri()) {
            // Browser preview: append a replay child to the thread locally.
            let edits:
                | { method: string; url: string; headers: Record<string, unknown>; body: unknown }
                | undefined;
            if (edited) {
                const headers = editedHeaders();
                if (headers === null) return;
                edits = {
                    method: replayMethod,
                    url: replayUrl,
                    headers,
                    body: replayBody,
                };
            }
            trafficStore.getState().previewReplay(record.id, edits);
            toast(
                edited
                    ? i18n.t("wb.replayedEdited")
                    : i18n.t("wb.replayedAsIs"),
            );
            showReplay = false;
            return;
        }
        try {
            const input: Record<string, unknown> = {
                source_id: record.id,
                include_sensitive_headers: includeSensitiveHeaders,
            };
            if (edited) {
                input.method = replayMethod;
                input.url = replayUrl;
                const headers = editedHeaders();
                if (headers === null) return;
                input.headers = headers;
                input.body = { encoding: "text", data: replayBody };
            }
            const replayed = (await invoke("replay_request", {
                input,
            })) as unknown;
            // Add immediately so the thread updates without waiting for the
            // event relay; the later "traffic-record" event dedups by id.
            const mapped = mapRecords([replayed]);
            if (mapped[0]) {
                trafficStore.getState().addRecord(mapped[0]);
                trafficStore.getState().selectRecord(mapped[0].id);
            }
            toast(
                edited
                    ? i18n.t("wb.replayedEdited")
                    : i18n.t("wb.replayedAsIs"),
            );
            showReplay = false;
        } catch (e) {
            toast(String(e));
        }
    }
</script>

{#if record}
    <div class="rechead">
        <div class="rechead-line1">
            <button
                class="abtn mobile-back"
                aria-label="Back to sessions"
                title="Back to sessions"
                onclick={onback}
            >‹</button>
            <span class="method-tag {methodClass}">{record.method}</span>
            <span class="rec-url" title={`${record.host ?? ""}${record.path ?? ""}`}>
                <strong>{record.host}</strong><span class="p">{record.path}</span>
            </span>
            <span class="rec-actions">
                <button class="abtn" title={i18n.t("ctx.copyUrl")} onclick={handleCopyUrl}>
                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7"><rect x="9" y="9" width="11" height="11" rx="2" /><path d="M5 15V5a2 2 0 0 1 2-2h10" /></svg>
                    <span class="lbl">{i18n.t("ctx.copyUrl")}</span>
                </button>
                <button class="abtn" title={i18n.t("ctx.copyCurl")} onclick={handleCopyCurl}>
                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7"><path d="m5 8 5 4-5 4M13 16h6" /></svg>
                    <span class="lbl">cURL</span>
                </button>
                <button class="abtn" title={i18n.t("ctx.replay")} disabled={replayLoading} onclick={handleReplay}>
                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7"><path d="M20 11a8 8 0 1 0-2.3 6.3M20 5v6h-6" /></svg>
                    <span class="lbl">{i18n.t("wb.replay")}</span>
                </button>
                <button
                    class="abtn"
                    class:on={record ? sessionMarks.isFav(record.id) : false}
                    title={record && sessionMarks.isFav(record.id) ? i18n.t("wb.unfav") : i18n.t("wb.fav")}
                    aria-pressed={record ? sessionMarks.isFav(record.id) : false}
                    onclick={toggleFav}
                >
                    <svg
                        viewBox="0 0 24 24"
                        fill={record && sessionMarks.isFav(record.id) ? "currentColor" : "none"}
                        stroke="currentColor"
                        stroke-width="1.7"
                    ><path d="M12 3.2l2.6 5.3 5.9.9-4.3 4.1 1 5.8L12 16.5l-5.2 2.8 1-5.8-4.3-4.1 5.9-.9z" /></svg>
                    <span class="lbl">{record && sessionMarks.isFav(record.id) ? i18n.t("wb.faved") : i18n.t("wb.fav")}</span>
                </button>
            </span>
        </div>
        <div class="rechead-line2">
            <span class="chip-meta"><b class={statusClass}>{statusText}</b></span>
            <span class="chip-meta">{record.protocol}</span>
            <span class="chip-meta">
                <span class="tls-lock">
                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"><rect x="5" y="11" width="14" height="9" rx="2" /><path d="M8 11V8a4 4 0 0 1 8 0v3" /></svg>
                </span>
                {tlsVersion}
            </span>
            <span class="chip-meta">↓ <b>{formatSize(record.responseSize)}</b></span>
            {#if record.durationMs}
                <span class="chip-meta"><b>{record.durationMs} ms</b></span>
            {/if}
            <span class="chip-meta">{sourceLabel}</span>
        </div>
    </div>
{/if}

{#if showReplay}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <div class="backdrop replay-backdrop" role="presentation" onclick={(e) => e.target === e.currentTarget && (showReplay = false)}>
        <dialog class="modal replay-dialog" open aria-label={i18n.t("wb.replayTitle")}>
            <div class="modal-head">
                <h3>{i18n.t("wb.replayTitle")}</h3>
                <button class="hbtn" aria-label={i18n.t("common.close")} onclick={() => (showReplay = false)}>
                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M6 6l12 12M18 6 6 18" /></svg>
                </button>
            </div>
            <div class="modal-body">
                <div class="rp-url">
                    <span class="rp-url-text" title={replayUrl}>{replayUrl}</span>
                </div>
                <div class="rp-row2">
                    <div class="rp-method">
                        <label for="replay-method">{i18n.t("wb.method")}</label>
                        <div class="select-wrap">
                            <select id="replay-method" bind:value={replayMethod}>
                                {#each REPLAY_METHODS as m}
                                    <option value={m}>{m}</option>
                                {/each}
                            </select>
                            <svg class="select-caret" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="m6 9 6 6 6-6" /></svg>
                        </div>
                    </div>
                    <label class="check-row rp-sensitive">
                        <input type="checkbox" bind:checked={includeSensitiveHeaders} />
                        {i18n.t("wb.rpSensitive")}
                    </label>
                </div>
                <section class="rp-section">
                    <header class="rp-section-head">
                        <h4>{i18n.t("wb.headers")}</h4>
                        <span class="seg" role="tablist">
                            <button type="button" class:active={headerMode === "form"} onclick={() => setHeaderMode("form")}>
                                {i18n.t("wb.hdrForm")}
                            </button>
                            <button type="button" class:active={headerMode === "json"} onclick={() => setHeaderMode("json")}>
                                {i18n.t("wb.hdrJson")}
                            </button>
                        </span>
                    </header>
                    {#if headerMode === "form"}
                        <div class="hdr-form-wrap">
                            <div class="kv-editor rp-kv">
                                {#each headerRows as row, i (i)}
                                    <div class="rp-hrow" data-hrow>
                                        <input
                                            data-hk
                                            placeholder={i18n.t("wb.hdrKey")}
                                            spellcheck="false"
                                            bind:value={row.k}
                                        />
                                        <input
                                            data-hv
                                            placeholder={i18n.t("wb.hdrValue")}
                                            spellcheck="false"
                                            bind:value={row.v}
                                        />
                                        <button
                                            type="button"
                                            class="kdel rp-hdel"
                                            data-hdel
                                            title={i18n.t("common.delete")}
                                            aria-label={i18n.t("common.delete")}
                                            onclick={() => removeHeaderRow(i)}
                                        >
                                            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"><path d="M6 6l12 12M18 6 6 18" /></svg>
                                        </button>
                                    </div>
                                {/each}
                            </div>
                            <button type="button" class="kv-add rp-add" onclick={addHeaderRow}>
                                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9"><path d="M12 5v14M5 12h14" /></svg>
                                {i18n.t("wb.hdrAdd")}
                            </button>
                        </div>
                    {:else}
                        <textarea
                            id="replay-headers"
                            class="rp-json"
                            spellcheck="false"
                            bind:value={replayHeadersJson}
                            oninput={() => (headerError = "")}
                        ></textarea>
                    {/if}
                    {#if headerError}<div class="hdr-err show" role="alert">{headerError}</div>{/if}
                </section>
                <section class="rp-section">
                    <header class="rp-section-head"><h4>{i18n.t("wb.body")}</h4></header>
                    <textarea class="rp-body" spellcheck="false" bind:value={replayBody}></textarea>
                </section>
            </div>
            <div class="modal-foot">
                <button class="tbtn" onclick={() => submitReplay(false)}>{i18n.t("wb.rpOriginal")}</button>
                <button class="tbtn primary" onclick={() => submitReplay(true)}>{i18n.t("wb.rpEdited")}</button>
            </div>
        </dialog>
    </div>
{/if}
