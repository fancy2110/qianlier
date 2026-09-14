<script lang="ts">
    import { onDestroy } from "svelte";
    import { trafficStore } from "$lib/stores/trafficStore";
    import { i18n } from "$lib/i18n/index.svelte";

    // The bar belongs to the origin session and its replay children; it shows
    // whenever the selection is any member of that thread (prototype
    // threadBar, qianlier-workbench.html:1634).
    function resolveThread(id: string | null | undefined) {
        if (!id) return null;
        const records = trafficStore.getState().records;
        const self = records.find((r) => r.id === id);
        const originId = self?.replay?.originId
            ?? (self?.replies?.length ? id : null);
        if (!originId) return null;
        const base = records.find((r) => r.id === originId);
        if (!base?.replies?.length) return null;
        return { base, kids: base.replies };
    }

    let selectedId = $state(trafficStore.getState().selectedId);
    const unsub = trafficStore.subscribe((s) => (selectedId = s.selectedId));
    onDestroy(unsub);

    const thread = $derived(resolveThread(selectedId));

    function pick(id: string) {
        trafficStore.getState().clearDiffSelect(id);
    }

    function chipStatus(statusCode: number | undefined): string {
        return statusCode ? String(statusCode) : "WS";
    }
</script>

{#if thread}
    <div class="thread-bar" data-od-id="replay-thread-bar">
        <span class="th-label">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9">
                <path d="M20 11a8 8 0 1 0-2.3 6.3M20 5v6h-6" />
            </svg>
            {i18n.t("wb.thread")}
        </span>
        <span class="thread-chips">
            <button
                type="button"
                class:active={selectedId === thread.base.id}
                title={`${thread.base.method} ${thread.base.host ?? ""}${thread.base.path ?? ""}`}
                onclick={() => pick(thread.base.id)}
            >
                {i18n.t("wb.threadOrigin")} · {chipStatus(thread.base.statusCode)}
            </button>
            {#each thread.kids as kid (kid.id)}
                <button
                    type="button"
                    class:active={selectedId === kid.id}
                    title={`${kid.method} ${kid.host ?? ""}${kid.path ?? ""}`}
                    onclick={() => pick(kid.id)}
                >
                    #{kid.replay?.seq} · {chipStatus(kid.statusCode)}
                </button>
            {/each}
        </span>
        <span class="th-spacer"></span>
        <span class="rp-delta">
            {i18n.t("wb.threadBase")}: {thread.base.method} {thread.base.path}
        </span>
    </div>
{/if}
