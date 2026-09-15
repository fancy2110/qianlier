<script lang="ts">
    import { onDestroy } from "svelte";
    import { detailStore } from "$lib/stores/detailStore.svelte";
    import { sessionMarks } from "$lib/stores/sessionMarks.svelte";
    import { trafficStore } from "$lib/stores/trafficStore";
    import { i18n } from "$lib/i18n/index.svelte";

    const record = $derived(detailStore.record);
    const recordId = $derived(record?.id ?? "");
    const tags = $derived(
        recordId ? sessionMarks.tagsOf(recordId) : [],
    );
    // Suggestions drawn from tags used elsewhere in the corpus.
    let allRecords = $state(trafficStore.getState().records);
    const unsub = trafficStore.subscribe((s) => (allRecords = s.records));
    onDestroy(unsub);
    const allTags = $derived(
        sessionMarks
            .tagCounts(allRecords)
            .map(([tg]) => tg)
            .filter((tg) => !tags.includes(tg))
            .slice(0, 8),
    );

    let draft = $state("");
    let input = $state<HTMLInputElement | null>(null);

    function commit(raw: string) {
        if (!recordId) return;
        const parts = raw
            .split(/[,\s]+/)
            .map((t) => t.trim().toLowerCase())
            .filter(Boolean);
        if (!parts.length) return;
        for (const t of parts) sessionMarks.addTag(recordId, t);
        draft = "";
    }

    function onKeydown(e: KeyboardEvent) {
        if (e.key === "Enter" || e.key === ",") {
            e.preventDefault();
            commit(draft);
        } else if (
            e.key === "Backspace" &&
            draft === "" &&
            tags.length > 0
        ) {
            sessionMarks.removeTag(recordId, tags[tags.length - 1]);
        }
    }

    function add(tg: string) {
        if (!recordId) return;
        sessionMarks.addTag(recordId, tg);
        input?.focus();
    }

    function remove(tg: string) {
        if (!recordId) return;
        sessionMarks.removeTag(recordId, tg);
        input?.focus();
    }
</script>

{#if record}
    <div class="tags-wrap">
        <p class="tags-hint">{i18n.t("wb.tagHint")}</p>
        <div class="tag-edit">
            {#each tags as tg (tg)}
                <span class="tag-chip">
                    #{tg}
                    <button
                        type="button"
                        class="tag-x"
                        aria-label={i18n.t("wb.tagRemove")}
                        title={i18n.t("wb.tagRemove")}
                        onclick={() => remove(tg)}
                    >
                        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2"><path d="M6 6l12 12M18 6 6 18" /></svg>
                    </button>
                </span>
            {:else}
                <span class="tag-empty">{i18n.t("wb.tagEmpty")}</span>
            {/each}
            <input
                bind:this={input}
                type="text"
                bind:value={draft}
                placeholder={i18n.t("wb.tagPh")}
                autocomplete="off"
                spellcheck="false"
                onkeydown={onKeydown}
                onblur={() => commit(draft)}
            />
        </div>
        {#if allTags.length > 0}
            <div class="tag-suggest-wrap">
                <span class="tag-suggest-label">{i18n.t("wb.tagSuggest")}</span>
                {#each allTags as tg (tg)}
                    <button type="button" class="tag-suggest" onclick={() => add(tg)}>
                        #{tg}
                    </button>
                {/each}
            </div>
        {/if}
    </div>
{/if}
