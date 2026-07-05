<script lang="ts">
    import { onDestroy, onMount } from "svelte";
    import { trafficStore } from "$lib/stores/trafficStore";
    import { serviceStore } from "$lib/stores/serviceStore";
    import { invoke } from "@tauri-apps/api/core";
    import type { TrafficRecord } from "$lib/types/traffic";

    // ── Reactive store subscription ──
    let records = $state(trafficStore.getState().records);

    const unsubscribeTraffic = trafficStore.subscribe((s) => {
        records = s.records;
    });

    // Filter only Pcap-type records
    let pcapRecords = $derived(records.filter((r) => r.type === "Pcap"));

    // ── Device list ──
    interface NetDevice {
        name: string;
        description: string;
        addresses: string[];
    }
    let devices = $state<NetDevice[]>([]);
    let selectedDevice = $state("");
    let bpfFilter = $state("");
    let selectedId = $state<string | null>(null);
    let selectedRange = $state<{ offset: number; length: number } | null>(null);
    let workspaceElement: HTMLDivElement;
    let detailHeight = $state(220);
    let hexWidth = $state(380);
    let resizing = $state<"detail" | "hex" | null>(null);

    let selectedPkt = $derived(
        pcapRecords.find((r) => r.id === selectedId) ?? null,
    );

    onMount(async () => {
        // Load device list
        try {
            devices = await invoke<NetDevice[]>("list_devices");
            if (devices.length > 0) selectedDevice = devices[0].name;
        } catch (e) {
            console.warn("Failed to list devices:", e);
        }
    });

    // ── Capture control ──
    let running = $state(serviceStore.getState().isRunning);
    let serviceStatus = $state(serviceStore.getState().status);
    let serviceError = $state(serviceStore.getState().lastError);
    const unsubscribeService = serviceStore.subscribe((s) => {
        running = s.isRunning;
        serviceStatus = s.status;
        serviceError = s.lastError;
    });
    onDestroy(() => {
        unsubscribeTraffic();
        unsubscribeService();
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

    function resizePane(event: MouseEvent) {
        if (!resizing || !workspaceElement) return;
        const bounds = workspaceElement.getBoundingClientRect();
        if (resizing === "detail") {
            detailHeight = Math.max(
                160,
                Math.min(420, bounds.bottom - event.clientY),
            );
            return;
        }
        const maxHexWidth = Math.max(280, Math.min(520, bounds.width - 280));
        hexWidth = Math.max(
            280,
            Math.min(maxHexWidth, bounds.right - event.clientX),
        );
    }

    // ── Protocol colors ──
    function protoClass(p: string): string {
        switch (p.toUpperCase()) {
            case "TCP":
                return "text-[var(--color-green)]";
            case "UDP":
                return "text-[var(--color-green)]";
            case "DNS":
                return "text-[var(--color-cyan)]";
            case "HTTP":
                return "text-[var(--color-pink)]";
            case "HTTPS":
            case "TLS":
            case "TLSv1.3":
                return "text-[var(--color-violet)]";
            case "ICMP":
            case "ICMPv6":
                return "text-[var(--color-amber)]";
            case "SSH":
                return "text-[var(--color-text-dim)]";
            case "ARP":
                return "text-[var(--color-text-muted)]";
            case "MDNS":
            case "SSDP":
                return "text-[var(--color-text-muted)]";
            default:
                return "text-[var(--color-text-muted)]";
        }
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

    function hexLines(bytes: number[] | undefined) {
        if (!bytes) return [];
        const lines = [];
        for (let offset = 0; offset < bytes.length; offset += 16) {
            lines.push({ offset, bytes: bytes.slice(offset, offset + 16) });
        }
        return lines;
    }

    function selectedByte(offset: number) {
        return (
            selectedRange &&
            offset >= selectedRange.offset &&
            offset < selectedRange.offset + selectedRange.length
        );
    }
</script>

<div class="mode-panel">
    <div class="mode-panel-toolbar pcap-toolbar">
        <span class="eyebrow">Packet Filter</span>
        {#if devices.length > 0}
            <select class="field device-field" bind:value={selectedDevice}>
                {#each devices as d}
                    <option value={d.name}>{d.name} — {d.description}</option>
                {/each}
            </select>
        {:else}
            <input
                class="field mono device-field"
                placeholder="No devices found"
                disabled
            />
        {/if}
        <input
            class="field mono bpf-field"
            placeholder="e.g. tcp port 443"
            bind:value={bpfFilter}
        />
        <span class="count">{pcapRecords.length} packets</span>
        <button
            class="btn"
            class:primary={!running}
            disabled={serviceStatus === "Starting" ||
                serviceStatus === "Stopping" ||
                !selectedDevice}
            onclick={toggleCapture}
        >
            {serviceStatus === "Starting"
                ? "Starting…"
                : serviceStatus === "Stopping"
                  ? "Stopping…"
                  : running
                    ? "● Stop"
                    : "▶ Capture"}
        </button>
    </div>

    {#if serviceError}
        <div class="pcap-error" role="alert">{serviceError}</div>
    {/if}

    <div
        class="pcap-workspace"
        bind:this={workspaceElement}
        style="--detail-height:{detailHeight}px; --hex-width:{hexWidth}px"
    >
        <div class="pcap-table-wrap">
            <table class="packet-table">
                <colgroup>
                    <col class="packet-col-number" />
                    <col class="packet-col-time" />
                    <col class="packet-col-address" />
                    <col class="packet-col-address" />
                    <col class="packet-col-protocol" />
                    <col class="packet-col-length" />
                    <col />
                </colgroup>
                <thead>
                    <tr>
                        <th>No.</th>
                        <th>Time</th>
                        <th>Source</th>
                        <th>Destination</th>
                        <th>Protocol</th>
                        <th>Length</th>
                        <th>Info</th>
                    </tr>
                </thead>
                <tbody>
                    {#each pcapRecords as pkt, i}
                        {@const raw = pkt.raw}
                        <tr
                            class:selected={selectedId === pkt.id}
                            onclick={() => {
                                selectedId = pkt.id;
                                selectedRange = null;
                            }}
                        >
                            <td class="numeric">{i + 1}</td>
                            <td>{timeStr(raw?.timestamp)}</td>
                            <td>{raw?.source || "—"}</td>
                            <td>{raw?.destination || "—"}</td>
                            <td class={protoClass(raw?.protocol || "")}
                                >{raw?.protocol || "—"}</td
                            >
                            <td class="numeric">{raw?.size || 0}</td>
                            <td class="packet-info"
                                >{pkt.path || pkt.title || "—"}</td
                            >
                        </tr>
                    {/each}
                    {#if pcapRecords.length === 0}
                        <tr
                            ><td
                                colspan="7"
                                class="text-center text-[var(--color-text-dim)] py-4"
                                >No packets captured. Click "Capture" to start.</td
                            ></tr
                        >
                    {/if}
                </tbody>
            </table>
        </div>

        <button
            class="pane-resize pane-resize-row"
            aria-label="Resize packet details"
            onmousedown={(event) => {
                resizing = "detail";
                event.preventDefault();
            }}
        ></button>

        <div class="pcap-detail-pane">
            <div class="packet-tree">
                {#if selectedPkt && selectedPkt.raw}
                    <div class="pl-0">
                        <button
                            class="packet-node packet-layer"
                            onclick={() =>
                                (selectedRange = {
                                    offset: 0,
                                    length: selectedPkt.raw!.captured_length,
                                })}
                        >
                            <span class="packet-chevron">▾</span><span
                                class="packet-node-title">Packet</span
                            >
                            <span
                                >: {selectedPkt.raw.size} bytes{selectedPkt.raw
                                    .truncated
                                    ? " (truncated)"
                                    : ""}</span
                            >
                        </button>
                        {#each selectedPkt.raw.layers as layer}
                            <button
                                class="packet-node packet-layer"
                                onclick={() =>
                                    (selectedRange = {
                                        offset: layer.offset,
                                        length: layer.length,
                                    })}
                            >
                                <span class="packet-chevron">▾</span><span
                                    class="packet-node-title">{layer.name}</span
                                ><span>: {layer.summary}</span>
                            </button>
                            {#each layer.fields as field}
                                <button
                                    class="packet-node packet-field"
                                    onclick={() =>
                                        (selectedRange = {
                                            offset: field.offset,
                                            length: field.length,
                                        })}
                                >
                                    <span class="packet-node-title"
                                        >{field.name}</span
                                    ><span>: {field.value}</span>
                                </button>
                            {/each}
                        {/each}
                    </div>
                {:else if pcapRecords.length > 0}
                    <div class="packet-node text-[var(--color-text-dim)]">
                        Select a packet to view details
                    </div>
                {:else}
                    <div class="packet-node text-[var(--color-text-dim)]">
                        No packets captured yet
                    </div>
                {/if}
            </div>
            <button
                class="pane-resize pane-resize-column"
                aria-label="Resize hex pane"
                onmousedown={(event) => {
                    resizing = "hex";
                    event.preventDefault();
                }}
            ></button>
            <div class="hex-pane">
                {#if selectedPkt?.raw}
                    <div class="hex-dump" aria-label="Packet bytes">
                        {#each hexLines(selectedPkt.raw.raw_bytes) as line}
                            <div class="hex-line">
                                <span class="hex-offset"
                                    >{line.offset
                                        .toString(16)
                                        .padStart(8, "0")}</span
                                ><span class="hex-values"
                                    >{#each line.bytes as byte, index}<button
                                            class:selected={selectedByte(
                                                line.offset + index,
                                            )}
                                            onclick={() =>
                                                (selectedRange = {
                                                    offset: line.offset + index,
                                                    length: 1,
                                                })}
                                            >{byte
                                                .toString(16)
                                                .padStart(2, "0")}</button
                                        >{/each}</span
                                ><span class="hex-ascii"
                                    >{line.bytes
                                        .map((byte) =>
                                            byte >= 32 && byte <= 126
                                                ? String.fromCharCode(byte)
                                                : ".",
                                        )
                                        .join("")}</span
                                >
                            </div>
                        {/each}
                    </div>
                {:else}
                    <div class="text-[var(--color-text-dim)] text-[11px]">
                        Hex dump will appear here
                    </div>
                {/if}
            </div>
        </div>
    </div>
</div>

<svelte:window onmousemove={resizePane} onmouseup={() => (resizing = null)} />
