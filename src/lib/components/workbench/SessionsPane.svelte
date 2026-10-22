<script lang="ts">
    import { onDestroy } from "svelte";
    import {
        trafficStore,
        collectAppOptions,
    } from "$lib/stores/trafficStore";
    import { i18n } from "$lib/i18n/index.svelte";
    import { confirmDialog } from "$lib/stores/confirm.svelte";
    import { sessionMarks } from "$lib/stores/sessionMarks.svelte";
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
    let treeData = $state(trafficStore.getState().treeData);
    let viewMode = $state(trafficStore.getState().viewMode);
    let loadError = $state(trafficStore.getState().loadError);
    // Mirror the store filter into a reactive value: reading `getState()`
    // inside `$derived` would never re-run on filter changes.
    let filter = $state<TrafficFilter>(trafficStore.getState().filter);
    let searchInputValue = $state(
        trafficStore.getState().filter.search ?? "",
    );
    let searchInput = $state<HTMLInputElement | null>(null);
    let searchBox = $state<HTMLDivElement | null>(null);

    // Tag autocomplete state
    let sugOpen = $state(false);
    let sugIndex = $state(0);
    let sugItems = $state<{ tg: string; n: number }[]>([]);

    let activeChip = $derived<ChipKey>(
        filter.tlsFilter
            ? "https"
            : filter.statusFilter
              ? (`${Math.floor(filter.statusFilter / 100)}xx` as ChipKey)
              : "all",
    );

    let expandedHosts = $state(
        new Set<string>(trafficStore.getState().treeData.map((g) => g.host)),
    );
    // New arrivals while a host group is collapsed: never auto-expand, just
    // flag the label. Counts the records added since the host was last viewed.
    let unseenByHost = $state<Map<string, number>>(new Map());
    // Previous per-host record-id sets, used to detect genuinely new rows
    // (records are newest-first, so we diff rather than trusting length).
    let seenIdsByHost = new Map<string, Set<string>>(
        trafficStore.getState().treeData.map((g) => [
            g.host,
            new Set(g.records.map((r) => r.id)),
        ]),
    );

    const unsub = trafficStore.subscribe((s) => {
        records = s.records;
        filtered = s.filteredRecords;
        selectedId = s.selectedId;
        viewMode = s.viewMode;
        loadError = s.loadError;
        filter = s.filter;
        searchInputValue = s.filter.search ?? "";
        if (s.treeData !== treeData) {
            const collapsed = new Set(
                treeData
                    .map((g) => g.host)
                    .filter((h) => !expandedHosts.has(h)),
            );
            treeData = s.treeData;
            // Preserve each host's expand state; brand-new hosts default to
            // expanded. Collapsed hosts stay collapsed even with new traffic.
            expandedHosts = new Set(
                s.treeData.map((g) => g.host).filter((h) => !collapsed.has(h)),
            );

            // Count newly arrived rows for hosts that are currently collapsed.
            const nextUnseen = new Map(unseenByHost);
            const nextSeen = new Map<string, Set<string>>();
            for (const group of s.treeData) {
                const current = new Set(group.records.map((r) => r.id));
                const previous = seenIdsByHost.get(group.host);
                if (!expandedHosts.has(group.host) && previous) {
                    let added = 0;
                    for (const id of current) {
                        if (!previous.has(id)) added += 1;
                    }
                    if (added > 0) {
                        nextUnseen.set(
                            group.host,
                            (nextUnseen.get(group.host) ?? 0) + added,
                        );
                    }
                }
                nextSeen.set(group.host, current);
            }
            seenIdsByHost = nextSeen;
            unseenByHost = nextUnseen;
        }
    });
    onDestroy(unsub);

    let contextRecord = $state<TrafficRecord | null>(null);
    let contextX = $state(0);
    let contextY = $state(0);
    let collapsedThreads = $state<Set<string>>(new Set());

    // Originating-application filter options, aggregated from all live
    // records (not the already-filtered list, so switching apps stays
    // possible while a filter is active).
    let appOptions = $derived(collectAppOptions(records));
    let activeAppFilter = $derived(filter.appFilter ?? "");
    function onAppFilterChange(e: Event) {
        const value = (e.currentTarget as HTMLSelectElement).value;
        trafficStore.getState().setAppFilter(value || undefined);
    }

    // Tags available over the scope-filtered corpus, occurrence-sorted.
    let scopedRowsAll = $derived(
        filtered.filter((r) => captureScope.allows(r.appId)),
    );
    let availableTags = $derived(sessionMarks.tagCounts(scopedRowsAll));

    // A trailing "#frag" is an in-progress tag token, not free text.
    function stripTagToken(q: string): string {
        return q.replace(/#[^\s#]*$/, "").trim();
    }

    function recordMatchesMarks(r: TrafficRecord): boolean {
        if (sessionMarks.favOnly && !sessionMarks.isFav(r.id)) return false;
        if (!sessionMarks.matchesTags(r.id)) return false;
        return true;
    }

    // Plain (non-mark) traffic-store filtering already applied; this adds
    // scope + marks and floats favorites to the top (newest within group).
    let scopedRows = $derived.by(() => {
        const rows = scopedRowsAll.filter(recordMatchesMarks);
        if (rows.some((r) => sessionMarks.isFav(r.id))) {
            return [...rows].sort(
                (a, b) =>
                    (sessionMarks.isFav(b.id) ? 1 : 0) -
                        (sessionMarks.isFav(a.id) ? 1 : 0) ||
                    (b.time ?? "").localeCompare(a.time ?? ""),
            );
        }
        return rows;
    });

    let treeGroups = $derived.by(() => {
        const groups: {
            host: string;
            scheme: string;
            records: TrafficRecord[];
        }[] = [];
        const index = new Map<
            string,
            { host: string; scheme: string; records: TrafficRecord[] }
        >();
        for (const row of scopedRows) {
            const host = (row.host || row.title || "unknown").toLowerCase();
            let group = index.get(host);
            if (!group) {
                group = {
                    host,
                    scheme: row.tlsEnabled ? "https" : "http",
                    records: [],
                };
                index.set(host, group);
                groups.push(group);
            }
            group.records.push(row);
        }
        return groups;
    });

    function toggleThread(id: string) {
        const next = new Set(collapsedThreads);
        if (next.has(id)) next.delete(id);
        else next.add(id);
        collapsedThreads = next;
    }

    function childMatches(child: TrafficRecord, query: string | undefined): boolean {
        if (!captureScope.allows(child.appId)) return false;
        if (!recordMatchesMarks(child)) return false;
        if (query) {
            const hay = `${child.host ?? ""}${child.path ?? ""}`.toLowerCase();
            if (!hay.includes(query)) return false;
        }
        return true;
    }

    function visibleReplies(record: TrafficRecord): TrafficRecord[] {
        if (collapsedThreads.has(record.id)) return [];
        const query = stripTagToken(searchInputValue).toLowerCase();
        return (record.replies ?? []).filter((child) =>
            childMatches(child, query),
        );
    }

    // ── Search box: free text + inline "#tag" chips + autocomplete ──
    function commitSearch(value: string) {
        searchInputValue = value;
        const q = stripTagToken(value);
        trafficStore.getState().setSearch(q || undefined);
    }

    function activeTagToken(): string | null {
        const m = /(?:^|\s)#([^\s#]*)$/.exec(searchInputValue);
        return m ? m[1] : null;
    }

    function openSuggest() {
        const frag = (activeTagToken() ?? "").toLowerCase();
        sugItems = availableTags
            .filter(
                ([tg]) =>
                    !sessionMarks.hasTagFilter(tg) &&
                    tg.toLowerCase().includes(frag),
            )
            .map(([tg, n]) => ({ tg, n }));
        sugIndex = 0;
        sugOpen = true;
    }

    function closeSuggest() {
        sugOpen = false;
        sugIndex = 0;
        sugItems = [];
    }

    function commitTag(tg: string) {
        sessionMarks.addTagFilter(tg);
        const next = searchInputValue
            .replace(/(?:^|\s)#[^\s#]*$/, "")
            .replace(/\s+$/, "");
        commitSearch(next);
        closeSuggest();
        ensureVisibleSelection();
        requestAnimationFrame(() => searchInput?.focus());
    }

    function removeTagFilter(tg: string) {
        sessionMarks.removeTagFilter(tg);
        ensureVisibleSelection();
        searchInput?.focus();
    }

    function onSearchKeydown(e: KeyboardEvent) {
        const v = (e.currentTarget as HTMLInputElement).value;
        if (sugOpen && sugItems.length) {
            if (e.key === "ArrowDown") {
                e.preventDefault();
                sugIndex = (sugIndex + 1) % sugItems.length;
                return;
            }
            if (e.key === "ArrowUp") {
                e.preventDefault();
                sugIndex = (sugIndex - 1 + sugItems.length) % sugItems.length;
                return;
            }
            if (e.key === "Enter" || e.key === "Tab") {
                e.preventDefault();
                commitTag(sugItems[sugIndex].tg);
                return;
            }
            if (e.key === "Escape") {
                e.preventDefault();
                closeSuggest();
                return;
            }
        }
        if (e.key === "#" && (v.length === 0 || /\s$/.test(v))) {
            setTimeout(openSuggest, 0);
        }
        if (
            e.key === "Backspace" &&
            v === "" &&
            sessionMarks.tagFilter.size > 0
        ) {
            e.preventDefault();
            const last = [...sessionMarks.tagFilter].pop();
            if (last) removeTagFilter(last);
        }
    }

    function onSearchInput(e: Event) {
        const value = (e.currentTarget as HTMLInputElement).value;
        commitSearch(value);
        if (activeTagToken() !== null || /(?:^|\s)#$/.test(value)) openSuggest();
        else if (sugOpen) closeSuggest();
    }

    function onSuggestPointerdown(e: PointerEvent) {
        if ((e.target as HTMLElement).closest(".s-sug-item")) e.preventDefault();
    }

    function onSuggestClick(e: MouseEvent) {
        const item = (e.target as HTMLElement).closest<HTMLElement>(".s-sug-item");
        if (!item) return;
        e.preventDefault();
        commitTag(sugItems[Number(item.dataset.sugi)].tg);
    }

    function ensureVisibleSelection() {
        if (sessionMarks.favOnly || sessionMarks.tagFilter.size > 0) {
            if (
                selectedId &&
                scopedRows.some((x) => x.id === selectedId)
            )
                return;
            const first = scopedRows[0];
            if (first) trafficStore.getState().selectRecord(first.id);
        }
    }

    function pickChip(chip: (typeof chips)[number]) {
        // Keep the current free-text + tag chips: tag chips live in
        // sessionMarks, only free text rides in the traffic filter.
        const currentSearch = stripTagToken(searchInputValue) || undefined;
        const currentAppFilter = activeAppFilter || undefined;
        trafficStore.getState().setFilter({
            ...chip.filter,
            ...(currentSearch ? { search: currentSearch } : {}),
            ...(currentAppFilter ? { appFilter: currentAppFilter } : {}),
        } as TrafficFilter);
    }

    function toggleTree() {
        trafficStore
            .getState()
            .setViewMode(viewMode === "tree" ? "list" : "tree");
    }

    function toggleFavFilter() {
        sessionMarks.toggleFavOnly();
        ensureVisibleSelection();
    }

    function toggleFav(id: string) {
        const on = sessionMarks.toggleFav(id);
        ensureVisibleSelection();
        return on;
    }

    async function clearAll() {
        const ok = await confirmDialog({
            title: i18n.t("wb.clear"),
            message: i18n.t("wb.clear") + "?",
            confirmText: i18n.t("wb.clear"),
        });
        if (ok) await trafficStore.getState().clearAll();
    }

    function handleClick(id: string) {
        trafficStore.getState().selectRecord(id);
    }

    function toggleHost(host: string) {
        const next = new Set(expandedHosts);
        if (next.has(host)) {
            next.delete(host);
        } else {
            next.add(host);
            // Viewing the host clears its new-arrival highlight.
            const nextUnseen = new Map(unseenByHost);
            nextUnseen.delete(host);
            unseenByHost = nextUnseen;
        }
        expandedHosts = next;
    }

    function onContext(record: TrafficRecord, e: MouseEvent) {
        trafficStore.getState().selectRecord(record.id);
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
                class:on={sessionMarks.favOnly}
                title={i18n.t("wb.favFilterTitle")}
                aria-label={i18n.t("wb.favFilterTitle")}
                aria-pressed={sessionMarks.favOnly}
                onclick={toggleFavFilter}
            >
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                    <path d="M12 3.2l2.6 5.3 5.9.9-4.3 4.1 1 5.8L12 16.5l-5.2 2.8 1-5.8-4.3-4.1 5.9-.9z" />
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
        <div class="search" bind:this={searchBox}>
            <svg class="s-glass" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                <circle cx="11" cy="11" r="6.5" />
                <path d="m20 20-3.8-3.8" />
            </svg>
            {#each [...sessionMarks.tagFilter] as tg (tg)}
                <span class="s-tagchip">
                    <span class="tx">{tg}</span>
                    <button
                        type="button"
                        title={i18n.t("wb.tagRemove")}
                        aria-label={i18n.t("wb.tagRemove")}
                        onclick={() => removeTagFilter(tg)}
                    >
                        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2"><path d="M6 6l12 12M18 6 6 18" /></svg>
                    </button>
                </span>
            {/each}
            <input
                bind:this={searchInput}
                type="text"
                placeholder={i18n.t("wb.filterPhTag")}
                autocomplete="off"
                value={searchInputValue}
                oninput={onSearchInput}
                onkeydown={onSearchKeydown}
                onfocus={() => {
                    if (activeTagToken() !== null) openSuggest();
                }}
                onblur={() =>
                    setTimeout(() => {
                        if (!searchBox?.matches(":focus-within")) closeSuggest();
                    }, 120)}
            />
            {#if sugOpen}
                <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
                <div
                    class="s-suggest"
                    onpointerdown={onSuggestPointerdown}
                    onclick={onSuggestClick}
                >
                    {#if sugItems.length === 0}
                        <div class="s-sug-none">{i18n.t("wb.tagNoMatch")}</div>
                    {:else}
                        <div class="s-sug-label">{i18n.t("wb.tagFilterBy")}</div>
                        {#each sugItems as it, i (it.tg)}
                            <button
                                type="button"
                                class="s-sug-item"
                                class:active={i === sugIndex}
                                data-sugi={i}
                            >
                                <span class="hash">#</span>
                                <span class="nm">{it.tg}</span>
                                <span class="sn">{it.n}</span>
                            </button>
                        {/each}
                    {/if}
                </div>
            {/if}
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
            {#if appOptions.length > 0}
                <select
                    class="app-filter"
                    aria-label={i18n.t("wb.appFilter")}
                    title={i18n.t("wb.appFilter")}
                    value={activeAppFilter}
                    onchange={onAppFilterChange}
                >
                    <option value="">{i18n.t("wb.appFilterAll")}</option>
                    {#each appOptions as app (app.appId)}
                        <option value={app.appId}>{app.appLabel} · {app.count}</option>
                    {/each}
                </select>
            {/if}
        </div>
    </div>

    <div class="session-scroll">
        {#if scopedRows.length === 0}
            <div class="empty-state" style="height:100%">
                <p>
                    {loadError
                        ? i18n.t("wb.loadFailed", { error: loadError })
                        : records.length === 0
                          ? i18n.t("common.none")
                          : ""}
                </p>
            </div>
        {:else if viewMode === "tree"}
            {#each treeGroups as group (group.host)}
                {@const hostExpanded = expandedHosts.has(group.host)}
                {@const unseen = unseenByHost.get(group.host) ?? 0}
                <div class="tree-group">
                <button
                    type="button"
                    class="tree-group-label"
                    class:has-new={!hostExpanded && unseen > 0}
                    aria-expanded={hostExpanded}
                    onclick={() => toggleHost(group.host)}
                    onkeydown={(e) => e.key === "Enter" && toggleHost(group.host)}
                >
                    <svg
                        class="tree-chevron"
                        class:open={hostExpanded}
                        viewBox="0 0 24 24"
                        fill="none"
                        stroke="currentColor"
                        stroke-width="2"
                    >
                        <path d="M9 6l6 6-6 6" />
                    </svg>
                    <span class="tree-group-name">{group.scheme}://{group.host}</span>
                    <span class="tree-group-count">{group.records.length}</span>
                    {#if !hostExpanded && unseen > 0}
                        <span class="tree-unseen" title={i18n.t("wb.newRequests", { n: unseen })}>
                            <span class="tree-unseen-dot" aria-hidden="true"></span>
                            {unseen}
                        </span>
                    {/if}
                </button>
                {#if hostExpanded}
                    {#each group.records as record (record.id)}
                        <SessionRow
                            {record}
                            showHost={false}
                            compact
                            selected={record.id === selectedId}
                            collapsed={collapsedThreads.has(record.id)}
                            onclick={() => handleClick(record.id)}
                            ontoggle={() => toggleThread(record.id)}
                            onfav={toggleFav}
                            oncontextmenu={(e) => onContext(record, e)}
                        />
                        {#each visibleReplies(record) as child (child.id)}
                            <SessionRow
                                record={child}
                                showHost={false}
                                compact
                                selected={child.id === selectedId}
                                onclick={() => handleClick(child.id)}
                                oncontextmenu={(e) => onContext(child, e)}
                            />
                        {/each}
                    {/each}
                {/if}
                </div>
            {/each}
        {:else}
            {#each scopedRows as record (record.id)}
                <SessionRow
                    {record}
                    selected={record.id === selectedId}
                    collapsed={collapsedThreads.has(record.id)}
                    onclick={() => handleClick(record.id)}
                    ontoggle={() => toggleThread(record.id)}
                    onfav={toggleFav}
                    oncontextmenu={(e) => onContext(record, e)}
                />
                {#each visibleReplies(record) as child (child.id)}
                    <SessionRow
                        record={child}
                        selected={child.id === selectedId}
                        onclick={() => handleClick(child.id)}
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
