<script lang="ts">
    import type { Snippet } from "svelte";
    import DetailPaneBox from "./DetailPaneBox.svelte";
    import { copyText } from "$lib/services/clipboard";
    import { saveTextFile } from "$lib/services/saveFile";
    import { toast } from "$lib/stores/toast.svelte";
    import { i18n } from "$lib/i18n/index.svelte";
    import { renderCode, type CodeKind } from "$lib/utils/codeHighlight";

    let {
        title,
        text,
        kind = "text",
        saveName = "body.txt",
        grow = false,
        autosize = false,
        extra,
        bar,
        truncated = false,
    }: {
        title: string;
        text: string | null | undefined;
        kind?: CodeKind;
        saveName?: string;
        grow?: boolean;
        autosize?: boolean;
        wrap?: boolean;
        extra?: Snippet;
        /** Optional strip rendered between the pane head and body (file bar). */
        bar?: Snippet;
        /** Show the large-body preview fade with a truncated hint. */
        truncated?: boolean;
    } = $props();

    let softWrap = $state(true);
    let html = $derived(text == null ? "" : renderCode(text, kind));

    async function copy() {
        if (text == null) return;
        try {
            await copyText(text);
            toast(i18n.t("wb.copyBodyDone"));
        } catch (error) {
            toast(String(error));
        }
    }

    async function save() {
        if (text == null) return;
        try {
            await saveTextFile(saveName, text);
            toast(i18n.t("cv.savedFile"));
        } catch (error) {
            toast(String(error));
        }
    }
</script>

<DetailPaneBox {title} {grow} {autosize}>
    {#snippet actions()}
        {#if extra}{@render extra()}{/if}
        {#if text != null}
            <button
                type="button"
                class="hbtn"
                class:on={softWrap}
                title={i18n.t("cv.wrap")}
                aria-label={i18n.t("cv.wrap")}
                aria-pressed={softWrap}
                onclick={() => (softWrap = !softWrap)}
            >
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                    <path d="M4 6h16M4 12h16M4 18h10M18 15l3 3-3 3" />
                </svg>
            </button>
            <button
                type="button"
                class="hbtn"
                title={i18n.t("cv.copy")}
                aria-label={i18n.t("cv.copy")}
                onclick={copy}
            >
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                    <rect x="9" y="9" width="11" height="11" rx="2" />
                    <path d="M5 15V5a2 2 0 0 1 2-2h10" />
                </svg>
            </button>
            <button
                type="button"
                class="hbtn"
                title={i18n.t("cv.saveAs")}
                aria-label={i18n.t("cv.saveAs")}
                onclick={save}
            >
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                    <path d="M12 3v12m0 0 4-4m-4 4-4-4M4 17v2a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-2" />
                </svg>
            </button>
        {/if}
    {/snippet}
    {#if bar}{@render bar()}{/if}
    <div class="pane-body scroll">
        {#if text != null && text !== ""}
            <pre
                class="code fill-code {softWrap ? "code-src" : "code-nowrap"}"
            >{@html html}</pre>
            {#if truncated}
                <div class="cv-fade">
                    <span class="cv-more">{i18n.t("cv.truncatedHint")}</span>
                </div>
            {/if}
        {:else}
            <div class="body-note">—</div>
        {/if}
    </div>
</DetailPaneBox>
