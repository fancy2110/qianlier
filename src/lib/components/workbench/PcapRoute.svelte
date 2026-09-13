<script lang="ts">
    import { onDestroy, onMount } from "svelte";
    import { trafficStore } from "$lib/stores/trafficStore";
    import { serviceStore } from "$lib/stores/serviceStore";
    import { invoke, isTauri } from "@tauri-apps/api/core";
    import { i18n } from "$lib/i18n/index.svelte";
    import { toast } from "$lib/stores/toast.svelte";

    interface NetDevice {
        name: string;
        description: string;
        addresses: string[];
    }

    let records = $state(trafficStore.getState().records);
    const unsubTraffic = trafficStore.subscribe((s) => (records = s.records));
    let pcapRecords = $derived(records.filter((r) => r.type === "Pcap"));

    let devices = $state<NetDevice[]>([]);
    let selectedDevice = $state("");
    let bpfFilter = $state("");
    let selectedId = $state<string | null>(null);
    let selectedRange = $state<{ offset: number; length: number } | null>(null);
    let decMax = $state(false);
    let detailRatio = $state(0.42); // fraction of height for decoder
    let hexRatio = $state(0.46); // fraction of decoder width for hex
    let resizing = $state<"row" | "col" | null>(null);
    let rootEl: HTMLElement;
    let splitEl: HTMLElement;
    let decBodyEl: HTMLElement;

    let running = $state(serviceStore.getState().isRunning);
    let serviceStatus = $state(serviceStore.getState().status);
    let serviceError = $state(serviceStore.getState().lastError);
    const startedAt = $state<number | null>(null);
    let now = $state(Date.now());
    const unsubService = serviceStore.subscribe((s) => {
        running = s.isRunning;
        serviceStatus = s.status;
        serviceError = s.lastError;
    });
    let ticker = $state<ReturnType<typeof setInterval>>();

    let selectedPkt = $derived(
        pcapRecords.find((r) => r.id === selectedId) ?? null,
    );
    let selectedIndex = $derived(
        selectedPkt ? pcapRecords.findIndex((r) => r.id === selectedPkt.id) : -1,
    );

    onMount(async () => {
        if (isTauri()) {
            try {
                devices = await invoke<NetDevice[]>("list_devices");
            } catch {
                devices = [];
            }
        }
        if (devices.length > 0) selectedDevice = devices[0].name;
        ticker = setInterval(() => (now = Date.now()), 1000);
    });
    onDestroy(() => {
        unsubTraffic();
        unsubService();
        if (ticker) clearInterval(ticker);
    });

    async function toggleCapture() {
        if (running) {
            await serviceStore.getState().stop();
        } else {
            await serviceStore
                .getState()
                .startPcap(selectedDevice, bpfFilter || undefined);
        }
    }

    function onMove(e: MouseEvent) {
        if (resizing === "row" && splitEl) {
            const r = splitEl.getBoundingClientRect();
            const frac = (r.bottom - e.clientY) / r.height;
            detailRatio = Math.min(0.7, Math.max(0.2, frac));
        } else if (resizing === "col" && decBodyEl) {
            const r = decBodyEl.getBoundingClientRect();
            const frac = (r.right - e.clientX) / r.width;
            hexRatio = Math.min(0.7, Math.max(0.2, frac));
        }
    }

    function savePcap() {
        // PCAP file export is not implemented as an IPC command yet.
        toast(i18n.t("pcap.saveSoon"));
    }

    function protoClass(p: string): string {
        const key = (p || "").toUpperCase().split("/")[0].replace(".", "");
        return `proto-${key}`;
    }

    function timeStr(ts: number | undefined): string {
        if (!ts) return "--:--:--.---";
        const d = new Date(ts);
        return (
            d.toTimeString().split(" ")[0] +
            "." +
            d.getMilliseconds().toString().padStart(3, "0")
        );
    }

    function durationStr(): string {
        if (!running) return "00:00";
        const secs = Math.max(0, Math.floor((now - (startedAt ?? now)) / 1000));
        const mm = Math.floor(secs / 60)
            .toString()
            .padStart(2, "0");
        const ss = (secs % 60).toString().padStart(2, "0");
        return `${mm}:${ss}`;
    }

    function hexLines(bytes: number[] | undefined) {
        if (!bytes) return [];
        const lines = [];
        for (let offset = 0; offset < bytes.length; offset += 16) {
            lines.push({ offset, bytes: bytes.slice(offset, offset + 16) });
        }
        return lines;
    }

    function byteState(offset: number): "" | "hl" | "field-hl" {
        if (!selectedRange) return "";
        const inSel =
            offset >= selectedRange.offset &&
            offset < selectedRange.offset + selectedRange.length;
        if (!inSel) return "";
        // Field-level ranges shorter than the whole packet get the warn tone.
        return selectedRange.length >= (selectedPkt?.raw?.captured_length ?? 0)
            ? "hl"
            : "field-hl";
    }

    function copyHex() {
        const bytes = selectedPkt?.raw?.raw_bytes;
        if (!bytes) return;
        const text = bytes.map((b) => b.toString(16).padStart(2, "0")).join(" ");
        void navigator.clipboard?.writeText(text).then(
            () => toast(i18n.t("pcap.copied")),
            () => toast(text.slice(0, 64)),
        );
    }

    let splitStyle = $derived(
        decMax
            ? ""
            : `grid-template-rows:minmax(0,${(1 - detailRatio).toFixed(3)}fr) 5px minmax(0,${detailRatio.toFixed(3)}fr)`,
    );
    let decBodyStyle = $derived(
        `grid-template-columns:minmax(0,${(1 - hexRatio).toFixed(3)}fr) 5px minmax(0,${hexRatio.toFixed(3)}fr)`,
    );
