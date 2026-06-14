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

<div class="view-row">
  <div class="segmented">
  <button
    class="segment"
    class:active={activeMode === 'tree'}
    onclick={() => switchMode('tree')}
  >
    Tree
  </button>
  <button
    class="segment"
    class:active={activeMode === 'list'}
    onclick={() => switchMode('list')}
  >
    List
  </button>
  </div>
</div>
