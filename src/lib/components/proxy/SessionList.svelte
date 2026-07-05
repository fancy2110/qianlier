<script lang="ts">
    import { onDestroy } from "svelte";
    import { trafficStore } from "$lib/stores/trafficStore";
    import type { TrafficRecord, TreeHostGroup } from "$lib/types/traffic";
    import SessionItem from "./SessionItem.svelte";
    import ContextMenu from "./ContextMenu.svelte";

    let records = $state(trafficStore.getState().records);
    let filteredRecords = $state(trafficStore.getState().filteredRecords);
    let selectedId = $state(trafficStore.getState().selectedId);
    let diffIds = $state(trafficStore.getState().diffIds);
    let treeData = $state(trafficStore.getState().treeData);
    let viewMode = $state(trafficStore.getState().viewMode);

    // Track expanded hosts in tree mode (all expanded by default)
    let expandedHosts = $state(
        new Set<string>(trafficStore.getState().treeData.map((g) => g.host)),
    );

    // Context menu state
    let contextRecord = $state<TrafficRecord | null>(null);
    let contextX = $state(0);
    let contextY = $state(0);
    let showContext = $derived(contextRecord !== null);

    // Subscribe to zustand store changes
    const unsub = trafficStore.subscribe((s) => {
        records = s.records;
        filteredRecords = s.filteredRecords;
        selectedId = s.selectedId;
        diffIds = s.diffIds;
        viewMode = s.viewMode;

        if (s.treeData !== treeData) {
            const collapsedBefore = new Set(
                treeData
                    .map((g) => g.host)
                    .filter((h) => !expandedHosts.has(h)),
            );
            treeData = s.treeData;
            expandedHosts = new Set(
                s.treeData
                    .map((g) => g.host)
                    .filter((h) => !collapsedBefore.has(h)),
            );
        }
    });
    onDestroy(unsub);

    function select(id: string) {
        trafficStore.getState().selectRecord(id);
    }

    /** Handle click with modifier for diff multi-select */
    function handleRecordClick(id: string, e: MouseEvent) {
        var state = trafficStore.getState();
        if (e.ctrlKey || e.metaKey) {
            state.toggleDiffSelect(id);
        } else {
            // Normal click: clear diff and select
            if (state.diffIds) {
                state.clearDiffSelect(id);
            } else {
                state.selectRecord(id);
            }
        }
    }

    /** Is this record one of the diff pair? */
    function isDiffSelected(id: string): boolean {
        return diffIds !== null && (diffIds[0] === id || diffIds[1] === id);
    }

    function toggleHost(host: string) {
        const next = new Set(expandedHosts);
        if (next.has(host)) {
            next.delete(host);
        } else {
            next.add(host);
        }
        expandedHosts = next;
    }

    function handleContextMenu(record: TrafficRecord, e: MouseEvent) {
        contextRecord = record;
        contextX = e.clientX;
        contextY = e.clientY;
    }

    function closeContext() {
        contextRecord = null;
    }
</script>

