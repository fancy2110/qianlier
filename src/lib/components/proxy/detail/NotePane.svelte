<script lang="ts">
    import DetailPaneBox from "./DetailPaneBox.svelte";

    let {
        title,
        note,
    }: {
        title: string;
        note: string;
    } = $props();
</script>

<DetailPaneBox {title}>
    <div class="pane-body scroll">
        <div class="body-note">{note}</div>
    </div>
</DetailPaneBox>
