<script lang="ts">
  import { onDestroy } from 'svelte';
  import { trafficStore } from '$lib/stores/trafficStore';
  import { invoke } from '@tauri-apps/api/core';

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

  async function handleCopyCurl() {
    if (!record) return;
    const curl = buildCurl(record);
    try {
      await navigator.clipboard.writeText(curl);
    } catch {
      try {
        await invoke('copy_curl', { id: record.id });
      } catch {
        console.log('cURL command (clipboard unavailable):', curl);
      }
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
    <span class="method {method.toLowerCase()}">{method}</span>
    <span class="url">{title}{path}</span>
    {#if sc}
      <span class="status s{Math.floor(sc / 100)}">{sc} OK</span>
    {/if}
    {#if tls}
      <span class="lock">🔒</span>
    {/if}
    {#if duration}
      <span class="duration">{duration}ms</span>
    {/if}
    <button class="btn" onclick={handleCopyCurl}>⌘ cURL</button>
    <button class="btn" onclick={handleReplay}>↺ Replay</button>
  </div>
{/if}

{#if toastVisible}
  <div class="toast">{toastMessage}</div>
{/if}
