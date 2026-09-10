<script lang="ts">
    import { onDestroy } from "svelte";
    import { trafficStore } from "$lib/stores/trafficStore";
    import OverviewTab from "./tabs/OverviewTab.svelte";
    import RequestTab from "./tabs/RequestTab.svelte";
    import ResponseTab from "./tabs/ResponseTab.svelte";
    import TimingTab from "./tabs/TimingTab.svelte";
    import NotesTab from "./tabs/NotesTab.svelte";
    import WsTab from "./tabs/WsTab.svelte";
    import GraphQLTab from "./tabs/GraphQLTab.svelte";
    import DiffPanel from "./DiffPanel.svelte";

    let diffIds = $state(trafficStore.getState().diffIds);
    let selectedId = $state(trafficStore.getState().selectedId);
    let records = $state(trafficStore.getState().records);

    const unsubscribe = trafficStore.subscribe((s) => {
        diffIds = s.diffIds;
        selectedId = s.selectedId;
        records = s.records;
    });
    onDestroy(unsubscribe);

    let record = $derived(records.find((r) => r.id === selectedId));
    let isWsFrame = $derived(
        !!record?.ws_frame || (record?.ws_frames?.length ?? 0) > 0,
    );
    let isGraphQL = $derived(!!record?.graphqlOperation);

    const httpTabs = ["Overview", "Request", "Response", "Timing", "Notes"];
    let active = $state(0);

    function setTab(i: number) {
        active = i;
    }
</script>

{#if diffIds}
    <div class="content-wrap">
        <DiffPanel />
    </div>
{:else if isWsFrame}
    <div class="content-wrap">
        <div class="tabs" role="tablist" aria-label="Session details">
            <button class="tab active" role="tab" aria-selected="true"
                >WebSocket</button
            >
        </div>
        <div class="tab-content" role="tabpanel">
            <WsTab
                ws_frame={record!.ws_frame ?? record!.ws_frames![0]}
                ws_frames={record!.ws_frames}
            />
        </div>
    </div>
{:else if isGraphQL}
    <div class="content-wrap">
        <div class="tabs" role="tablist" aria-label="Session details">
            <button class="tab active" role="tab" aria-selected="true"
                >GraphQL</button
            >
        </div>
        <div class="tab-content" role="tabpanel">
            <GraphQLTab />
        </div>
    </div>
{:else}
    <div class="content-wrap">
        <div class="tabs" role="tablist" aria-label="Session details">
            {#each httpTabs as tab, i}
                <button
                    class="tab"
                    class:active={active === i}
                    role="tab"
                    aria-selected={active === i}
                    onclick={() => setTab(i)}
                >
                    {tab}
                </button>
            {/each}
        </div>

        <div class="tab-content" role="tabpanel">
            {#if active === 0}
                <OverviewTab />
            {:else if active === 1}
                <RequestTab />
            {:else if active === 2}
                <ResponseTab />
            {:else if active === 3}
                <TimingTab />
            {:else if active === 4}
                <NotesTab />
            {/if}
        </div>
    </div>
{/if}
