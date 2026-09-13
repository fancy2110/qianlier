<script lang="ts">
    import { i18n } from "$lib/i18n/index.svelte";

    let { title, subtitle = "" }: { title: string; subtitle?: string } =
        $props();
</script>

<div class="page">
    <div class="page-head">
        <div>
            <h1>{title}</h1>
            {#if subtitle}<p>{subtitle}</p>{/if}
        </div>
    </div>
    <div class="page-body">
        <div class="empty-state" style="height:60vh">
            <svg
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                stroke-width="1.5"
                aria-hidden="true"
            >
                <rect x="3" y="4" width="18" height="16" rx="2" />
                <path d="M3 9h18M8 4v5" />
            </svg>
            <p>{i18n.t("app.short")}</p>
        </div>
    </div>
</div>
