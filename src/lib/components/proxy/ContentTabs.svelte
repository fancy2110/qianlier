<script lang="ts">
  import OverviewTab from './tabs/OverviewTab.svelte';

  const tabs = ['Overview', 'Request', 'Response', 'Headers', 'Cookies', 'SSL', 'Timing', 'Notes'];
  let active = $state(0);

  function setTab(i: number) {
    active = i;
  }
</script>

<div class="tabs">
  {#each tabs as tab, i}
    <button
      class="tab"
      class:active={active === i}
      onclick={() => setTab(i)}
    >
      {tab}
    </button>
  {/each}
</div>

<div class="tab-content">
  {#if active === 0}
    <OverviewTab />
  {:else}
    <div class="empty">
      {tabs[active]} — Content placeholder
    </div>
  {/if}
</div>
