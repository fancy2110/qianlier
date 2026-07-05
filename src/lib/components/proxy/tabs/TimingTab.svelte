<script lang="ts">
  import { onDestroy } from 'svelte';
  import { trafficStore } from '$lib/stores/trafficStore';
  import { loadTrafficDetail } from '$lib/services/trafficDetail';
  import type { TrafficDetail, ProxyTrafficDetail, TimingRecord } from '$lib/types/traffic';

  interface TimingPhase {
    label: string;
    key: string;
    cssClass: string;
    startMs: number;
    endMs: number;
    durationMs: number;
  }

  let selectedId = $state(trafficStore.getState().selectedId);
  let records = $state(trafficStore.getState().records);
  const _unsub = trafficStore.subscribe((s) => { selectedId = s.selectedId; records = s.records; });
  onDestroy(() => _unsub());
  let record = $derived(records.find(r => r.id === selectedId));

  let detail = $state<TrafficDetail | null>(null);
  let loading = $state(false);
  let error = $state('');

  $effect(() => {
    const id = selectedId;
    if (!id || record?.type !== 'Proxy') {
      detail = null;
      loading = false;
      return;
    }
    loading = true;
    error = '';
    loadTrafficDetail(id)
      .then(d => { detail = d; loading = false; })
      .catch(e => { error = String(e); loading = false; });
  });

  let timing = $derived((detail as ProxyTrafficDetail | null)?.timing ?? null);

  let totalMs = $derived(timing?.total_duration_ms ?? record?.durationMs ?? 0);
  let maxMs = $derived(totalMs > 0 ? totalMs : 1);
  let phasesList = $derived.by((): TimingPhase[] => {
    if (!timing) return [];
    const start = timing.start_time;
    const total = timing.total_duration_ms ?? 0;

    const calcDuration = (end: number | null, prev: number): number => {
      if (end === null || end <= prev) return 0;
      return end - prev;
    };

    let cursor = start;
    const dnsEnd = timing.dns_end;
    const connectEnd = timing.connect_end;
    const tlsEnd = timing.tls_end;
    const ttfb = timing.ttfb;
    const endTime = timing.end_time;

    const dnsDur = dnsEnd ? calcDuration(dnsEnd, cursor) : 0;
    const dnsEndMs = dnsEnd ? dnsDur : 0;
    if (dnsEnd) cursor = dnsEnd;

    const connectDur = connectEnd ? calcDuration(connectEnd, cursor) : 0;
    const connectEndMs = dnsEndMs + connectDur;
    if (connectEnd) cursor = connectEnd;

    const tlsDur = tlsEnd ? calcDuration(tlsEnd, cursor) : 0;
    const tlsEndMs = connectEndMs + tlsDur;
    if (tlsEnd) cursor = tlsEnd;

    const ttfbDur = ttfb ? calcDuration(ttfb, cursor) : 0;
    const ttfbEndMs = tlsEndMs + ttfbDur;
    if (ttfb) cursor = ttfb;

    const downloadDur = endTime ? calcDuration(endTime, cursor) : 0;
    const totalDur = total > 0 ? total : dnsDur + connectDur + tlsDur + ttfbDur + downloadDur;

    return [
      { label: 'DNS', key: 'dns', cssClass: 'dns', startMs: 0, endMs: dnsEndMs, durationMs: dnsDur },
      { label: 'Connect', key: 'tcp', cssClass: 'tcp', startMs: dnsEndMs, endMs: connectEndMs, durationMs: connectDur },
      { label: 'TLS', key: 'tls', cssClass: 'tls', startMs: connectEndMs, endMs: tlsEndMs, durationMs: tlsDur },
      { label: 'TTFB', key: 'ttfb', cssClass: 'ttfb', startMs: tlsEndMs, endMs: ttfbEndMs, durationMs: ttfbDur },
      { label: 'Download', key: 'download', cssClass: 'download', startMs: ttfbEndMs, endMs: totalDur, durationMs: downloadDur },
    ];
  });

  function pct(ms: number): string {
    return ((ms / maxMs) * 100).toFixed(1) + '%';
  }

  function fmtMs(ms: number): string {
    return ms > 0 ? ms.toFixed(0) + 'ms' : '—';
  }

  function leftPct(startMs: number): string {
    return ((startMs / maxMs) * 100).toFixed(1) + '%';
  }
</script>

{#if !record || record.type !== 'Proxy'}
  <div class="empty">Select a Proxy record to view timing</div>
{:else if loading}
  <div class="empty">Loading timing data…</div>
{:else if error}
  <div class="empty text-red">Error: {error}</div>
{:else}
  <div class="timing-tab">
    <!-- Summary -->
    <section class="card">
      <h3 class="card-title">Timing Summary</h3>
      <div class="kv-row">
        <span class="kv-key">Total</span>
        <span class="kv-val">{totalMs > 0 ? totalMs + 'ms' : '—'}</span>
      </div>
      {#each phasesList as phase}
        <div class="kv-row">
          <span class="kv-key">{phase.label}</span>
          <span class="kv-val">{fmtMs(phase.durationMs)}</span>
        </div>
      {/each}
    </section>

    <!-- Waterfall -->
    <section class="card">
      <h3 class="card-title">Waterfall</h3>
      {#if phasesList.length === 0}
        <div class="empty text-sm">No timing data available</div>
      {:else}
        <div class="waterfall">
          {#each phasesList as phase}
            <div class="timing-row">
              <span class="timing-label">{phase.label}</span>
              <div class="bar-shell">
                <span
                  class="bar {phase.cssClass}"
                  style="margin-left: {leftPct(phase.startMs)}; width: {pct(phase.durationMs)}"
                ></span>
              </div>
              <span class="duration">{fmtMs(phase.durationMs)}</span>
            </div>
          {/each}
        </div>
      {/if}
    </section>
  </div>
{/if}

<style>
  .timing-tab {
    display: flex;
    flex-direction: column;
    gap: 12px;
    overflow-y: auto;
    min-height: 0;
  }
  .waterfall {
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .text-sm {
    font-size: 11px;
  }
  .text-red {
    color: var(--red);
  }
</style>
