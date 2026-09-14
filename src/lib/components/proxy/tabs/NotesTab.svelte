<script lang="ts">
    import { detailStore } from "$lib/stores/detailStore.svelte";
    import { trafficStore } from "$lib/stores/trafficStore";
    import { invalidateTrafficDetail } from "$lib/services/trafficDetail";
    import { i18n } from "$lib/i18n/index.svelte";
    import type { ProxyTrafficDetail } from "$lib/types/traffic";

    const record = $derived(detailStore.record);
    const detail = $derived(detailStore.detail as ProxyTrafficDetail | null);
    let notes = $state("");
    let savedVisible = $state(false);
    let saving = $state(false);
    let error = $state("");
    let saveTimer: ReturnType<typeof setTimeout> | undefined;

    $effect(() => {
        notes = detail?.metadata?.notes ?? "";
        savedVisible = false;
    });

    async function save() {
        const id = record?.id;
        if (saving || !id) return;
        saving = true;
        error = "";
        try {
            await trafficStore.getState().updateNote(id, notes);
            invalidateTrafficDetail(id);
            detailStore.patch((d) => {
                (d as ProxyTrafficDetail).metadata.notes = notes || null;
            });
            savedVisible = true;
            if (saveTimer) clearTimeout(saveTimer);
            saveTimer = setTimeout(() => (savedVisible = false), 1200);
        } catch (cause) {
            error = String(cause);
        } finally {
            saving = false;
        }
    }
</script>

{#if record}
    <div class="notes-wrap">
        <textarea
            bind:value={notes}
            placeholder={i18n.t("wb.notePh")}
            onblur={save}
            onkeydown={(e) => {
                if ((e.metaKey || e.ctrlKey) && e.key === "Enter") save();
            }}
        ></textarea>
        <div class="notes-foot">
            <span class="save-state" class:show={savedVisible}>
                {i18n.t("wb.saved")}
            </span>
            {#if error}<span class="save-error">{error}</span>{/if}
        </div>
    </div>
{/if}

<style>
    .save-error {
        font-size: 11.5px;
        color: var(--err);
        font-family: var(--font-mono);
    }
</style>
