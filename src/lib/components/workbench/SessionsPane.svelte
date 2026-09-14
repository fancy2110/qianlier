<script lang="ts">
    import { onDestroy } from "svelte";
    import { trafficStore } from "$lib/stores/trafficStore";
    import { i18n } from "$lib/i18n/index.svelte";
    import { confirmDialog } from "$lib/stores/confirm.svelte";
    import type { TrafficFilter, TrafficRecord } from "$lib/types/traffic";
    import SessionRow from "./SessionRow.svelte";
    import ContextMenu from "$lib/components/proxy/ContextMenu.svelte";
    import { captureScope } from "$lib/stores/captureScope.svelte";

    type ChipKey = "all" | "2xx" | "3xx" | "4xx" | "5xx" | "https";
    const chips: { key: ChipKey; label: string; filter: Partial<TrafficFilter> }[] =
        [
            { key: "all", label: "All", filter: {} },
            { key: "2xx", label: "2xx", filter: { statusFilter: 200 } },
            { key: "3xx", label: "3xx", filter: { statusFilter: 300 } },
            { key: "4xx", label: "4xx", filter: { statusFilter: 400 } },
            { key: "5xx", label: "5xx", filter: { statusFilter: 500 } },
            { key: "https", label: "HTTPS", filter: { tlsFilter: true } },
        ];

    let records = $state(trafficStore.getState().records);
    let filtered = $state(trafficStore.getState().filteredRecords);
    let selectedId = $state(trafficStore.getState().selectedId);
    let diffIds = $state(trafficStore.getState().diffIds);
    let treeData = $state(trafficStore.getState().treeData);
    let viewMode = $state(trafficStore.getState().viewMode);
    let search = $state(trafficStore.getState().filter.search ?? "");

    let activeChip = $derived<ChipKey>(
        trafficStore.getState().filter.tlsFilter
            ? "https"
            : trafficStore.getState().filter.statusFilter
              ? (`${Math.floor(trafficStore.getState().filter.statusFilter / 100)}xx` as ChipKey)
              : "all",
    );

    let expandedHosts = $state(
        new Set<string>(trafficStore.getState().treeData.map((g) => g.host)),
    );

    const unsub = trafficStore.subscribe((s) => {
        records = s.records;
        filtered = s.filteredRecords;
        selectedId = s.selectedId;
        diffIds = s.diffIds;
        viewMode = s.viewMode;
        search = s.filter.search ?? "";
        if (s.treeData !== treeData) {
            const collapsed = new Set(
                treeData.map((g) => g.host).filter((h) => !expandedHosts.has(h)),
            );
            treeData = s.treeData;
            expandedHosts = new Set(
                s.treeData.map((g) => g.host).filter((h) => !collapsed.has(h)),
            );
        }
    });
    onDestroy(unsub);

    let contextRecord = $state<TrafficRecord | null>(null);
    let contextX = $state(0);
    let contextY = $state(0);
    let collapsedThreads = $state<Set<string>>(new Set());

    function toggleThread(id: string) {
        const next = new Set(collapsedThreads);
        if (next.has(id)) next.delete(id);
        else next.add(id);
        collapsedThreads = next;
    }

    function visibleReplies(record: TrafficRecord): TrafficRecord[] {
        if (collapsedThreads.has(record.id)) return [];
        const { statusFilter, tlsFilter, search } = trafficStore.getState().filter;
        const query = search?.toLowerCase();
        return (record.replies ?? []).filter((child) => {
            if (!captureScope.allows(child.appId)) return false;
            if (tlsFilter && !child.tlsEnabled) return false;
            if (statusFilter) {
                const family = Math.floor(statusFilter / 100);
                if (!child.statusCode || Math.floor(child.statusCode / 100) !== family)
                    return false;
            }
            if (query) {
                const hay = `${child.host ?? ""}${child.path ?? ""}`.toLowerCase();
                if (!hay.includes(query)) return false;
            }
            return true;
        });
    }

    // Capture-scope filter (prototype inScope): app binding applies on top
    // of the store's status/search filters; tree groups preserve order.
    let scopedRows = $derived(
        filtered.filter((r) => captureScope.allows(r.appId)),
    );
    let treeGroups = $derived.by(() => {
        const groups: { host: string; records: TrafficRecord[] }[] = [];
        const index = new Map<string, { host: string; records: TrafficRecord[] }>();
        for (const row of scopedRows) {
            const host = row.host || row.title || "unknown";
            let group = index.get(host);
            if (!group) {
                group = { host, records: [] };
                index.set(host, group);
                groups.push(group);
            }
            group.records.push(row);
        }
        return groups;
    });

    function onSearchInput(e: Event) {
        search = (e.currentTarget as HTMLInputElement).value;
        trafficStore.getState().setSearch(search || undefined);
    }

    function pickChip(chip: (typeof chips)[number]) {
        const currentSearch = trafficStore.getState().filter.search;
        trafficStore.getState().setFilter({
            ...chip.filter,
            ...(currentSearch ? { search: currentSearch } : {}),
        } as TrafficFilter);
    }

    function toggleTree() {
        trafficStore
            .getState()
            .setViewMode(viewMode === "tree" ? "list" : "tree");
    }

    async function clearAll() {
        const ok = await confirmDialog({
            title: i18n.t("wb.clear"),
            message: i18n.t("wb.clear") + "?",
            confirmText: i18n.t("wb.clear"),
        });
        if (ok) await trafficStore.getState().clearAll();
    }

    function handleClick(id: string, e: MouseEvent) {
        const store = trafficStore.getState();
        if (e.ctrlKey || e.metaKey) store.toggleDiffSelect(id);
        else if (store.diffIds) {
            const [first, second] = store.diffIds;
            if (first === second) {
                // Waiting for the second session: the picked row becomes B;
                // picking the origin again leaves the auto fallback in place.
                store.selectRecord(id);
                if (id !== first) store.toggleDiffSelect(id);
            } else if (id === first || id === second) {
                store.selectRecord(id);
            } else {
                // Replace the compare target (prototype tracks selectedId).
                store.selectRecord(id);
                store.toggleDiffSelect(id);
            }
        } else store.selectRecord(id);
    }

    function isDiff(id: string) {
        return diffIds !== null && (diffIds[0] === id || diffIds[1] === id);
    }

    function toggleHost(host: string) {
        const next = new Set(expandedHosts);
        if (next.has(host)) next.delete(host);
        else next.add(host);
        expandedHosts = next;
    }

    function onContext(record: TrafficRecord, e: MouseEvent) {
        contextRecord = record;
        contextX = e.clientX;
        contextY = e.clientY;
    }
