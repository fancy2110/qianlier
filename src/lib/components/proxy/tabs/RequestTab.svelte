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
  let viewMode = $state<'pretty' | 'raw' | 'hex'>('pretty');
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
    invoke<TrafficDetail>('get_traffic_detail', { id })
      .then(d => { detail = d; loading = false; })
      .catch(e => { error = String(e); loading = false; });
  });

  let method = $derived((detail as ProxyTrafficDetail | null)?.request?.method ?? record?.method ?? '');
  let url = $derived(() => {
    const d = detail as ProxyTrafficDetail | null;
    if (d) return d.request.uri;
    const h = record?.host ?? '';
    const p = record?.path ?? '';
    return h + p;
  });
  let httpVersion = $derived((detail as ProxyTrafficDetail | null)?.metadata?.http_version ?? 'HTTP/1.1');
  let headers = $derived((detail as ProxyTrafficDetail | null)?.request?.headers ?? {});
  let body = $derived((detail as ProxyTrafficDetail | null)?.request?.body ?? null);

  function bodyContent(content: string, mode: string): string {
    if (mode === 'hex') {
      return Array.from(new TextEncoder().encode(content))
        .map(b => b.toString(16).padStart(2, '0'))
        .join(' ');
    }
    if (mode === 'raw') return content;
    try {
      return JSON.stringify(JSON.parse(content), null, 2);
    } catch {
      return content;
    }
  }
</script>

{#if !record || record.type !== 'Proxy'}
  <div class="empty">Select a Proxy record to view request details</div>
{:else if loading}
  <div class="empty">Loading request details…</div>
{:else if error}
  <div class="empty text-red">Error: {error}</div>
{:else}
  <!-- Request tab content unchanged -->
  <div class="request-tab">
    <section class="card">
      <h3 class="card-title">Request Line</h3>
      <div class="request-line">
        <span class="method-badge">{method}</span>
        <span class="request-url">{url()}</span>
        <span class="http-version">{httpVersion}</span>
      </div>
    </section>

    <section class="card">
      <h3 class="card-title">Headers ({Object.keys(headers).length})</h3>
      {#each Object.entries(headers) as [key, val]}
        <div class="kv-row">
          <span class="kv-key">{key}</span>
          <span class="kv-val">{val}</span>
        </div>
      {/each}
      {#if Object.keys(headers).length === 0}
        <div class="empty text-sm">No headers</div>
      {/if}
    </section>

    <section class="card">
      <h3 class="card-title">Body {#if body}<span class="text-dim">({body.size} bytes)</span>{/if}</h3>
      {#if body}
        <div class="view-toggles">
          {#each ['pretty', 'raw', 'hex'] as mode}
            <button class="view-toggle" class:active={viewMode === (mode as typeof viewMode)} onclick={() => viewMode = mode as typeof viewMode}>{mode}</button>
          {/each}
        </div>
        <pre class="body-content"><code>{bodyContent(body.content, viewMode)}</code></pre>
      {:else}
        <div class="empty text-sm">No request body</div>
      {/if}
    </section>
  </div>
{/if}

<style>
  .request-tab { display: flex; flex-direction: column; gap: 12px; }
  .request-line { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; font-family: var(--mono); }
  .method-badge { display: inline-block; padding: 2px 8px; border-radius: var(--radius-sm); background: var(--blue); color: #fff; font-weight: 700; font-size: 11px; text-transform: uppercase; }
  .request-url { color: var(--text); word-break: break-all; }
  .http-version { color: var(--text-muted); font-size: 11px; }
  .view-toggles { display: flex; gap: 4px; margin-bottom: 8px; }
  .view-toggle { padding: 2px 10px; border: 1px solid var(--border); border-radius: var(--radius-sm); background: var(--panel-raised); color: var(--text-muted); font-size: 11px; cursor: pointer; }
  .view-toggle:hover { color: var(--text); }
  .view-toggle.active { border-color: var(--blue); color: var(--blue); font-weight: 700; }
  .body-content { background: var(--panel-soft); border-radius: var(--radius-sm); padding: 10px; max-height: 400px; overflow: auto; font-family: var(--mono); font-size: 11px; line-height: 1.5; white-space: pre-wrap; word-break: break-all; color: var(--text); margin: 0; }
  .body-content code { font-family: inherit; white-space: inherit; }
  .text-sm { font-size: 11px; }
  .text-red { color: var(--red); }
  .text-dim { color: var(--text-dim); font-weight: 400; text-transform: none; }
</style>
