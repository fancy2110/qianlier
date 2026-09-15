<script lang="ts">
    import { onDestroy, onMount } from "svelte";
    import { trafficStore } from "$lib/stores/trafficStore";
    import { serviceStore } from "$lib/stores/serviceStore";
    import { invoke, isTauri } from "@tauri-apps/api/core";
    import { i18n } from "$lib/i18n/index.svelte";
    import { toast } from "$lib/stores/toast.svelte";
    import {
        createDesignRawTraffic,
        designCaptureStats,
        designPackets,
    } from "$lib/fixtures/design/packets";
    import type { RawTraffic, TrafficRecord } from "$lib/types/traffic";
    import { captureStatus } from "$lib/stores/captureStatus.svelte";

    interface NetDevice {
        name: string;
        description: string;
        addresses: string[];
        system?: boolean;
        active?: boolean;
    }

    const SYSTEM_DEVICE = "system-extension";

    const preview = !isTauri();

    let records = $state(trafficStore.getState().records);
    const unsubTraffic = trafficStore.subscribe((s) => (records = s.records));
    let liveCaptureRecords = $derived(records.filter((r) => r.type === "Capture"));

    // Preview dataset: the design packets projected to RawTraffic DTOs.
    let previewRunning = $state(true);
    let previewCaptureRecords = $state<TrafficRecord[]>(
        designPackets.map((p) => ({
            id: `design-pkt-${p.no}`,
            type: "Capture" as const,
            title: p.info,
            protocol: p.proto,
            sourceType: "capture",
            raw: {
                ...createDesignRawTraffic(p),
                metadata: { no: String(p.no), time: p.t, app: p.app ?? "" },
            },
        })),
    );
    let captureRecords = $derived(
        preview ? previewCaptureRecords : liveCaptureRecords,
    );

    const previewInterfaces: NetDevice[] = [
        { name: "en0", description: "Wi-Fi", addresses: ["192.168.1.24"] },
        { name: "en1", description: "Ethernet", addresses: ["10.0.0.6"] },
        { name: "utun4", description: "Tunnel", addresses: [] },
    ];
    let devices = $state<NetDevice[]>([]);
    let selectedDevice = $state(preview ? "en0" : "");
    let bpfFilter = $state("");
    let promiscuous = $state(true);
    let selectedId = $state(preview ? "design-pkt-1842" : null);
    let selectedRange = $state<{ offset: number; length: number } | null>(null);
    let decMax = $state(false);
    let detailRatio = $state(0.42);
    let hexRatio = $state(0.46);
    let resizing = $state<"row" | "col" | null>(null);
    let rootEl: HTMLElement;
    let splitEl: HTMLElement;
    let decBodyEl: HTMLElement;

    let running = $state(serviceStore.getState().isRunning);
    let serviceStatus = $state(serviceStore.getState().status);
    let serviceError = $state(serviceStore.getState().lastError);
    let droppedCount = $state(serviceStore.getState().droppedCount);
    let startedAt = $state<number | null>(null);
    let now = $state(Date.now());
    const unsubService = serviceStore.subscribe((s) => {
        if (!running && s.isRunning) startedAt = Date.now();
        if (running && !s.isRunning) startedAt = null;
        running = s.isRunning;
        serviceStatus = s.status;
        serviceError = s.lastError;
        droppedCount = s.droppedCount;
    });
    let ticker = $state<ReturnType<typeof setInterval>>();

    let liveTlsCount = $derived(
        captureRecords.filter((r) =>
            ["TLS", "TLSv13", "HTTPS", "QUIC"].includes(r.raw?.protocol ?? ""),
        ).length,
    );
    let liveTotalBytes = $derived(
        captureRecords.reduce((sum, record) => sum + (record.raw?.size ?? 0), 0),
    );
    let liveRate = $derived.by(() => {
        now;
        if (!startedAt) return 0;
        const seconds = Math.max(1, Math.floor((now - startedAt) / 1000));
        return Math.round(captureRecords.length / seconds);
    });
    let selectedPkt = $derived(
        captureRecords.find((r) => r.id === selectedId) ?? null,
    );
    let selectedIndex = $derived(
        selectedPkt ? captureRecords.findIndex((r) => r.id === selectedPkt.id) : -1,
    );
    const capturing = $derived(preview ? previewRunning : running);
    const selectedNo = $derived(
        selectedPkt?.raw?.metadata?.no
            ? Number(selectedPkt.raw.metadata.no)
            : selectedIndex >= 0
              ? selectedIndex + 1
              : null,
    );

    $effect(() => {
        captureStatus.setStatus({
            running: capturing,
            iface: selectedDevice,
            filter: bpfFilter.trim(),
            selectedNo,
        });
    });

    $effect(() => {
        if (!isTauri() || running) return;
        serviceStore.getState().setCaptureTarget(
            selectedDevice,
            selectedDevice === SYSTEM_DEVICE ? undefined : bpfFilter.trim() || undefined,
            promiscuous,
        );
    });

    onMount(async () => {
        if (isTauri()) {
            try {
                devices = await invoke<NetDevice[]>("list_devices");
            } catch {
                devices = [];
            }
            selectedDevice =
                devices.find((d) => d.system)?.name ?? devices[0]?.name ?? "";
        } else {
            devices = previewInterfaces;
        }
        ticker = setInterval(() => (now = Date.now()), 1000);
    });
    onDestroy(() => {
        unsubTraffic();
        unsubService();
        if (ticker) clearInterval(ticker);
    });

    async function toggleCapture() {
        if (preview) {
            previewRunning = !previewRunning;
            return;
        }
        if (running) {
            await serviceStore.getState().stopCapture();
        } else {
            // `start_capture` performs the NEFilterManager activation itself;
            // no separate pre-flight IPC is required and avoids a 60-second wait
            // when the filter is already active but this process has not loaded it.
            try {
                await serviceStore
                    .getState()
                    .startCapture(
                        selectedDevice,
                        selectedDevice === SYSTEM_DEVICE ? undefined : bpfFilter || undefined,
                        promiscuous,
                    );
                devices = await invoke<NetDevice[]>("list_devices");
            } catch (e) {
                const msg = typeof e === "string" ? e : String(e);
                toast(msg);
            }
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

    function saveCapture() {
        if (preview) {
            toast(i18n.t("capture.saved"));
            return;
        }
        toast(i18n.t("capture.saveSoon"));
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

    function formatBytes(bytes: number): string {
        if (bytes < 1024) return `${bytes} B`;
        const units = ["KB", "MB", "GB"];
        let value = bytes;
        let unitIndex = -1;
        do {
            value /= 1024;
            unitIndex += 1;
        } while (value >= 1024 && unitIndex < units.length - 1);
        return `${value.toFixed(value < 10 ? 1 : 0)} ${units[unitIndex]}`;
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
        return selectedRange.length >= (selectedPkt?.raw?.captured_length ?? 0)
            ? "hl"
            : "field-hl";
    }

    /** Smallest field range containing the byte (hex → tree reverse link). */
    function fieldAtOffset(index: number): { offset: number; length: number } | null {
        const raw = selectedPkt?.raw;
        if (!raw) return null;
        let best: { offset: number; length: number } | null = null;
        for (const layer of raw.layers) {
            for (const f of layer.fields) {
                if (f.length <= 0) continue;
                if (index >= f.offset && index < f.offset + f.length) {
                    if (!best || f.length < best.length) {
                        best = { offset: f.offset, length: f.length };
                    }
                }
            }
        }
        return best;
    }

    function copyHex() {
        const bytes = selectedPkt?.raw?.raw_bytes;
        if (!bytes) return;
        const text = bytes.map((b) => b.toString(16).padStart(2, "0")).join(" ");
        void navigator.clipboard?.writeText(text).then(
            () => toast(i18n.t("capture.copied")),
            () => toast(text.slice(0, 64)),
        );
    }

    function selectPacket(pkt: TrafficRecord) {
        selectedId = pkt.id;
        selectedRange = pkt.raw
            ? { offset: 0, length: pkt.raw.captured_length }
            : null;
    }

    function pktNo(pkt: TrafficRecord, index: number): string {
        return pkt.raw?.metadata?.no ?? String(index + 1);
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

<div class="capture-page" bind:this={rootEl}>
    <div class="capture-toolbar">
        <div class="tb-cluster">
            <select class="iface-select" bind:value={selectedDevice} disabled={!preview && running}>
                {#if devices.length > 0}
                    {#each devices as d (d.name)}
                        <option value={d.name}>
                            {d.name}{d.description ? ` · ${d.description}` : ""}{d.system ? (d.active ? ` · ${i18n.t("capture.sys.enabled")}` : ` · ${i18n.t("capture.sys.needsApproval")}`) : ""}{!d.system && d.addresses[0]
                                ? ` · ${d.addresses[0]}`
                                : ""}
                        </option>
                    {/each}
                {:else}
                    <option disabled value="">{i18n.t("capture.noIface")}</option>
                {/if}
            </select>
            <label class="promisc">
                <span class="switch">
                    <input type="checkbox" bind:checked={promiscuous} disabled={selectedDevice === SYSTEM_DEVICE} />
                    <span class="track"></span>
                </span>
                <span class="promisc-lbl">{i18n.t("capture.promisc")}</span>
            </label>
            <span class="tb-sep" aria-hidden="true"></span>
            {#if preview}
                <span class="tb-chip">
                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                        <rect x="7" y="2.5" width="10" height="19" rx="2.2" />
                        <path d="M11 18.5h2" />
                    </svg>
                    2 {i18n.lang === "en" ? "devices" : "台设备"}
                </span>
                <span class="tb-chip">
                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                        <circle cx="12" cy="12" r="8" />
                        <path d="m15 9-4 2v4" />
                    </svg>
                    {i18n.t("scope.label")}
                    <b>{i18n.t("scope.all")}</b>
                </span>
            {/if}
        </div>
        <div class="search capture-bpf">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                <path d="m4 10 8-6 8 6M6 9v11h12V9" />
            </svg>
            <input
                bind:value={bpfFilter}
                placeholder={selectedDevice === SYSTEM_DEVICE
                    ? i18n.t("capture.system")
                    : i18n.t("capture.bpfPh")}
                autocomplete="off"
                disabled={selectedDevice === SYSTEM_DEVICE}
            />
        </div>
        <div class="toolbar-right tb-cluster">
            <button class="tbtn" onclick={saveCapture}>
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                    <path d="M12 4v12M7.5 11.5 12 16l4.5-4.5" />
                    <path d="M4 16v3.5A1.5 1.5 0 0 0 5.5 21h13a1.5 1.5 0 0 0 1.5-1.5V16" />
                </svg>
                <span class="lbl">{i18n.t("capture.save")}</span>
            </button>
            <button
                class="tbtn"
                class:capture-start={!capturing}
                class:capture-stop={capturing}
                disabled={!preview &&
                    (serviceStatus === "Starting" ||
                        serviceStatus === "Stopping" ||
                        (!running && !selectedDevice))}
                onclick={toggleCapture}
            >
                {#if capturing}
                    <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                        <rect x="6.5" y="6.5" width="11" height="11" rx="1.5" />
                    </svg>
                {:else}
                    <svg viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
                        <path d="M8 5.5v13l11-6.5z" />
                    </svg>
                {/if}
                <span class="lbl">
                    {!preview && serviceStatus === "Starting"
                        ? "…"
                        : capturing
                          ? i18n.t("cap.stop")
                          : i18n.t("cap.start")}
                </span>
            </button>
        </div>
    </div>

    {#if serviceError}
        <div class="capture-error" role="alert">{serviceError}</div>
    {/if}

    <div class="metric-strip">
        {#if preview}
            <div class="metric">
                <span class="ml">{i18n.t("capture.m.packets")}</span>
                <span class="mv">
                    {designCaptureStats.visible.toLocaleString()}<small>/ {designCaptureStats.total.toLocaleString()}</small>
                </span>
            </div>
            <div class="metric">
                <span class="ml">{i18n.t("capture.m.rate")}</span>
                <span class="mv">{designCaptureStats.rate}<small>{designCaptureStats.rateUnit}</small></span>
            </div>
            <div class="metric">
                <span class="ml">{i18n.t("capture.m.dropped")}</span>
                <span class="mv">{designCaptureStats.dropped}</span>
            </div>
            <div class="metric">
                <span class="ml">{i18n.t("capture.m.tls")}</span>
                <span class="mv">{designCaptureStats.tlsPercent}<small>%</small></span>
            </div>
            <div class="metric">
                <span class="ml">{i18n.t("capture.m.duration")}</span>
                <span class="mv">{designCaptureStats.duration}</span>
            </div>
        {:else}
            <div class="metric">
                <span class="ml">{i18n.t("capture.m.packets")}</span>
                <span class="mv">
                    {captureRecords.length}<small>{formatBytes(liveTotalBytes)}</small>
                </span>
            </div>
            <div class="metric">
                <span class="ml">{i18n.t("capture.m.rate")}</span>
                <span class="mv">{liveRate}<small>pkt/s</small></span>
            </div>
            <div class="metric">
                <span class="ml">{i18n.t("capture.m.dropped")}</span>
                <span class="mv">{droppedCount}</span>
            </div>
            <div class="metric">
                <span class="ml">{i18n.t("capture.m.tls")}</span>
                <span class="mv">{liveTlsCount}</span>
            </div>
            <div class="metric">
                <span class="ml">{i18n.t("capture.m.duration")}</span>
                <span class="mv">{durationStr()}</span>
            </div>
        {/if}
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
                        <th class="pnum">{i18n.t("capture.c.no")}</th>
                        <th>{i18n.t("capture.c.time")}</th>
                        <th>{i18n.t("capture.c.src")}</th>
                        <th>{i18n.t("capture.c.dst")}</th>
                        <th>{i18n.t("capture.c.proto")}</th>
                        <th style="width:60px">{i18n.t("capture.c.len")}</th>
                        <th>{i18n.t("capture.c.info")}</th>
                    </tr>
                </thead>
                <tbody>
                    {#each captureRecords as pkt, i (pkt.id)}
                        {@const raw = pkt.raw}
                        <tr
                            class:selected={selectedId === pkt.id}
                            onclick={() => selectPacket(pkt)}
                        >
                            <td class="pnum">{pktNo(pkt, i)}</td>
                            <td>{preview ? (raw?.metadata?.time ?? "") : timeStr(raw?.timestamp)}</td>
                            <td>{raw?.source || "—"}</td>
                            <td>{raw?.destination || "—"}</td>
                            <td class={protoClass(raw?.protocol || "")}>
                                {raw?.protocol || "—"}
                            </td>
                            <td>{raw?.size ?? 0}</td>
                            <td class="info">
                                {#if raw?.metadata?.app}
                                    <span class="pkt-app">{raw.metadata.app}</span>
                                {/if}
                                {pkt.title || raw?.protocol || "—"}
                            </td>
                        </tr>
                    {/each}
                    {#if captureRecords.length === 0}
                        <tr>
                            <td colspan="7" class="empty-state" style="border:0">
                                <p>{i18n.t("capture.empty")}</p>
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
            aria-label={i18n.t("capture.a.resizeV")}
            onmousedown={(e) => {
                resizing = "row";
                e.preventDefault();
            }}
        ></button>

        <section class="decoder" aria-label={i18n.t("capture.dec.aria")}>
            <header class="dec-head">
                {#if selectedPkt?.raw}
                    {@const no = pktNo(selectedPkt, selectedIndex)}
                    <div class="dec-title">
                        <span class="dt-no">#{no}</span>
                        <span class="dt-meta">
                            {preview
                                ? `${selectedPkt.raw.protocol} · ${selectedPkt.raw.source} → ${selectedPkt.raw.destination}`
                                : `${selectedPkt.raw.source} → ${selectedPkt.raw.destination}`}
                        </span>
                        <span class="dt-len">{selectedPkt.raw.size} B</span>
                    </div>
                {:else}
                    <div class="dec-title">
                        <span class="dt-meta">{i18n.t("capture.dec.empty")}</span>
                    </div>
                {/if}
                <div class="dec-actions">
                    <button class="hbtn" title={i18n.t("capture.a.copyHex")} onclick={copyHex}>
                        <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.7">
                            <rect x="8" y="8" width="12" height="12" rx="2" />
                            <path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2" />
                        </svg>
                    </button>
                    <button
                        class="hbtn"
                        title={decMax ? i18n.t("capture.a.restore") : i18n.t("capture.a.maximize")}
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
                                            disabled={field.length <= 0}
                                            title={field.length > 0 ? i18n.t("capture.f.hint") : ""}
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
                        <div class="hex-empty">{i18n.t("capture.dec.empty")}</div>
                    {/if}
                </div>

                <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
                <button
                    type="button"
                    class="rhandle rhandle-v"
                    aria-label={i18n.t("capture.a.resizeH")}
                    onmousedown={(e) => {
                        resizing = "col";
                        e.preventDefault();
                    }}
                ></button>

                <div class="hex-pane">
                    {#if selectedPkt?.raw}
                        {#each hexLines(selectedPkt.raw.raw_bytes) as line, li (li)}
                            <div class="hex-row">
                                <span class="off">0x{line.offset
                                    .toString(16)
                                    .padStart(4, "0")}</span>
                                {#each line.bytes as byte, bi (bi)}
                                    {@const st = byteState(line.offset + bi)}
                                    <button
                                        type="button"
                                        class="hb in-layer {st}"
                                        onclick={() => {
                                            const linked = fieldAtOffset(line.offset + bi);
                                            selectedRange = linked ?? {
                                                offset: line.offset + bi,
                                                length: 1,
                                            };
                                        }}
                                    >
                                        {byte.toString(16).padStart(2, "0")}
                                    </button>
                                {/each}
                                <span class="hasc">
                                    {line.bytes
                                        .map((b) =>
                                            b >= 32 && b < 127
                                                ? String.fromCharCode(b)
                                                : ".",
                                        )
                                        .join("")}
                                </span>
                            </div>
                        {/each}
                    {:else}
                        <div class="hex-empty">{i18n.t("capture.dec.empty")}</div>
                    {/if}
                </div>
            </div>
        </section>
    </div>
</div>
