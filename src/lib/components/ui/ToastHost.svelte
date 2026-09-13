<script lang="ts">
    import { toastStore } from "$lib/stores/toast.svelte";
</script>

{#each toastStore.items as item (item.id)}
    <div class="toast show" role="status">{item.message}</div>
{/each}
