<script lang="ts">
  import { onDestroy } from 'svelte';
  import { trafficStore } from '$lib/stores/trafficStore';
  import type { ViewMode } from '$lib/types/traffic';

  let activeMode = $state(trafficStore.getState().viewMode);

  const unsubscribe = trafficStore.subscribe((s) => {
    activeMode = s.viewMode;
  });
  onDestroy(unsubscribe);

  function switchMode(mode: ViewMode) {
    trafficStore.getState().setViewMode(mode);
  }
</script>

<div class="view-row" aria-label="Session view">
  <div class="segmented">
  <button
    class="segment"
    class:active={activeMode === 'tree'}
    onclick={() => switchMode('tree')}
  >
    <span aria-hidden="true">⌘</span><span class="view-label">Tree</span>
  </button>
  <button
    class="segment"
    class:active={activeMode === 'list'}
    onclick={() => switchMode('list')}
  >
    <span aria-hidden="true">☷</span><span class="view-label">List</span>
  </button>
  </div>
</div>
