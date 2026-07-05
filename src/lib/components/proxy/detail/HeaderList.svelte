<script lang="ts">
    let {
        headers,
        emptyText = "No headers",
    }: {
        headers: Record<string, string[]>;
        emptyText?: string;
    } = $props();

    let entries = $derived(
        Object.entries(headers).sort(([left], [right]) =>
            left.localeCompare(right),
        ),
    );
</script>

{#if entries.length === 0}
    <div class="detail-empty">{emptyText}</div>
{:else}
    <table class="header-table">
        <thead>
            <tr><th>Name</th><th>Value</th></tr>
        </thead>
        <tbody>
            {#each entries as [name, values]}
                {#each values as value, index}
                    <tr>
                        <th>{index === 0 ? name : ""}</th>
                        <td><code>{value}</code></td>
                    </tr>
                {/each}
            {/each}
        </tbody>
    </table>
{/if}
