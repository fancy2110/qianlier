<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { trafficStore } from '$lib/stores/trafficStore';
  import { serviceStore } from '$lib/stores/serviceStore';
  import { invoke } from '@tauri-apps/api/core';
  import type { TrafficRecord } from '$lib/types/traffic';

  // ── Reactive store subscription ──
  let records = $state(trafficStore.getState().records);

  const unsubscribeTraffic = trafficStore.subscribe((s) => {
    records = s.records;
  });

  // Filter only Pcap-type records
  let pcapRecords = $derived(records.filter(r => r.type === 'Pcap'));

  // ── Device list ──
  interface NetDevice { name: string; description: string; addresses: string[]; }
  let devices = $state<NetDevice[]>([]);
  let selectedDevice = $state('');
  let bpfFilter = $state('');
  let selectedNo = $state<number | null>(null);
  let workspaceElement: HTMLDivElement;
  let detailHeight = $state(220);
  let hexWidth = $state(380);
  let resizing = $state<'detail' | 'hex' | null>(null);

  let selectedPkt = $derived(pcapRecords.find(r => {
    if (selectedNo === null) return false;
    return r.raw && r.raw.size === selectedNo;
  }) ?? null);

  onMount(async () => {
    // Load device list
    try {
      devices = await invoke<NetDevice[]>('list_devices');
      if (devices.length > 0) selectedDevice = devices[0].name;
    } catch (e) {
      console.warn('Failed to list devices:', e);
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
      await serviceStore.getState().startPcap(selectedDevice, bpfFilter || undefined);
    }
  }

  function resizePane(event: MouseEvent) {
    if (!resizing || !workspaceElement) return;
    const bounds = workspaceElement.getBoundingClientRect();
    if (resizing === 'detail') {
      detailHeight = Math.max(160, Math.min(420, bounds.bottom - event.clientY));
      return;
    }
    const maxHexWidth = Math.max(280, Math.min(520, bounds.width - 280));
    hexWidth = Math.max(280, Math.min(maxHexWidth, bounds.right - event.clientX));
  }

  // ── Protocol colors ──
  function protoClass(p: string): string {
    switch (p.toUpperCase()) {
      case 'TCP': return 'text-[var(--color-green)]';
      case 'UDP': return 'text-[var(--color-green)]';
      case 'DNS': return 'text-[var(--color-cyan)]';
      case 'HTTP': return 'text-[var(--color-pink)]';
      case 'HTTPS': case 'TLS': case 'TLSv1.3': return 'text-[var(--color-violet)]';
      case 'ICMP': case 'ICMPv6': return 'text-[var(--color-amber)]';
      case 'SSH': return 'text-[var(--color-text-dim)]';
      case 'ARP': return 'text-[var(--color-text-muted)]';
      case 'MDNS': case 'SSDP': return 'text-[var(--color-text-muted)]';
      default: return 'text-[var(--color-text-muted)]';
    }
  }

  function timeStr(ts: number | undefined): string {
    if (!ts) return '--:--:--.---';
    const d = new Date(ts);
    return d.toTimeString().split(' ')[0] + '.' + d.getMilliseconds().toString().padStart(3, '0');
  }

  function hexDump(data: string | undefined): string {
    if (!data) return '';
    const bytes = new TextEncoder().encode(data.substring(0, 80));
    let result = '';
    for (let i = 0; i < bytes.length; i += 16) {
      const line = bytes.slice(i, i + 16);
      const hex = Array.from(line).map(b => b.toString(16).padStart(2, '0')).join(' ');
      const ascii = Array.from(line).map(b => b >= 32 && b <= 126 ? String.fromCharCode(b) : '.').join('');
      result += `${i.toString(16).padStart(8, '0')}  ${hex.padEnd(48)}  ${ascii}\n`;
    }
    return result;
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
      <input class="field mono device-field" placeholder="No devices found" disabled />
    {/if}
    <input class="field mono bpf-field" placeholder="e.g. tcp port 443" bind:value={bpfFilter} />
    <span class="count">{pcapRecords.length} packets</span>
    <button
      class="btn"
      class:primary={!running}
      disabled={serviceStatus === 'Starting' || serviceStatus === 'Stopping' || !selectedDevice}
      onclick={toggleCapture}
    >
      {serviceStatus === 'Starting' ? 'Starting…' : serviceStatus === 'Stopping' ? 'Stopping…' : running ? '● Stop' : '▶ Capture'}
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
              class:selected={selectedNo === (raw?.size || i)}
              onclick={() => selectedNo = (raw?.size || i)}
            >
              <td class="numeric">{i + 1}</td>
              <td>{timeStr(raw?.timestamp)}</td>
              <td>{raw?.source || '—'}</td>
              <td>{raw?.destination || '—'}</td>
              <td class={protoClass(raw?.protocol || '')}>{raw?.protocol || '—'}</td>
              <td class="numeric">{raw?.size || 0}</td>
              <td class="packet-info">{pkt.path || pkt.title || '—'}</td>
            </tr>
          {/each}
          {#if pcapRecords.length === 0}
            <tr><td colspan="7" class="text-center text-[var(--color-text-dim)] py-4">No packets captured. Click "Capture" to start.</td></tr>
          {/if}
        </tbody>
      </table>
    </div>

    <button
      class="pane-resize pane-resize-row"
      aria-label="Resize packet details"
      onmousedown={(event) => { resizing = 'detail'; event.preventDefault(); }}
    ></button>

    <div class="pcap-detail-pane">
      <div class="packet-tree">
        {#if selectedPkt && selectedPkt.raw}
          <div class="pl-0">
            <div class="packet-node">
              <span class="packet-chevron">▾</span>
              <span class="packet-node-title">Packet</span>
              <span>: {selectedPkt.raw.size} bytes, {selectedPkt.raw.protocol}</span>
            </div>
            <div class="packet-node">
              <span class="packet-chevron">▾</span>
              <span class="packet-node-title">Source</span>
              <span>: {selectedPkt.raw.source}</span>
            </div>
            <div class="packet-node">
              <span class="packet-chevron">▾</span>
              <span class="packet-node-title">Destination</span>
              <span>: {selectedPkt.raw.destination}</span>
            </div>
            {#if selectedPkt.method}
              <div class="packet-node">
                <span class="packet-chevron">▾</span>
                <span class="packet-node-title">Method</span>
                <span>: {selectedPkt.method}</span>
              </div>
            {/if}
          </div>
        {:else if pcapRecords.length > 0}
          <div class="packet-node text-[var(--color-text-dim)]">Select a packet to view details</div>
        {:else}
          <div class="packet-node text-[var(--color-text-dim)]">No packets captured yet</div>
        {/if}
      </div>
      <button
        class="pane-resize pane-resize-column"
        aria-label="Resize hex pane"
        onmousedown={(event) => { resizing = 'hex'; event.preventDefault(); }}
      ></button>
      <div class="hex-pane">
        {#if selectedPkt}
          <pre class="font-mono text-[11px] text-[var(--color-green)] leading-relaxed whitespace-pre">{hexDump(selectedPkt.path)}</pre>
        {:else}
          <div class="text-[var(--color-text-dim)] text-[11px]">Hex dump will appear here</div>
        {/if}
      </div>
    </div>
  </div>
</div>

<svelte:window onmousemove={resizePane} onmouseup={() => resizing = null} />
