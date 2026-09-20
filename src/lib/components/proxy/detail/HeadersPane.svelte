<script lang="ts">
    import DetailPaneBox from "./DetailPaneBox.svelte";
    import { copyText } from "$lib/services/clipboard";
    import { toast } from "$lib/stores/toast.svelte";
    import { i18n } from "$lib/i18n/index.svelte";

    let {
        title,
        headers,
        autosize = false,
    }: {
        title: string;
        headers: Record<string, string[]> | Record<string, string>;
        autosize?: boolean;
    } = $props();

    type Entry = { key: string; value: string };
    let rows = $derived.by<Entry[]>(() => {
        if (!headers) return [];
        return Object.entries(headers).map(([key, value]) => ({
            key,
            value: Array.isArray(value) ? value.join(", ") : String(value),
        }));
    });

    async function copyAll() {
        if (!rows.length) return;
        try {
            await copyText(rows.map((r) => `${r.key}: ${r.value}`).join("\n"));
            toast(i18n.t("cv.copyBodyDone"));
        } catch (error) {
            toast(String(error));
        }
    }
</script>

<DetailPaneBox {title} {autosize}>
    {#snippet actions()}
        {#if rows.length}
            <button
                type="button"
                class="hbtn"
                title={i18n.t("cv.copy")}
                aria-label={i18n.t("cv.copy")}
                onclick={copyAll}
            >
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                    <rect x="9" y="9" width="11" height="11" rx="2" />
                    <path d="M5 15V5a2 2 0 0 1 2-2h10" />
                </svg>
            </button>
        {/if}
    {/snippet}
    <div class="pane-body scroll">
        {#if rows.length}
            <table class="hdr-table">
                <tbody>
                {#each rows as row (row.key)}
                    <tr>
                        <td class="hk">{row.key}</td>
                        <td class="hv">{row.value}</td>
                    </tr>
                {/each}
                </tbody>
            </table>
        {:else}
            <div class="body-note">{i18n.t("wb.noHeaders")}</div>
        {/if}
    </div>
</DetailPaneBox>
