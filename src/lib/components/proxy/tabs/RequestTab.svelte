<script lang="ts">
  import { onDestroy } from 'svelte';
  import { trafficStore } from '$lib/stores/trafficStore';
  import { loadTrafficDetail } from '$lib/services/trafficDetail';
  import type { TrafficDetail, ProxyTrafficDetail } from '$lib/types/traffic';
  import HeaderList from '../detail/HeaderList.svelte';
  import BodyViewer from '../detail/BodyViewer.svelte';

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
  let requestVersion = 0;

  $effect(() => {
    const id = selectedId;
    const version = ++requestVersion;
    if (!id || record?.type !== 'Proxy') {
      detail = null;
      loading = false;
      return;
    }
    loading = true;
    error = '';
    loadTrafficDetail(id)
      .then((data) => {
        if (version !== requestVersion) return;
        detail = data;
        loading = false;
      })
      .catch((cause) => {
        if (version !== requestVersion) return;
        error = String(cause);
        loading = false;
      });
  });

  let proxyDetail = $derived(detail as ProxyTrafficDetail | null);
  let request = $derived(proxyDetail?.request ?? null);
  let headers = $derived(request?.headers ?? {});
  let body = $derived(request?.body ?? null);
  let httpVersion = $derived(proxyDetail?.metadata?.http_version ?? 'HTTP/1.1');

</script>

{#if !record || record.type !== 'Proxy'}
  <div class="empty">Select a Proxy record to view request details</div>
{:else if loading}
  <div class="empty">Loading request details…</div>
{:else if error}
  <div class="empty text-red">Error: {error}</div>
{:else}
  <div class="detail-stack request-tab">
    <section class="detail-section">
      <header class="detail-section-heading"><h3>General</h3></header>
      <div class="detail-rows">
        <div class="detail-row"><strong>Request URL</strong><code>{request?.uri ?? '—'}</code></div>
        <div class="detail-row"><strong>Method</strong><span>{request?.method ?? record.method ?? '—'}</span></div>
        <div class="detail-row"><strong>HTTP Version</strong><span>{httpVersion}</span></div>
        <div class="detail-row"><strong>Scheme</strong><span>{request?.scheme ?? '—'}</span></div>
        <div class="detail-row"><strong>Host</strong><span>{request?.host ?? '—'}</span></div>
        <div class="detail-row"><strong>Path</strong><code>{request?.path ?? '—'}</code></div>
        {#if request?.query}
          <div class="detail-row"><strong>Query</strong><code>{request.query}</code></div>
        {/if}
        <div class="detail-row"><strong>Content Type</strong><span>{request?.content_type ?? '—'}</span></div>
        <div class="detail-row"><strong>Content Length</strong><span>{request?.content_length ?? body?.size ?? 0} bytes</span></div>
      </div>
    </section>

    <section class="detail-section">
      <header class="detail-section-heading">
        <h3>Headers</h3><span>{Object.keys(headers).length}</span>
      </header>
      <HeaderList {headers} emptyText="No request headers" />
    </section>

    <section class="detail-section">
      <header class="detail-section-heading"><h3>Body</h3></header>
      <BodyViewer {body} contentType={request?.content_type ?? null} emptyText="No request body" />
    </section>
  </div>
{/if}

<style>
  .text-red { color: var(--red); }
</style>
