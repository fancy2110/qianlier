<script lang="ts">
    import { onDestroy } from "svelte";
    import { trafficStore } from "$lib/stores/trafficStore";
    import { i18n } from "$lib/i18n/index.svelte";
    import RecordHeader from "$lib/components/proxy/RecordHeader.svelte";
    import OverviewTab from "$lib/components/proxy/tabs/OverviewTab.svelte";
    import RequestTab from "$lib/components/proxy/tabs/RequestTab.svelte";
    import ResponseTab from "$lib/components/proxy/tabs/ResponseTab.svelte";
    import TimingTab from "$lib/components/proxy/tabs/TimingTab.svelte";
    import TagsTab from "$lib/components/proxy/tabs/TagsTab.svelte";
    import WsTab from "$lib/components/proxy/tabs/WsTab.svelte";
    import GraphQLTab from "$lib/components/proxy/tabs/GraphQLTab.svelte";
    import ReplayThreadBar from "$lib/components/proxy/ReplayThreadBar.svelte";
    import DetailCertGuide from "$lib/components/proxy/DetailCertGuide.svelte";
    import { onAppCommand } from "$lib/services/appCommands";

    let { onback }: { onback?: () => void } = $props();

    let records = $state(trafficStore.getState().records);
    let selectedId = $state(trafficStore.getState().selectedId);
    const unsub = trafficStore.subscribe((s) => {
        if (s.selectedId !== selectedId) active = 0;
        records = s.records;
        selectedId = s.selectedId;
    });
    onDestroy(unsub);

    let record = $derived(records.find((r) => r.id === selectedId));
    let isWs = $derived(
        !!record?.ws_frame || (record?.ws_frames?.length ?? 0) > 0,
    );
    let isGql = $derived(!!record?.graphqlOperation);

    const httpTabs = [
        "wb.tab.overview",
        "wb.tab.request",
        "wb.tab.response",
        "wb.tab.timing",
        "wb.tab.tags",
    ];
    let active = $state(0);

    const fillTabs = new Set([1, 2]);

    const stopFocusNotes = onAppCommand("focus-notes", () => {
        active = 4;
    });
    onDestroy(stopFocusNotes);
</script>

<section class="detail">
  <div class="detail-mount">
    {#if record}
        <ReplayThreadBar />
        <RecordHeader {onback} />
        <DetailCertGuide />
        {#if isWs}
            <div class="tabbar">
                <button class="tab active">WebSocket</button>
            </div>
            <div class="tab-body fill">
                <WsTab />
            </div>
        {:else if isGql}
            <div class="tabbar">
                <button class="tab active">GraphQL<span class="ctx-dot"></span></button>
            </div>
            <div class="tab-body fill"><GraphQLTab /></div>
        {:else}
            <div class="tabbar" role="tablist">
                {#each httpTabs as tab, i (tab)}
                    <button
                        class="tab"
                        class:active={active === i}
                        role="tab"
                        aria-selected={active === i}
                        onclick={() => (active = i)}
                    >
                        {i18n.t(tab)}
                    </button>
                {/each}
            </div>
            <div class="tab-body" class:fill={fillTabs.has(active)} role="tabpanel">
                {#if active === 0}
                    <OverviewTab />
                {:else if active === 1}
                    <RequestTab />
                {:else if active === 2}
                    <ResponseTab />
                {:else if active === 3}
                    <TimingTab />
                {:else}
                    <TagsTab />
                {/if}
            </div>
        {/if}
    {:else}
        <div class="empty-state">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.5">
                <rect x="3" y="5" width="18" height="14" rx="2" />
                <path d="M3 9h18M7 14h6" />
            </svg>
            <p>{i18n.t("wb.emptySelect")}</p>
            <span class="hint">{i18n.t("wb.emptyHint")}</span>
        </div>
    {/if}
  </div>
</section>
