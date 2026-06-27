<script lang="ts">
  import { trafficStore } from '$lib/stores/trafficStore';
  import type { TrafficFilter } from '$lib/types/traffic';
  import ViewToggle from './ViewToggle.svelte';

  const chips = [
    { label: 'All', filter: {} },
    { label: '2xx', filter: { statusFilter: 200 } },
    { label: '3xx', filter: { statusFilter: 300 } },
    { label: '4xx', filter: { statusFilter: 400 } },
    { label: '5xx', filter: { statusFilter: 500 } },
    { label: 'HTTPS', filter: { tlsFilter: true } },
  ];

  let activeLabel = $state('All');

  function applyChip(chip: { label: string; filter: Partial<TrafficFilter> }) {
    activeLabel = chip.label;
    trafficStore.getState().setFilter(chip.filter as TrafficFilter);
  }
</script>

<div class="sidebar-controls">
  <div class="filter-row" aria-label="Session filters">
    {#each chips as chip}
      <button
        class="chip"
        class:active={activeLabel === chip.label}
        onclick={() => applyChip(chip)}
      >
        {chip.label}
      </button>
    {/each}
  </div>
  <ViewToggle />
</div>
