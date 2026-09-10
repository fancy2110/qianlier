<script lang="ts">
    import { onDestroy, onMount } from "svelte";
    import SessionList from "./SessionList.svelte";
    import FilterBar from "./FilterBar.svelte";
    import ViewToggle from "./ViewToggle.svelte";
    import ContentTabs from "./ContentTabs.svelte";
    import RecordHeader from "./RecordHeader.svelte";
    import { trafficStore } from "$lib/stores/trafficStore";
    import { onAppCommand } from "$lib/services/appCommands";
    import type { ViewMode } from "$lib/types/traffic";

    const SIDEBAR_MIN = 240;
    const SIDEBAR_MAX = 480;
    const SIDEBAR_STORAGE_KEY = "qianlier-sidebar-width";

    let sidebarWidth = $state(320);
    let isDragging = $state(false);
    let mobileDetailOpen = $state(false);
    let recordCount = $state(trafficStore.getState().records.length);
    let selectedId = $state(trafficStore.getState().selectedId);

    const unsubscribe = trafficStore.subscribe((state) => {
        recordCount = state.records.length;
        if (state.selectedId !== selectedId && state.selectedId !== null) {
            mobileDetailOpen = true;
        }
        selectedId = state.selectedId;
    });
    const stopClearSessions = onAppCommand("clear-sessions", () =>
        trafficStore.getState().clearAll(),
    );
    const stopExportHar = onAppCommand("export-har", () => {
        trafficStore.getState().exportHar().catch((e) => console.error(e));
    });
    const stopToggleTree = onAppCommand("toggle-tree", () => {
        const next: ViewMode =
            trafficStore.getState().viewMode === "tree" ? "list" : "tree";
        trafficStore.getState().setViewMode(next);
    });
    const stopEscape = onAppCommand("escape", () => (mobileDetailOpen = false));
    onDestroy(() => {
        unsubscribe();
        stopClearSessions();
        stopExportHar();
        stopToggleTree();
        stopEscape();
    });

    onMount(() => {
        const storedWidth = localStorage.getItem(SIDEBAR_STORAGE_KEY);
        const savedWidth =
            storedWidth === null ? Number.NaN : Number(storedWidth);
        if (Number.isFinite(savedWidth) && savedWidth > 0) {
            sidebarWidth = Math.max(
                SIDEBAR_MIN,
                Math.min(SIDEBAR_MAX, savedWidth),
            );
        }
    });

    function updateSidebarWidth(clientX: number) {
        const availableMax = Math.max(SIDEBAR_MIN, window.innerWidth - 360);
        sidebarWidth = Math.max(
            SIDEBAR_MIN,
            Math.min(SIDEBAR_MAX, availableMax, clientX),
        );
    }

    function stopDragging() {
        if (!isDragging) return;
        isDragging = false;
        localStorage.setItem(SIDEBAR_STORAGE_KEY, String(sidebarWidth));
    }
</script>

<div
    class="workspace"
    class:detail-open={mobileDetailOpen}
    style={`--sidebar-width:${sidebarWidth}px`}
>
    <aside class="sidebar">
        <div class="sidebar-header">
            <ViewToggle />
            <div class="toolbar-spacer"></div>
            <span class="session-total" aria-label={`${recordCount} sessions`}>
                <strong>{recordCount}</strong>
                <span>sessions</span>
            </span>
            <button
                class="small-icon-button danger"
                aria-label="Clear sessions"
                title="Clear sessions"
                disabled={recordCount === 0}
                onclick={() => trafficStore.getState().clearAll()}
            >
                ⌫
            </button>
        </div>

        <SessionList />
        <FilterBar />
    </aside>

    <button
        aria-label="Resize sidebar"
        class="resize-handle"
        onmousedown={(e) => {
            isDragging = true;
            e.preventDefault();
        }}
    ></button>

    <section class="detail">
        <RecordHeader onback={() => (mobileDetailOpen = false)} />
        <ContentTabs />
    </section>
</div>

<svelte:window
    onmousemove={(e) => {
        if (isDragging) updateSidebarWidth(e.clientX);
    }}
    onmouseup={stopDragging}
/>
