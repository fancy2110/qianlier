<script lang="ts">
  import { serviceStore } from '$lib/stores/serviceStore';
  import { trafficStore } from '$lib/stores/trafficStore';

  let recordCount = $derived(trafficStore.getState().records.length);
  let status = $derived(serviceStore.getState().status);
  let dropped = $derived(serviceStore.getState().droppedCount);

  const statusColor: Record<string, string> = {
    'Running': 'var(--color-green)',
    'Starting': 'var(--color-amber)',
    'Stopping': 'var(--color-amber)',
    'Failed': 'var(--color-red)',
    'Idle': 'var(--color-text-dim)',
  };

  let statusText = $derived(status || 'Idle');
  let dotColor = $derived(statusColor[statusText] || 'var(--color-text-dim)');
  let countStr = $derived(recordCount === 0 ? '0 requests' : recordCount === 1 ? '1 request' : `${recordCount} requests`);
</script>

<div class="statusbar">
  <div class="statusbar-left">
    <span class="live-dot" style="background:{dotColor}"></span>
    <span class="font-medium" style="color:{dotColor}">{statusText}</span>
    <span>|</span>
    <span>{countStr}</span>
    <span>|</span>
    <span>↑ 0B ↓ 0B</span>
  </div>
  <div class="statusbar-right">
    {#if dropped > 0}
      <span class="status warn">⚠ {dropped} dropped</span>
    {/if}
  </div>
</div>
