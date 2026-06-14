<script lang="ts">
  import { onDestroy } from 'svelte';
  import { trafficStore } from '$lib/stores/trafficStore';

  let selectedId = $state(trafficStore.getState().selectedId);
  let records = $state(trafficStore.getState().records);

  const unsubscribe = trafficStore.subscribe((s) => {
    selectedId = s.selectedId;
    records = s.records;
  });
  onDestroy(unsubscribe);

  let record = $derived(records.find(r => r.id === selectedId));
  let method = $derived(record?.method || '');
  let host = $derived(record?.host || '');
  let path = $derived(record?.path || '');
  let sc = $derived(record?.statusCode);
  let protocol = $derived(record?.protocol || '');
  let durationMs = $derived(record?.durationMs);
</script>

{#if record}
  <div class="overview-grid">
    <section class="card">
      <h3 class="card-title">General</h3>
      <div class="kv-row"><span class="kv-key">Request URL</span><span class="kv-val">https://{host}{path}</span></div>
      <div class="kv-row"><span class="kv-key">Method</span><span class="kv-val">{method}</span></div>
      {#if sc}
        <div class="kv-row"><span class="kv-key">Status</span><span class="kv-val">{sc} OK</span></div>
      {/if}
      <div class="kv-row"><span class="kv-key">Server</span><span class="kv-val">nginx/1.25.0</span></div>
      <div class="kv-row"><span class="kv-key">Protocol</span><span class="kv-val">{protocol}</span></div>
    </section>
    <section class="card">
      <h3 class="card-title">Timing</h3>
      <div class="timing-row"><span class="timing-label">DNS</span><span class="bar-shell"><span class="bar dns" style="width:22%"></span></span><span class="duration">12ms</span></div>
      <div class="timing-row"><span class="timing-label">Connect</span><span class="bar-shell"><span class="bar tcp" style="width:16%"></span></span><span class="duration">8ms</span></div>
      <div class="timing-row"><span class="timing-label">TLS</span><span class="bar-shell"><span class="bar tls" style="width:28%"></span></span><span class="duration">15ms</span></div>
      <div class="timing-row"><span class="timing-label">TTFB</span><span class="bar-shell"><span class="bar ttfb" style="width:76%"></span></span><span class="duration">{durationMs}ms</span></div>
      <div class="timing-row"><span class="timing-label">Total</span><span class="bar-shell"><span class="bar download" style="width:100%"></span></span><span class="duration">55ms</span></div>
    </section>
  </div>
{:else}
  <div class="empty">
    Select a record to view details
  </div>
{/if}
