<script lang="ts">
    import DetailPaneBox from "./DetailPaneBox.svelte";
    import CodePane from "./CodePane.svelte";
    import FileBar from "./FileBar.svelte";
    import { i18n } from "$lib/i18n/index.svelte";
    import {
        designAssetBody,
        designFullBodyText,
    } from "$lib/fixtures/design/records";
    import {
        bodyContentDataUrl,
        bodyRecordText,
    } from "$lib/utils/bodyContent";
    import { kindFromContentType } from "$lib/utils/codeHighlight";
    import type {
        BodyFileRef,
        ResponseRecord,
        TrafficRecord,
    } from "$lib/types/traffic";

    let {
        record,
        response,
    }: {
        record: TrafficRecord;
        response: ResponseRecord;
    } = $props();

    let htmlMode = $state<"preview" | "source">("preview");
    let fullLoaded = $state(false);
    let fullText = $state<string | null>(null);

    const contentType = $derived(
        (response.content_type ?? "").split(";")[0].trim().toLowerCase(),
    );
    const kind = $derived(kindFromContentType(contentType));
    const isImage = $derived(contentType.startsWith("image/"));
    const isHtml = $derived(kind === "html");
    const showPreview = $derived(isHtml && htmlMode === "preview");
    const file = $derived<BodyFileRef | undefined>(response.file);
    const spilled = $derived(!!file && !fullLoaded);

    const inlineText = $derived(
        response.body ? bodyRecordText(response.body) : "",
    );
    const shownText = $derived(fullText ?? inlineText);
    // Prototype file-bar copy/save always operate on f.gen() output, even
    // before "load full" expands the inline viewer.
    const fileFullText = $derived(
        file ? (designFullBodyText(record.id) ?? shownText) : shownText,
    );

    const imageUrl = $derived(
        isImage && response.body
            ? bodyContentDataUrl(response.body.content, contentType)
            : "",
    );
    const imageDims = $derived(
        contentType === "image/svg+xml" ? "720 × 720" : "",
    );

    function formatSize(value: number | null | undefined): string {
        if (value == null) return "—";
        if (value < 1024) return `${value} B`;
        if (value < 1048576) return `${(value / 1024).toFixed(1)} KB`;
        return `${(value / 1048576).toFixed(2)} MB`;
    }

    function loadFull() {
        const text = designFullBodyText(record.id);
        if (text !== null) {
            fullText = text;
            fullLoaded = true;
        }
    }

    function dataUrlFor(text: string, mime: string): string {
        return `data:${mime};base64,${btoa(unescape(encodeURIComponent(text)))}`;
    }

    // Sandboxed HTML preview: inline the captured stylesheet (session 17)
    // and rewrite the captured hero image (session 15) to its data URL.
    let previewDoc = $derived.by(() => {
        if (!showPreview) return "";
        let doc = shownText;
        doc = doc.replace(
            /<link[^>]*rel=["']?stylesheet["']?[^>]*>/gi,
            (tag) => {
                const href = tag.match(/href=["']([^"']+)["']/i)?.[1];
                if (href !== "/static/app.css") return "";
                const css = designAssetBody("design-17");
                return css ? `<style>\n${css}\n</style>` : "";
            },
        );
        doc = doc.replace(
            /(<img[^>]*\ssrc=["'])([^"']+)(["'])/gi,
            (whole, pre: string, src: string, post: string) => {
                if (/^https?:\/\//i.test(src) || src.startsWith("assets/"))
                    return whole;
                if (src === "/assets/earbuds-pro-hero.svg") {
                    const svg = designAssetBody("design-15");
                    return svg ? pre + dataUrlFor(svg, "image/svg+xml") + post : whole;
                }
                return whole;
            },
        );
        return doc;
    });

    const saveName = $derived(
        file?.name ?? `${(record.host ?? "body").replace(/[^a-z0-9.-]/gi, "_")}.txt`,
    );
</script>

{#if response.body_omitted}
    <DetailPaneBox title={i18n.t("wb.pane.respBody")} grow>
        <div class="pane-body scroll">
            <div class="body-note">—</div>
        </div>
    </DetailPaneBox>
{:else if isImage}
    <DetailPaneBox title={i18n.t("wb.pane.respBody")} grow>
        {#snippet actions()}
            {#if imageUrl}
                <a
                    class="bv-open"
                    href={imageUrl}
                    target="_blank"
                    rel="noopener"
                    title={i18n.t("wb.bv.open")}
                >
                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
                        <path d="M14 4h6v6M20 4l-9 9M18 14v5a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V7a1 1 0 0 1 1-1h5" />
                    </svg>
                    {i18n.t("wb.bv.open")}
                </a>
            {/if}
        {/snippet}
        <div class="pane-body img-viewer">
            <div class="img-stage">
                {#if imageUrl}<img src={imageUrl} alt="" />{/if}
            </div>
            <div class="img-meta">
                <span><b>{contentType}</b></span>
                {#if imageDims}
                    <span>{i18n.t("wb.bv.dims")} <b>{imageDims}</b></span>
                {/if}
                <span>{i18n.t("wb.bv.size")} <b>{formatSize(response.content_length)}</b></span>
            </div>
        </div>
    </DetailPaneBox>
{:else if showPreview}
    <DetailPaneBox title={i18n.t("wb.pane.respBody")} grow>
        {#snippet actions()}
            <span class="bv-seg" role="tablist">
                <button type="button" class:active={htmlMode === "preview"} onclick={() => (htmlMode = "preview")}>
                    {i18n.t("wb.bv.preview")}
                </button>
                <button type="button" onclick={() => (htmlMode = "source")}>
                    {i18n.t("wb.bv.source")}
                </button>
            </span>
        {/snippet}
        <div class="pane-body frame-wrap">
            <iframe
                class="frame-preview fill"
                title="HTML preview"
                sandbox="allow-same-origin"
                srcdoc={previewDoc}
            ></iframe>
            <div class="img-meta">
                <span>{i18n.t("wb.bv.sandbox")}</span>
            </div>
        </div>
    </DetailPaneBox>
{:else}
    <CodePane
        title={i18n.t("wb.pane.respBody")}
        text={shownText || null}
        {kind}
        {saveName}
        truncated={spilled && shownText !== ""}
        grow
    >
        {#snippet extra()}
            {#if isHtml}
                <span class="bv-seg" role="tablist">
                    <button type="button" class:active={htmlMode === "preview"} onclick={() => (htmlMode = "preview")}>
                        {i18n.t("wb.bv.preview")}
                    </button>
                    <button type="button" class:active={htmlMode === "source"} onclick={() => (htmlMode = "source")}>
                        {i18n.t("wb.bv.source")}
                    </button>
                </span>
            {/if}
        {/snippet}
        {#snippet bar()}
            {#if file}
                <FileBar
                    name={file.name}
                    path={file.path}
                    mime={file.mime}
                    size={file.size}
                    canLoad={spilled}
                    onLoadFull={loadFull}
                    fullText={fileFullText}
                    canReveal={!!file.path}
                />
            {/if}
        {/snippet}
    </CodePane>
{/if}
