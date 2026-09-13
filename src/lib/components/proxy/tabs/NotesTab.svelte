<script lang="ts">
    import { onDestroy } from "svelte";
    import { trafficStore } from "$lib/stores/trafficStore";
    import {
        loadTrafficDetail,
        getCachedTrafficDetail,
        invalidateTrafficDetail,
    } from "$lib/services/trafficDetail";
    import type { TrafficDetail, ProxyTrafficDetail } from "$lib/types/traffic";

    let selectedId = $state(trafficStore.getState().selectedId);
    let records = $state(trafficStore.getState().records);
    const _unsub = trafficStore.subscribe((s) => {
        selectedId = s.selectedId;
        records = s.records;
    });
    onDestroy(() => _unsub());
    let record = $derived(records.find((r) => r.id === selectedId));

    let detail = $state<TrafficDetail | null>(null);
    let loading = $state(false);
    let error = $state("");
    let notes = $state("");
    let saved = $state(false);
    let saving = $state(false);
    let requestVersion = 0;

    $effect(() => {
        const id = selectedId;
        const version = ++requestVersion;
        if (!id || record?.type !== "Proxy") {
            detail = null;
            loading = false;
            notes = "";
            return;
        }
        const cached = getCachedTrafficDetail(id);
        if (cached !== undefined) {
            detail = cached;
            loading = false;
            notes = (cached as ProxyTrafficDetail)?.metadata?.notes ?? "";
            return;
        }
        detail = null;
        loading = true;
        error = "";
        loadTrafficDetail(id)
            .then((data) => {
                if (version !== requestVersion) return;
                detail = data;
                loading = false;
                notes = (data as ProxyTrafficDetail)?.metadata?.notes ?? "";
            })
            .catch((cause) => {
                if (version !== requestVersion) return;
                error = String(cause);
                loading = false;
            });
    });

    // Reset saved indicator when notes change
    $effect(() => {
        void notes; // track dependency
        saved = false;
    });

    async function saveNotes() {
        if (saving || !selectedId) return;
        saving = true;
        try {
            await trafficStore.getState().updateNote(selectedId, notes);
            invalidateTrafficDetail(selectedId);
            const proxyDetail = detail as ProxyTrafficDetail | null;
            if (proxyDetail) proxyDetail.metadata.notes = notes || null;
            saved = true;
        } catch (e) {
            error = "Failed to save: " + String(e);
        } finally {
            saving = false;
        }
    }

    let charCount = $derived(notes.length);
</script>

{#if !record || record.type !== "Proxy"}
    <div class="empty">Select a Proxy record to add notes</div>
{:else if loading}
    <div class="empty">Loading notes…</div>
{:else}
    <div class="notes-tab">
        <div class="notes-header">
            <div class="notes-info">
                <strong>Session Notes</strong>
                <span class="char-count">{charCount} characters</span>
            </div>
            <div class="notes-actions">
                {#if saved}
                    <span class="save-indicator">✓ Saved</span>
                {/if}
                {#if error}
                    <span class="text-red">{error}</span>
                {/if}
                <button class="save-btn" disabled={saving} onclick={saveNotes}>
                    {saving ? "Saving…" : "Save"}
                </button>
            </div>
        </div>
        <textarea
            class="notes-area"
            bind:value={notes}
            placeholder="Add notes about this request…"></textarea>
    </div>
{/if}

<style>
    .notes-tab {
        display: flex;
        flex-direction: column;
        gap: var(--space-2);
        height: 100%;
        min-height: 0;
        padding: var(--space-3);
    }
    .notes-header {
        min-height: 32px;
        display: flex;
        align-items: center;
        justify-content: space-between;
        gap: var(--space-3);
        flex-wrap: wrap;
    }
    .notes-info {
        display: flex;
        flex-direction: column;
        gap: 2px;
        min-width: 0;
    }
    .notes-info strong {
        color: var(--text);
        font-size: 12px;
        font-weight: 750;
    }
    .char-count {
        font-size: 10px;
        color: var(--text-dim);
    }
    .notes-actions {
        display: flex;
        align-items: center;
        gap: var(--space-2);
        flex-shrink: 0;
    }
    .save-indicator {
        font-size: 11px;
        color: var(--green);
    }
    .save-btn {
        height: var(--control-default);
        padding: 0 var(--space-3);
        border: 1px solid var(--blue);
        border-radius: var(--radius-sm);
        background: var(--blue);
        color: #fff;
        font-size: 12px;
        font-weight: 700;
        cursor: pointer;
        transition: opacity 0.15s;
    }
    .save-btn:hover {
        opacity: 0.85;
    }
    .save-btn:disabled {
        opacity: 0.5;
        cursor: not-allowed;
    }
    .notes-area {
        flex: 1;
        min-height: 160px;
        padding: var(--space-3);
        border: 1px solid var(--border);
        border-radius: var(--radius);
        background: var(--panel-soft);
        color: var(--text);
        font-family: var(--mono);
        font-size: 12px;
        line-height: 1.55;
        resize: none;
        outline: none;
    }
    .notes-area:focus {
        border-color: var(--blue);
    }
    .notes-area::placeholder {
        color: var(--text-dim);
    }
    .text-red {
        color: var(--red);
        font-size: 11px;
    }
</style>
