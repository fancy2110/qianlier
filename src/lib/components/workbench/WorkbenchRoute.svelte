<script lang="ts">
    import { onMount } from "svelte";
    import CaptureToolbar from "./CaptureToolbar.svelte";
    import SessionsPane from "./SessionsPane.svelte";
    import DetailPane from "./DetailPane.svelte";
    import { trafficStore } from "$lib/stores/trafficStore";

    let { ondevices }: { ondevices: () => void } = $props();

    const MIN = 240;
    const MAX = 480;
    const STORAGE_KEY = "qianlier-sidebar-width";

    let sessionsWidth = $state(328);
    let dragging = $state(false);
    let detailOpenMobile = $state(false);
    let selectedId = $state(trafficStore.getState().selectedId);

    const unsub = trafficStore.subscribe((s) => {
        if (s.selectedId !== selectedId) detailOpenMobile = true;
        selectedId = s.selectedId;
    });

    onMount(() => {
        const saved = Number(localStorage.getItem(STORAGE_KEY));
        if (Number.isFinite(saved) && saved > 0) {
            sessionsWidth = Math.max(MIN, Math.min(MAX, saved));
        }
    });

    function beginDrag(e: MouseEvent) {
        dragging = true;
        e.preventDefault();
    }

    function onMove(e: MouseEvent) {
        if (!dragging) return;
        const upper = Math.max(MIN, window.innerWidth - 360);
        sessionsWidth = Math.max(MIN, Math.min(MAX, upper, e.clientX - 54));
    }

    function endDrag() {
        if (!dragging) return;
        dragging = false;
        localStorage.setItem(STORAGE_KEY, String(sessionsWidth));
    }

    import { onDestroy } from "svelte";
    onDestroy(unsub);
</script>

<div class="workbench">
    <CaptureToolbar {ondevices} />
    <div
        class="workspace"
        class:detail-open={detailOpenMobile}
        style={`--sessions-w:${sessionsWidth}px`}
    >
        <SessionsPane />
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
        <button
            type="button"
            class="resize-handle"
            class:dragging
            aria-label="Resize sessions column"
            onmousedown={beginDrag}
            onkeydown={(e) => {
                if (e.key === "ArrowLeft") sessionsWidth = Math.max(MIN, sessionsWidth - 12);
                if (e.key === "ArrowRight") sessionsWidth = Math.min(MAX, sessionsWidth + 12);
            }}
        ></button>
        <DetailPane />
    </div>
</div>

<svelte:window onmousemove={onMove} onmouseup={endDrag} />

<style>
    .workbench {
        display: flex;
        flex-direction: column;
        min-height: 0;
        flex: 1;
    }

    .workspace {
        flex: 1;
        min-height: 0;
        display: grid;
        /* MIN (240px) / MAX (480px) are mirrored here as literals; the JS
           constants cannot be referenced inside a CSS clamp(). */
        grid-template-columns:
            clamp(240px, var(--sessions-w, 328px), 480px) 7px minmax(0, 1fr);
        background: var(--bg);
    }

    .resize-handle {
        padding: 0;
        border: 0;
        background: transparent;
        cursor: col-resize;
    }
</style>