<div class="session-list">
    {#if diffIds}
        <div class="diff-bar">
            <span class="diff-label">Comparing 2 records</span>
            <button
                class="btn btn-sm"
                onclick={() => trafficStore.getState().clearDiffSelect()}
            >
                ✕ Clear
            </button>
        </div>
    {/if}

    <div class="records">
        {#if filteredRecords.length === 0}
            <div class="session-empty">
                <strong
                    >{records.length === 0
                        ? "No sessions"
                        : "No matches"}</strong
                >
                <span
                    >{records.length === 0
                        ? "Captured requests will appear here."
                        : "Adjust the host or status filter."}</span
                >
            </div>
        {:else if viewMode === "tree"}
            {#each treeData as group (group.host)}
                {@const totalCount =
                    group.opGroups.reduce((s, og) => s + og.records.length, 0) +
                    group.records.length}
                <section class="tree-group">
                    <button
                        class="tree-heading"
                        onclick={() => toggleHost(group.host)}
                    >
                        <span
                            class:tree-chevron-open={expandedHosts.has(
                                group.host,
                            )}>▶</span
                        >
                        <span class="tree-label">{group.host}</span>
                        <span class="tree-count">{totalCount}</span>
                    </button>
                    {#if expandedHosts.has(group.host)}
                        <div class="tree-children">
                            {#each group.opGroups as opGroup (opGroup.name)}
                                <div class="tree-op-group">
                                    <div class="tree-op-heading">
                                        <span class="tree-op-icon">⚡</span>
                                        <span class="tree-op-name"
                                            >{opGroup.name}</span
                                        >
                                        <span class="tree-op-count"
                                            >{opGroup.records.length}</span
                                        >
                                    </div>
                                    {#each opGroup.records as record (record.id)}
                                        <SessionItem
                                            {record}
                                            selected={record.id === selectedId}
                                            diffSelected={isDiffSelected(
                                                record.id,
                                            )}
                                            onclick={(e) =>
                                                handleRecordClick(record.id, e)}
                                            hideHost
                                            oncontextmenu={(e) =>
                                                handleContextMenu(record, e)}
                                        />
                                    {/each}
                                </div>
                            {/each}
                            {#each group.records as record (record.id)}
                                <SessionItem
                                    {record}
                                    selected={record.id === selectedId}
                                    diffSelected={isDiffSelected(record.id)}
                                    onclick={(e) =>
                                        handleRecordClick(record.id, e)}
                                    hideHost
                                    oncontextmenu={(e) =>
                                        handleContextMenu(record, e)}
                                />
                            {/each}
                        </div>
                    {/if}
                </section>
            {/each}
        {:else}
            {#each filteredRecords as record (record.id)}
                <SessionItem
                    {record}
                    selected={record.id === selectedId}
                    diffSelected={isDiffSelected(record.id)}
                    onclick={(e) => handleRecordClick(record.id, e)}
                    oncontextmenu={(e) => handleContextMenu(record, e)}
                />
            {/each}
        {/if}
    </div>

    {#if showContext && contextRecord}
        <ContextMenu
            record={contextRecord}
            x={contextX}
            y={contextY}
            onclose={closeContext}
        />
    {/if}
</div>

<style>
    .session-list {
        width: 100%;
        min-height: 0;
        min-width: 0;
        display: flex;
        flex-direction: column;
        overflow: hidden;
    }
    .session-list :global(.records) {
        min-width: 0;
        flex: 1;
    }
    .session-empty {
        height: 100%;
        min-height: 120px;
        display: grid;
        place-content: center;
        gap: 4px;
        padding: 12px;
        color: var(--text-dim);
        text-align: center;
    }
    .session-empty strong {
        color: var(--text-muted);
        font-size: 11px;
        font-weight: 650;
    }
    .session-empty span {
        font-size: 10px;
    }
    .diff-bar {
        display: flex;
        align-items: center;
        gap: 8px;
        padding: 4px 10px;
        background: rgba(79, 140, 255, 0.1);
        border-bottom: 1px solid rgba(79, 140, 255, 0.2);
    }
    .diff-label {
        flex: 1;
        color: var(--blue);
        font-size: 11px;
        font-weight: 650;
    }
    .tree-op-group {
        border-bottom: 1px solid rgba(255, 255, 255, 0.03);
    }
    .tree-op-heading {
        display: flex;
        align-items: center;
        gap: 6px;
        padding: 4px 10px 4px 22px;
        color: var(--text-muted);
        font-size: 11px;
        font-weight: 600;
        user-select: none;
    }
    .tree-op-icon {
        font-size: 10px;
        opacity: 0.7;
    }
    .tree-op-name {
        flex: 1;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
    }
    .tree-op-count {
        color: var(--text-dim);
        font-size: 10px;
        background: var(--panel-raised);
        border-radius: 999px;
        padding: 1px 6px;
    }
    .tree-op-group :global(.record-row) {
        padding-left: 32px;
    }
</style>
