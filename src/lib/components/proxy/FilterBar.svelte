<script lang="ts">
    import { trafficStore } from "$lib/stores/trafficStore";
    import type { TrafficFilter } from "$lib/types/traffic";
    import { onDestroy } from "svelte";
    import { onAppCommand } from "$lib/services/appCommands";

    const options: {
        value: string;
        label: string;
        filter: Partial<TrafficFilter>;
    }[] = [
        { value: "all", label: "All", filter: {} },
        { value: "2xx", label: "2xx", filter: { statusFilter: 200 } },
        { value: "3xx", label: "3xx", filter: { statusFilter: 300 } },
        { value: "4xx", label: "4xx", filter: { statusFilter: 400 } },
        { value: "5xx", label: "5xx", filter: { statusFilter: 500 } },
        { value: "https", label: "HTTPS", filter: { tlsFilter: true } },
    ];

    const initialFilter = trafficStore.getState().filter;
    let search = $state(initialFilter.search ?? "");
    let selectedFilter = $state(
        initialFilter.tlsFilter
            ? "https"
            : initialFilter.statusFilter
              ? `${Math.floor(initialFilter.statusFilter / 100)}xx`
              : "all",
    );
    let searchInput: HTMLInputElement;
    const stopFocus = onAppCommand("focus-search", () => {
        searchInput?.focus();
        searchInput?.select();
    });
    const stopClear = onAppCommand("clear-search", clearSearch);
    onDestroy(() => {
        stopFocus();
        stopClear();
    });

    function updateSearch(event: Event) {
        search = (event.currentTarget as HTMLInputElement).value;
        trafficStore.getState().setSearch(search || undefined);
    }

    function clearSearch() {
        search = "";
        trafficStore.getState().setSearch(undefined);
    }

    function updateStatus(event: Event) {
        selectedFilter = (event.currentTarget as HTMLSelectElement).value;
        const option =
            options.find((candidate) => candidate.value === selectedFilter) ??
            options[0];
        const currentSearch = trafficStore.getState().filter.search;
        trafficStore.getState().setFilter({
            ...option.filter,
            ...(currentSearch ? { search: currentSearch } : {}),
        } as TrafficFilter);
    }
</script>

<div class="session-filterbar">
    <div class="filter-combo">
        <span class="filter-search-icon" aria-hidden="true">⌕</span>
        <input
            bind:this={searchInput}
            class="filter-search-input"
            type="text"
            placeholder="Filter host or path..."
            value={search}
            oninput={updateSearch}
        />
        {#if search}
            <button
                class="filter-clear"
                aria-label="Clear filter"
                title="Clear filter"
                onclick={clearSearch}>×</button
            >
        {/if}
        <span class="filter-divider" aria-hidden="true"></span>
        <label class="status-filter-menu">
            <select
                aria-label="Status filter"
                value={selectedFilter}
                onchange={updateStatus}
            >
                {#each options as option}
                    <option value={option.value}>{option.label}</option>
                {/each}
            </select>
        </label>
    </div>
</div>
