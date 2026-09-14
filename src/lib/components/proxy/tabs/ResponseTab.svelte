<script lang="ts">
    import { detailStore } from "$lib/stores/detailStore.svelte";
    import { i18n } from "$lib/i18n/index.svelte";
    import HeadersPane from "$lib/components/proxy/detail/HeadersPane.svelte";
    import NotePane from "$lib/components/proxy/detail/NotePane.svelte";
    import ResponseBodyPane from "$lib/components/proxy/detail/ResponseBodyPane.svelte";
    import type { ProxyTrafficDetail } from "$lib/types/traffic";

    const record = $derived(detailStore.record);
    const detail = $derived(detailStore.detail as ProxyTrafficDetail | null);
    const response = $derived(detail?.response ?? null);
    const headers = $derived(response?.headers ?? {});

    // Rich body types stack (headers auto-size, body fills the rest); plain
    // textual bodies share the side-by-side grid with the headers pane.
    const stack = $derived.by(() => {
        if (!response) return false;
        const ct = (response.content_type ?? "").toLowerCase();
        return (
            /^image\//.test(ct) ||
            /html|xhtml/.test(ct) ||
            /css/.test(ct) ||
            !!response.file
        );
    });
</script>

{#if record && detail && response}
    {#if response.body === null && !response.file}
        <div class="cv-grid">
            <HeadersPane
                title={i18n.t("wb.pane.respHeaders")}
                {headers}
            />
            <NotePane
                title={i18n.t("wb.pane.respBody")}
                note={i18n
                    .t("wb.noRespBody", { s: response.status_text })}
            />
        </div>
    {:else if stack}
        <div class="cv-stack">
            <HeadersPane
                title={i18n.t("wb.pane.respHeaders")}
                {headers}
                autosize
            />
            <ResponseBodyPane {record} {response} />
        </div>
    {:else}
        <div class="cv-grid">
            <HeadersPane
                title={i18n.t("wb.pane.respHeaders")}
                {headers}
            />
            <ResponseBodyPane {record} {response} />
        </div>
    {/if}
{/if}
