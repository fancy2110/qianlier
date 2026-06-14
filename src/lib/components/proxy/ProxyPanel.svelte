<script lang="ts">
  import { onDestroy } from 'svelte';
  import SessionList from './SessionList.svelte';
  import SearchBar from './SearchBar.svelte';
  import FilterBar from './FilterBar.svelte';
  import ContentTabs from './ContentTabs.svelte';
  import RecordHeader from './RecordHeader.svelte';
  import { trafficStore } from '$lib/stores/trafficStore';

  let sidebarWidth = $state(292);
  let isDragging = $state(false);
  let recordCount = $state(trafficStore.getState().records.length);

  const unsubscribe = trafficStore.subscribe((state) => {
    recordCount = state.records.length;
  });
  onDestroy(unsubscribe);
</script>

<div class="workspace">
  <aside class="sidebar" style="width:{sidebarWidth}px; min-width:280px; max-width:380px;">
    <div class="sidebar-header">
      <span class="eyebrow">HTTP Sessions</span>
      <span class="count">{recordCount}</span>
      <div class="toolbar-spacer"></div>
      <button class="btn danger btn-sm" onclick={() => trafficStore.getState().clearAll()}>
        × Clear
      </button>
    </div>

    <SearchBar />
    <FilterBar />
    <SessionList />
  </aside>

  <button
    aria-label="Resize sidebar"
    class="resize-handle"
    onmousedown={(e) => { isDragging = true; e.preventDefault(); }}
  ></button>

  <section class="detail">
    <RecordHeader />
    <ContentTabs />
  </section>
</div>

<svelte:window
  onmousemove={(e) => { if (isDragging) sidebarWidth = Math.max(200, Math.min(380, e.clientX)); }}
  onmouseup={() => { isDragging = false; }}
/>
