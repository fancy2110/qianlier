<script lang="ts">
  import { onDestroy } from 'svelte';
  import { trafficStore } from '$lib/stores/trafficStore';
  import { invoke } from '@tauri-apps/api/core';
  import { writeText } from '@tauri-apps/plugin-clipboard-manager';

  let { onback }: { onback?: () => void } = $props();

  let selectedId = $state(trafficStore.getState().selectedId);
  let records = $state(trafficStore.getState().records);

  const unsubscribe = trafficStore.subscribe((s) => {
    selectedId = s.selectedId;
    records = s.records;
  });
  onDestroy(unsubscribe);

  let record = $derived(records.find(r => r.id === selectedId));
  let method = $derived(record?.method || '');
  let title = $derived(record?.host || '');
  let path = $derived(record?.path || '');
  let sc = $derived(record?.statusCode);
  let tls = $derived(record?.tlsEnabled);
  let duration = $derived(record?.durationMs);
  let protocol = $derived(record?.protocol || '');
  let responseSize = $derived(record?.responseSize);

  let toastMessage = $state('');
  let toastVisible = $state(false);
  let toastTimer: ReturnType<typeof setTimeout> | undefined;

  function showToast(msg: string) {
    toastMessage = msg;
    toastVisible = true;
    if (toastTimer) clearTimeout(toastTimer);
    toastTimer = setTimeout(() => {
      toastVisible = false;
    }, 2000);
  }

  function buildCurl(rec: NonNullable<typeof record>): string {
    const scheme = rec.tlsEnabled ? 'https' : 'http';
    const host = rec.host || 'localhost';
    const url = `${scheme}://${host}${rec.path || '/'}`;
    const method = rec.method || 'GET';
    return `curl -X ${method} '${url}'`;
  }

  function formatSize(size: number | undefined): string {
    if (size === undefined) return '—';
    if (size < 1024) return `${size} B`;
    if (size < 1048576) return `${(size / 1024).toFixed(1)} KB`;
    return `${(size / 1048576).toFixed(1)} MB`;
  }

  async function handleCopyCurl() {
    if (!record) return;
    const curl = buildCurl(record);
    try {
      await writeText(curl);
    } catch {
      // writeText unavailable — silent
    }
    showToast('cURL command copied');
  }

  async function handleReplay() {
    if (!record) return;
    try {
      await invoke('replay_request', { id: record.id });
      showToast('Request replayed');
      trafficStore.getState().loadRecords();
    } catch (e) {
      showToast(`Replay failed: ${e}`);
    }
  }
</script>

{#if record}
  <div class="request-header">
    <button class="small-icon-button mobile-back" aria-label="Back to sessions" title="Back to sessions" onclick={onback}>‹</button>
    <span class="method {method.toLowerCase()}">{method}</span>
    <span class="request-target" title={`${title}${path}`}>
      <strong>{title}</strong><span>{path}</span>
    </span>
    <span class="request-summary">
      {#if sc}
        <span class="status s{Math.floor(sc / 100)}">{sc}</span>
      {/if}
      {#if tls}
        <span class="lock" aria-label="TLS secured" title="TLS secured">TLS</span>
      {/if}
      <span>{protocol}</span>
      <span>{formatSize(responseSize)}</span>
      {#if duration}
        <span class="duration">{duration}ms</span>
      {/if}
    </span>
    <span class="request-actions">
      <button class="small-icon-button" aria-label="Copy as cURL" title="Copy as cURL" onclick={handleCopyCurl}>⧉</button>
      <button class="small-icon-button" aria-label="Replay request" title="Replay request" onclick={handleReplay}>↻</button>
    </span>
  </div>
{/if}

{#if toastVisible}
  <div class="toast">{toastMessage}</div>
{/if}
