<script lang="ts">
    import { onDestroy } from "svelte";
    import { trafficStore } from "$lib/stores/trafficStore";
    import type { ViewMode } from "$lib/types/traffic";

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
            class:active={activeMode === "tree"}
            aria-label="Tree view"
            title="Tree view"
            onclick={() => switchMode("tree")}
        >
            Tree
        </button>
        <button
            class="segment"
            class:active={activeMode === "list"}
            aria-label="List view"
            title="List view"
            onclick={() => switchMode("list")}
        >
            List
        </button>
    </div>
</div>
