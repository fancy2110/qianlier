<script lang="ts">
  import { onDestroy } from 'svelte';
  import { trafficStore } from '$lib/stores/trafficStore';
  import OverviewTab from './tabs/OverviewTab.svelte';
  import RequestTab from './tabs/RequestTab.svelte';
  import ResponseTab from './tabs/ResponseTab.svelte';
  import HeadersTab from './tabs/HeadersTab.svelte';
  import CookiesTab from './tabs/CookiesTab.svelte';
  import SslTab from './tabs/SslTab.svelte';
  import TimingTab from './tabs/TimingTab.svelte';
  import NotesTab from './tabs/NotesTab.svelte';
  import WsTab from './tabs/WsTab.svelte';
  import GraphQLTab from './tabs/GraphQLTab.svelte';
  import DiffPanel from './DiffPanel.svelte';

  let diffIds = $state(trafficStore.getState().diffIds);
  let selectedId = $state(trafficStore.getState().selectedId);
  let records = $state(trafficStore.getState().records);

  const unsubscribe = trafficStore.subscribe((s) => {
    diffIds = s.diffIds;
    selectedId = s.selectedId;
    records = s.records;
  });
  onDestroy(unsubscribe);

  let record = $derived(records.find(r => r.id === selectedId));
  let isWsFrame = $derived(!!record?.ws_frame);
  let isGraphQL = $derived(!!record?.graphqlOperation);

  const httpTabs = ['Overview', 'Request', 'Response', 'Headers', 'Cookies', 'SSL', 'Timing', 'Notes'];
  let active = $state(0);

  function setTab(i: number) {
    active = i;
  }
</script>

{#if diffIds}
  <DiffPanel />
{:else if isWsFrame}
  <div class="tabs">
    <button class="tab active">WebSocket</button>
  </div>
  <div class="tab-content">
    <WsTab ws_frame={record!.ws_frame!} />
  </div>
{:else if isGraphQL}
  <div class="tabs">
    <button class="tab active">GraphQL</button>
  </div>
  <div class="tab-content">
    <GraphQLTab />
  </div>
{:else}
  <div class="tabs">
    {#each httpTabs as tab, i}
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
    {:else if active === 1}
      <RequestTab />
    {:else if active === 2}
      <ResponseTab />
    {:else if active === 3}
      <HeadersTab />
    {:else if active === 4}
      <CookiesTab />
    {:else if active === 5}
      <SslTab />
    {:else if active === 6}
      <TimingTab />
    {:else if active === 7}
      <NotesTab />
    {/if}
  </div>
{/if}
