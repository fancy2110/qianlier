<script lang="ts">
    import type { Snippet } from "svelte";

    let {
        title,
        grow = false,
        autosize = false,
        actions,
        children,
    }: {
        title: string;
        grow?: boolean;
        autosize?: boolean;
        actions?: Snippet;
        children: Snippet;
    } = $props();
</script>

<div
    class="pane"
    class:pane-grow={grow}
    class:pane-autosize={autosize}
>
    <div class="pane-head">
        <h4>{title}</h4>
        {#if actions}
            <div class="pane-actions">{@render actions()}</div>
        {/if}
    </div>
    {@render children()}
</div>
