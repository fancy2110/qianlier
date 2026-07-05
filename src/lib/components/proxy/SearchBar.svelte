<script lang="ts">
    import { trafficStore } from "$lib/stores/trafficStore";

    let search = $state("");

    function onInput(e: Event) {
        const value = (e.target as HTMLInputElement).value;
        search = value;
        trafficStore.getState().setSearch(value || undefined);
    }

    function clear() {
        search = "";
        trafficStore.getState().setSearch(undefined);
    }
</script>

<div class="sidebar-search">
    <label class="search">
        <span aria-hidden="true">⌕</span>
        <input
            type="text"
            placeholder="Filter host, path, status..."
            value={search}
            oninput={onInput}
        />
        {#if search}
            <button class="small-icon-button" onclick={clear}>×</button>
        {/if}
    </label>
</div>