</script>

<div class="sessions">
    <div class="sessions-head">
        <h2>{i18n.t("wb.sessions")}</h2>
        <span class="count-pill">{scopedRows.length}</span>
        <div class="head-actions">
            <button
                class="hbtn"
                class:on={viewMode === "tree"}
                title={i18n.t("wb.treeTitle")}
                aria-label={i18n.t("wb.treeTitle")}
                onclick={toggleTree}
            >
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                    <path d="M5 5h5v5H5zM14 14h5v5h-5zM10 7.5h4.5a2 2 0 0 1 2 2V14" />
                </svg>
            </button>
            <button
                class="hbtn"
                class:on={!!diffIds}
                title={i18n.t("wb.diffTwo")}
                aria-label={i18n.t("wb.diffTwo")}
                onclick={() => trafficStore.getState().clearDiffSelect()}
            >
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                    <path d="M12 4v16M7 8l-4 4 4 4M17 8l4 4-4 4" />
                </svg>
            </button>
            <button
                class="hbtn"
                title={i18n.t("wb.clear")}
                aria-label={i18n.t("wb.clear")}
                disabled={records.length === 0}
                onclick={clearAll}
            >
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                    <path d="M5 7h14M9 7V5h6v2M6.5 7l1 13h9l1-13" />
                </svg>
            </button>
        </div>
    </div>

    <div class="filterbar">
        <div class="search">
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                <circle cx="11" cy="11" r="6.5" />
                <path d="m20 20-3.8-3.8" />
            </svg>
            <input
                type="text"
                placeholder={i18n.t("wb.filterPh")}
                autocomplete="off"
                value={search}
                oninput={onSearchInput}
            />
        </div>
        <div class="chips">
            {#each chips as chip (chip.key)}
                <button
                    class="chip"
                    class:active={activeChip === chip.key}
                    onclick={() => pickChip(chip)}
                >
                    {chip.label}
                </button>
            {/each}
        </div>
    </div>

    <div class="session-scroll">
        {#if scopedRows.length === 0}
            <div class="empty-state" style="height:100%">
                <p>{records.length === 0 ? i18n.t("common.none") : ""}</p>
            </div>
        {:else if viewMode === "tree"}
            {#each treeGroups as group (group.host)}
                <button
                    type="button"
                    class="tree-group-label"
                    aria-expanded="true"
                >
                    <svg
                        viewBox="0 0 24 24"
                        fill="none"
                        stroke="currentColor"
                        stroke-width="2"
                        style="transform:rotate(90deg)"
                    >
                        <path d="M9 6l6 6-6 6" />
                    </svg>
                    {group.host} · {group.records.length}
                </button>
                {#each group.records as record (record.id)}
                    <SessionRow
                        {record}
                        selected={record.id === selectedId}
                        diffPick={isDiff(record.id)}
                        collapsed={collapsedThreads.has(record.id)}
                        onclick={(e) => handleClick(record.id, e)}
                        ontoggle={() => toggleThread(record.id)}
                        oncontextmenu={(e) => onContext(record, e)}
                    />
                    {#each visibleReplies(record) as child (child.id)}
                        <SessionRow
                            record={child}
                            selected={child.id === selectedId}
                            diffPick={isDiff(child.id)}
                            onclick={(e) => handleClick(child.id, e)}
                            oncontextmenu={(e) => onContext(child, e)}
                        />
                    {/each}
                {/each}
            {/each}
        {:else}
            {#each scopedRows as record (record.id)}
                <SessionRow
                    {record}
                    selected={record.id === selectedId}
                    diffPick={isDiff(record.id)}
                    collapsed={collapsedThreads.has(record.id)}
                    onclick={(e) => handleClick(record.id, e)}
                    ontoggle={() => toggleThread(record.id)}
                    oncontextmenu={(e) => onContext(record, e)}
                />
                {#each visibleReplies(record) as child (child.id)}
                    <SessionRow
                        record={child}
                        selected={child.id === selectedId}
                        diffPick={isDiff(child.id)}
                        onclick={(e) => handleClick(child.id, e)}
                        oncontextmenu={(e) => onContext(child, e)}
                    />
                {/each}
            {/each}
        {/if}
    </div>

    {#if contextRecord}
        <ContextMenu
            record={contextRecord}
            x={contextX}
            y={contextY}
            onclose={() => (contextRecord = null)}
        />
    {/if}
</div>
