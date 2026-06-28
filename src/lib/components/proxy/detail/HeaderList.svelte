<script lang="ts">
  let {
    headers,
    emptyText = 'No headers',
  }: {
    headers: Record<string, string[]>;
    emptyText?: string;
  } = $props();

  let entries = $derived(
    Object.entries(headers).sort(([left], [right]) => left.localeCompare(right)),
  );
</script>

{#if entries.length === 0}
  <div class="detail-empty">{emptyText}</div>
{:else}
  <div class="detail-rows">
    {#each entries as [name, values]}
      <div class="detail-row header-detail-row">
        <strong>{name}</strong>
        <span class="header-values">
          {#each values as value}
            <code>{value}</code>
          {/each}
        </span>
      </div>
    {/each}
  </div>
{/if}
