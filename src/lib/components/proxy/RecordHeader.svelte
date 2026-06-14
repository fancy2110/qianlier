<script lang="ts">
  import { trafficStore } from '$lib/stores/trafficStore';

  let selectedId = $derived(trafficStore.getState().selectedId);
  let records = $derived(trafficStore.getState().records);

  let record = $derived(records.find(r => r.id === selectedId));
  let method = $derived(record?.method || '');
  let title = $derived(record?.host || '');
  let path = $derived(record?.path || '');
  let sc = $derived(record?.statusCode);
  let tls = $derived(record?.tlsEnabled);
  let duration = $derived(record?.durationMs);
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
    <button class="btn">⌘ cURL</button>
    <button class="btn">↺ Replay</button>
  </div>
{/if}
