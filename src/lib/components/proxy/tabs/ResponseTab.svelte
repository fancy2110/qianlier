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

  let response = $derived((detail as ProxyTrafficDetail | null)?.response ?? null);
  let statusCode = $derived(response?.status_code ?? null);
  let statusText = $derived(response?.status_text ?? '');
  let headers = $derived(response?.headers ?? {});
  let body = $derived(response?.body ?? null);
  let httpVersion = $derived((detail as ProxyTrafficDetail | null)?.metadata?.http_version ?? 'HTTP/1.1');

  function statusClass(code: number): string {
    if (code < 200) return 'status-info';
    if (code < 300) return 'status-ok';
    if (code < 400) return 'status-redirect';
    if (code < 500) return 'status-client-err';
    return 'status-server-err';
  }

</script>

{#if !record || record.type !== 'Proxy'}
  <div class="empty">Select a Proxy record to view response details</div>
{:else if loading}
  <div class="empty">Loading response details…</div>
{:else if error}
  <div class="empty text-red">Error: {error}</div>
{:else}
  <div class="detail-stack response-tab">
    <section class="detail-section">
      <header class="detail-section-heading"><h3>General</h3></header>
      <div class="detail-rows">
        <div class="detail-row">
          <strong>Status</strong>
          {#if statusCode}
            <span class="status-line">
              <span class="status-code {statusClass(statusCode)}">{statusCode}</span>
              <span>{statusText}</span>
            </span>
          {:else}
            <span>Waiting for response…</span>
          {/if}
        </div>
        <div class="detail-row"><strong>HTTP Version</strong><span>{httpVersion}</span></div>
        <div class="detail-row"><strong>Content Type</strong><span>{response?.content_type ?? '—'}</span></div>
        <div class="detail-row"><strong>Content Length</strong><span>{response?.content_length ?? body?.size ?? 0} bytes</span></div>
        <div class="detail-row"><strong>Body Encoding</strong><span>{body?.encoding ?? '—'}</span></div>
      </div>
    </section>

    <section class="detail-section">
      <header class="detail-section-heading">
        <h3>Headers</h3><span>{Object.keys(headers).length}</span>
      </header>
      <HeaderList {headers} emptyText="No response headers" />
    </section>

    <section class="detail-section">
      <header class="detail-section-heading"><h3>Body</h3></header>
      <BodyViewer {body} contentType={response?.content_type ?? null} emptyText="No response body" />
    </section>
  </div>
{/if}

<style>
  .status-line { display: inline-flex; align-items: center; gap: 8px; }
  .status-code { font-weight: 800; }
  .status-ok { color: var(--green); }
  .status-redirect { color: var(--amber); }
  .status-client-err { color: var(--amber); }
  .status-server-err { color: var(--red); }
  .status-info { color: var(--cyan); }
  .text-red { color: var(--red); }
</style>
