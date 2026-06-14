<script lang="ts">
  import { onDestroy } from 'svelte';
  import { trafficStore } from '$lib/stores/trafficStore';
  import { invoke } from '@tauri-apps/api/core';
  import type { TrafficDetail, ProxyTrafficDetail } from '$lib/types/traffic';

  let selectedId = $state(trafficStore.getState().selectedId);
  let records = $state(trafficStore.getState().records);

  const unsubscribe = trafficStore.subscribe((s) => {
    selectedId = s.selectedId;
    records = s.records;
  });
  onDestroy(unsubscribe);

  let record = $derived(records.find(r => r.id === selectedId));

  let detail = $state<TrafficDetail | null>(null);
  let loading = $state(false);
  let error = $state('');
  let filter = $state('');
  let filterRe = $derived.by(() => {
    if (!filter) return null;
    try { return new RegExp(filter, 'i'); } catch { return null; }
  });

  $effect(() => {
    const id = selectedId;
    if (!id || record?.type !== 'Proxy') {
      detail = null;
      loading = false;
      return;
    }
    loading = true;
    error = '';
    invoke<TrafficDetail>('get_traffic_detail', { id })
      .then(d => { detail = d; loading = false; })
      .catch(e => { error = String(e); loading = false; });
  });

  let reqHeaders = $derived((detail as ProxyTrafficDetail | null)?.request?.headers ?? {});
  let resHeaders = $derived((detail as ProxyTrafficDetail | null)?.response?.headers ?? {});

  let allKeys = $derived(() => {
    const keys = new Set([...Object.keys(reqHeaders), ...Object.keys(resHeaders)]);
    return Array.from(keys).sort();
  });

  let filteredKeys = $derived(() => {
    if (!filterRe) return allKeys();
    return allKeys().filter(k => filterRe.test(k)
      || filterRe.test(reqHeaders[k] ?? '')
      || filterRe.test(resHeaders[k] ?? ''));
  });

  function headerVal(headers: Record<string, string>, key: string): string {
    return headers[key] ?? '—';
  }
</script>

{#if !record || record.type !== 'Proxy'}
  <div class="empty">Select a Proxy record to view headers</div>
{:else if loading}
  <div class="empty">Loading headers…</div>
{:else if error}
  <div class="empty text-red">Error: {error}</div>
{:else}
  <div class="headers-tab">
    <div class="filter-bar">
      <input type="text" class="filter-input" placeholder="Filter headers…" bind:value={filter} />
    </div>
    {#if filteredKeys().length === 0}
      <div class="empty text-sm">No matching headers</div>
    {:else}
      <div class="headers-table-wrapper">
        <table class="headers-table">
          <thead>
            <tr>
              <th class="col-name">Name</th>
              <th class="col-req">Request Value</th>
              <th class="col-res">Response Value</th>
            </tr>
          </thead>
          <tbody>
            {#each filteredKeys() as key}
              <tr>
                <td class="col-name">{key}</td>
                <td class="col-req">{headerVal(reqHeaders, key)}</td>
                <td class="col-res">{headerVal(resHeaders, key)}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
  </div>
{/if}

<style>
  .headers-tab { display: flex; flex-direction: column; gap: 10px; }
  .filter-bar { display: flex; gap: 8px; }
  .filter-input { flex: 1; padding: 6px 10px; border: 1px solid var(--border); border-radius: var(--radius-sm); background: var(--panel-soft); color: var(--text); font-size: 12px; outline: none; }
  .filter-input:focus { border-color: var(--blue); }
  .filter-input::placeholder { color: var(--text-dim); }
  .headers-table-wrapper { border: 1px solid var(--border); border-radius: var(--radius); overflow: auto; max-height: calc(100vh - 220px); }
  .headers-table { width: 100%; border-collapse: collapse; font-size: 12px; }
  .headers-table thead { position: sticky; top: 0; z-index: 1; }
  .headers-table th { padding: 8px 10px; text-align: left; background: var(--panel); border-bottom: 1px solid var(--border); color: var(--text-dim); font-weight: 700; font-size: 11px; text-transform: uppercase; letter-spacing: 0.05em; }
  .headers-table td { padding: 6px 10px; border-bottom: 1px solid rgba(255,255,255,0.04); vertical-align: top; font-family: var(--mono); font-size: 11px; word-break: break-all; }
  .headers-table tr:hover td { background: rgba(255,255,255,0.02); }
  .col-name { width: 25%; color: var(--text-muted); }
  .col-req { width: 37.5%; color: var(--blue); }
  .col-res { width: 37.5%; color: var(--green); }
  .text-sm { font-size: 11px; }
  .text-red { color: var(--red); }
</style>
