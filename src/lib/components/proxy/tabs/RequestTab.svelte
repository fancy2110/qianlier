<script lang="ts">
    import { detailStore } from "$lib/stores/detailStore.svelte";
    import { i18n } from "$lib/i18n/index.svelte";
    import HeadersPane from "$lib/components/proxy/detail/HeadersPane.svelte";
    import CodePane from "$lib/components/proxy/detail/CodePane.svelte";
    import NotePane from "$lib/components/proxy/detail/NotePane.svelte";
    import { bodyRecordText } from "$lib/utils/bodyContent";
    import { kindFromContentType } from "$lib/utils/codeHighlight";
    import type { ProxyTrafficDetail } from "$lib/types/traffic";

    const isWs = $derived(!!detailStore.record?.ws_frame?.opcode || (detailStore.record?.ws_frames?.length ?? 0) > 0);
    const detail = $derived(detailStore.detail as ProxyTrafficDetail | null);
    const request = $derived(detail?.request ?? null);
    const headers = $derived(request?.headers ?? {});
    const bodyText = $derived(
        request?.body ? bodyRecordText(request.body) : null,
    );
    const kind = $derived(
        kindFromContentType(request?.content_type),
    );
    const saveName = $derived(
        `${(detailStore.record?.host ?? "request").replace(/[^a-z0-9.-]/gi, "_")}-req.txt`,
    );
</script>

{#if detail && request}
    <div class="cv-grid">
        <HeadersPane
            title={i18n.t("wb.pane.reqHeaders")}
            {headers}
        />
        {#if isWs}
            <NotePane
                title={i18n.t("wb.pane.reqBody")}
                note={i18n.t("wb.wsUpgradeNote")}
            />
        {:else if bodyText === null}
            <NotePane
                title={i18n.t("wb.pane.reqBody")}
                note={i18n.t("wb.noReqBody")}
            />
        {:else}
            <CodePane
                title={i18n.t("wb.pane.reqBody")}
                text={bodyText}
                kind={kind === "text" ? "json" : kind}
                {saveName}
            />
        {/if}
    </div>
{/if}
