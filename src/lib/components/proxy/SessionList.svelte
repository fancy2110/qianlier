<script lang="ts">
  import { trafficStore } from '$lib/stores/trafficStore';
  import type { TrafficRecord } from '$lib/types/traffic';
  import SessionItem from './SessionItem.svelte';
  import ViewToggle from './ViewToggle.svelte';

  let records = $derived(trafficStore.getState().records);
  let selectedId = $derived(trafficStore.getState().selectedId);
  let treeData = $derived(trafficStore.getState().treeData);
  let viewMode = $derived(trafficStore.getState().viewMode);

  function select(id: string) {
    trafficStore.getState().selectRecord(id);
  }
</script>

<ViewToggle />

<div class="records">
  {#if viewMode === 'tree'}
    {#each treeData as group}
      <section class="tree-group">
      <button class="tree-heading">
        <span class="tree-label">{group.host}</span>
        <span class="tree-count">{group.records.length}</span>
      </button>
      <div class="tree-children">
      {#each group.records as record (record.id)}
        <SessionItem {record} selected={record.id === selectedId} onclick={() => select(record.id)} />
      {/each}
      </div>
      </section>
    {/each}
  {:else}
    {#each records as record (record.id)}
      <SessionItem {record} selected={record.id === selectedId} onclick={() => select(record.id)} />
    {/each}
  {/if}
</div>