</script>

<svelte:window
    onmousemove={onMove}
    onmouseup={() => (resizing = null)}
/>

<div class="pcap-page" bind:this={rootEl}>
    <div class="pcap-toolbar">
        <div class="tb-cluster">
            {#if devices.length > 0}
                <select class="iface-select" bind:value={selectedDevice}>
                    {#each devices as d (d.name)}
                        <option value={d.name}>
                            {d.name}{d.description ? ` · ${d.description}` : ""}{d.addresses[0]
                                ? ` · ${d.addresses[0]}`
                                : ""}
                        </option>
                    {/each}
                </select>
            {:else}
                <select class="iface-select" disabled>
                    <option>{i18n.t("pcap.noIface")}</option>
                </select>
            {/if}
            <label class="promisc">
                <span class="switch">
                    <input type="checkbox" checked disabled />
                    <span class="track"></span>
                </span>
                <span class="promisc-lbl">{i18n.t("pcap.promisc")}</span>
            </label>
            <span class="tb-sep" aria-hidden="true"></span>
        </div>
        <div class="search pcap-bpf">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                <path d="m4 10 8-6 8 6M6 9v11h12V9" />
            </svg>
            <input bind:value={bpfFilter} placeholder={i18n.t("pcap.bpfPh")} autocomplete="off" />
        </div>
        <div class="toolbar-right tb-cluster">
            <button class="tbtn" onclick={savePcap}>
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                    <path d="M12 4v12M7.5 11.5 12 16l4.5-4.5" />
                    <path d="M4 16v3.5A1.5 1.5 0 0 0 5.5 21h13a1.5 1.5 0 0 0 1.5-1.5V16" />
                </svg>
                <span class="lbl">{i18n.t("pcap.save")}</span>
            </button>
            <button
                class="tbtn"
                class:capture-start={!running}
                class:capture-stop={running}
                disabled={serviceStatus === "Starting" ||
                    serviceStatus === "Stopping" ||
                    (!running && !selectedDevice)}
                onclick={toggleCapture}
            >
                {#if running}
                    <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                        <rect x="6.5" y="6.5" width="11" height="11" rx="1.5" />
                    </svg>
                {:else}
                    <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                        <path d="M8 5.5v13l11-6.5z" />
                    </svg>
                {/if}
                <span class="lbl">
                    {serviceStatus === "Starting"
                        ? "…"
                        : running
                          ? i18n.t("cap.stop")
                          : i18n.t("cap.start")}
                </span>
            </button>
        </div>
    </div>

    {#if serviceError}
        <div class="pcap-error" role="alert">{serviceError}</div>
    {/if}

    <div class="metric-strip">
        <div class="metric">
            <span class="ml">{i18n.t("pcap.m.packets")}</span>
            <span class="mv">{pcapRecords.length}</span>
        </div>
        <div class="metric">
            <span class="ml">{i18n.t("pcap.m.rate")}</span>
            <span class="mv">—</span>
        </div>
        <div class="metric">
            <span class="ml">{i18n.t("pcap.m.dropped")}</span>
            <span class="mv">—</span>
        </div>
        <div class="metric">
            <span class="ml">{i18n.t("pcap.m.tls")}</span>
            <span class="mv">
                {pcapRecords.filter((r) =>
                    ["TLS", "HTTPS", "QUIC"].includes(r.raw?.protocol ?? ""),
                ).length}
            </span>
        </div>
        <div class="metric">
            <span class="ml">{i18n.t("pcap.m.duration")}</span>
            <span class="mv">{durationStr()}</span>
        </div>
    </div>

    <div
        class="capture-split"
        class:dec-max={decMax}
        bind:this={splitEl}
        style={splitStyle}
    >
        <div class="pkt-wrap">
            <table class="data packets">
                <thead>
                    <tr>
                        <th class="pnum">{i18n.t("pcap.c.no")}</th>
                        <th>{i18n.t("pcap.c.time")}</th>
                        <th>{i18n.t("pcap.c.src")}</th>
                        <th>{i18n.t("pcap.c.dst")}</th>
                        <th>{i18n.t("pcap.c.proto")}</th>
                        <th style="width:60px">{i18n.t("pcap.c.len")}</th>
                        <th>{i18n.t("pcap.c.info")}</th>
                    </tr>
                </thead>
                <tbody>
                    {#each pcapRecords as pkt, i (pkt.id)}
                        {@const raw = pkt.raw}
                        <tr
                            class:selected={selectedId === pkt.id}
                            onclick={() => {
                                selectedId = pkt.id;
                                selectedRange = raw
                                    ? { offset: 0, length: raw.captured_length }
                                    : null;
                            }}
                        >
                            <td class="pnum">{i + 1}</td>
                            <td>{timeStr(raw?.timestamp)}</td>
                            <td>{raw?.source || "—"}</td>
                            <td>{raw?.destination || "—"}</td>
                            <td class={protoClass(raw?.protocol || "")}>
                                {raw?.protocol || "—"}
                            </td>
                            <td>{raw?.size ?? 0}</td>
                            <td class="info">
                                <span class="pkt-app">{pkt.sourceType || "PCAP"}</span>
                                {pkt.path || pkt.title || "—"}
                            </td>
                        </tr>
                    {/each}
                    {#if pcapRecords.length === 0}
                        <tr>
                            <td colspan="7" class="empty-state" style="border:0">
                                <p>{i18n.t("pcap.empty")}</p>
                            </td>
                        </tr>
                    {/if}
                </tbody>
            </table>
        </div>

        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <button
            type="button"
            class="rhandle rhandle-h"
            aria-label={i18n.t("pcap.a.resizeV")}
            onmousedown={(e) => {
                resizing = "row";
                e.preventDefault();
            }}
        ></button>

        <section class="decoder" aria-label={i18n.t("pcap.dec.aria")}>
            <header class="dec-head">
                {#if selectedPkt?.raw}
                    <div class="dec-title">
                        <span class="dt-no">#{selectedIndex + 1}</span>
                        <span class="dt-meta">
                            {selectedPkt.raw.source} → {selectedPkt.raw.destination}
                        </span>
                        <span class="dt-len">{selectedPkt.raw.size} B</span>
                    </div>
                {:else}
                    <div class="dec-title">
                        <span class="dt-meta">{i18n.t("pcap.dec.empty")}</span>
                    </div>
                {/if}
                <div class="dec-actions">
                    <button class="hbtn" title={i18n.t("pcap.a.copyHex")} onclick={copyHex}>
                        <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.7">
                            <rect x="8" y="8" width="12" height="12" rx="2" />
                            <path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2" />
                        </svg>
                    </button>
                    <button
                        class="hbtn"
                        title={decMax ? i18n.t("pcap.a.restore") : i18n.t("pcap.a.maximize")}
                        onclick={() => (decMax = !decMax)}
                    >
                        {#if decMax}
                            <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.7">
                                <path d="M4 9h5V4M20 9h-5V4M4 15h5v5M20 15h-5v5" />
                            </svg>
                        {:else}
                            <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.7">
                                <path d="M9 4H4v5M15 4h5v5M9 20H4v-5M15 20h5v-5" />
                            </svg>
                        {/if}
                    </button>
                </div>
            </header>
            <div class="dec-body" bind:this={decBodyEl} style={decBodyStyle}>
                <div class="tree-pane">
                    {#if selectedPkt?.raw}
                        {@const raw = selectedPkt.raw}
                        {#each raw.layers as layer, li (li)}
                            <details class="layer" open>
                                <summary>
                                    <span class="ltag">{layer.name}</span>
                                    <span class="lsum">{layer.summary}</span>
                                </summary>
                                <div class="layer-fields">
                                    {#each layer.fields as field, fi (fi)}
                                        <button
                                            type="button"
                                            class="lf linkable"
                                            class:row-hl={selectedRange?.offset === field.offset &&
                                                selectedRange?.length === field.length}
                                            onclick={() =>
                                                (selectedRange = {
                                                    offset: field.offset,
                                                    length: field.length,
                                                })}
                                        >
                                            <span class="lk">{field.name}</span>
                                            <span class="lv">{field.value}</span>
                                        </button>
                                    {/each}
                                </div>
                            </details>
                        {/each}
                    {:else}
                        <div class="hex-empty">{i18n.t("pcap.dec.empty")}</div>
                    {/if}
                </div>

                <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
                <button
                    type="button"
                    class="rhandle rhandle-v"
                    aria-label={i18n.t("pcap.a.resizeH")}
                    onmousedown={(e) => {
                        resizing = "col";
                        e.preventDefault();
                    }}
                ></button>

                <div class="hex-pane">
                    {#if selectedPkt?.raw}
                        {#each hexLines(selectedPkt.raw.raw_bytes) as line, li (li)}
                            <div>
                                <span class="off">{line.offset
                                    .toString(16)
                                    .padStart(8, "0")}</span>
                                {#each line.bytes as byte, bi (bi)}
                                    {@const st = byteState(line.offset + bi)}
                                    <button
                                        type="button"
                                        class="hb in-layer {st}"
                                        onclick={() =>
                                            (selectedRange = {
                                                offset: line.offset + bi,
                                                length: 1,
                                            })}
                                    >
                                        {byte.toString(16).padStart(2, "0")}
                                    </button>
                                {/each}
                            </div>
                        {/each}
                    {:else}
                        <div class="hex-empty">{i18n.t("pcap.dec.empty")}</div>
                    {/if}
                </div>
            </div>
        </section>
    </div>
</div>
