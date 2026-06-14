<script lang="ts">
  import { onDestroy } from 'svelte';
  import { trafficStore } from '$lib/stores/trafficStore';
  import { invoke } from '@tauri-apps/api/core';
  import type { TrafficDetail, ProxyTrafficDetail } from '$lib/types/traffic';

  let selectedId = $state(trafficStore.getState().selectedId);
  let records = $state(trafficStore.getState().records);
  const _unsub = trafficStore.subscribe((s) => { selectedId = s.selectedId; records = s.records; });
  onDestroy(() => _unsub());
  let record = $derived(records.find(r => r.id === selectedId));

  let detail = $state<TrafficDetail | null>(null);
  let loading = $state(false);
  let error = $state('');
  let notes = $state('');
  let saved = $state(false);
  let saving = $state(false);

  $effect(() => {
    const id = selectedId;
    if (!id || record?.type !== 'Proxy') {
      detail = null;
      loading = false;
      notes = '';
      return;
    }
    loading = true;
    error = '';
    invoke<TrafficDetail>('get_traffic_detail', { id })
      .then(d => {
        detail = d;
        loading = false;
        notes = (d as ProxyTrafficDetail)?.metadata?.notes ?? '';
      })
      .catch(e => { error = String(e); loading = false; });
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
      // Notes are persisted via the metadata.notes field on the backend.
      // We update by re-fetching or via a dedicated save endpoint.
      // For now, store notes in the TrafficRecord's metadata.
      await invoke('update_traffic_notes', { id: selectedId, notes });
      saved = true;
    } catch (e) {
      error = 'Failed to save: ' + String(e);
    } finally {
      saving = false;
    }
  }

  let charCount = $derived(notes.length);
</script>

{#if !record || record.type !== 'Proxy'}
  <div class="empty">Select a Proxy record to add notes</div>
{:else if loading}
  <div class="empty">Loading notes…</div>
{:else}
  <div class="notes-tab">
    <div class="notes-header">
      <div class="notes-info">
        <span class="record-info">{record.method} {record.host}{record.path}</span>
        <span class="char-count">{charCount} characters</span>
      </div>
      <div class="notes-actions">
        {#if saved}
          <span class="save-indicator">✓ Saved</span>
        {/if}
        {#if error}
          <span class="text-red">{error}</span>
        {/if}
        <button
          class="save-btn"
          disabled={saving}
          onclick={saveNotes}
        >
          {saving ? 'Saving…' : 'Save'}
        </button>
      </div>
    </div>
    <textarea
      class="notes-area"
      bind:value={notes}
      placeholder="Add notes about this request…"
    ></textarea>
  </div>
{/if}

<style>
  .notes-tab {
    display: flex;
    flex-direction: column;
    gap: 10px;
    height: 100%;
  }
  .notes-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }
  .notes-info {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .record-info {
    font-family: var(--mono);
    font-size: 11px;
    color: var(--text-muted);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .char-count {
    font-size: 10px;
    color: var(--text-dim);
  }
  .notes-actions {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-shrink: 0;
  }
  .save-indicator {
    font-size: 11px;
    color: var(--green);
  }
  .save-btn {
    padding: 5px 16px;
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
    min-height: 200px;
    padding: 12px;
    border: 1px solid var(--border);
    border-radius: var(--radius);
    background: var(--panel-soft);
    color: var(--text);
    font-family: var(--mono);
    font-size: 12px;
    line-height: 1.6;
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
