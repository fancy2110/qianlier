<script lang="ts">
    import { copyText } from "$lib/services/clipboard";
    import { saveTextFile } from "$lib/services/saveFile";
    import { toast } from "$lib/stores/toast.svelte";
    import { i18n } from "$lib/i18n/index.svelte";
    import { isTauri } from "@tauri-apps/api/core";
    import { revealFile } from "$lib/services/revealFile";

    let {
        name,
        path,
        mime,
        size,
        canLoad = false,
        loadingFull = false,
        onLoadFull,
        fullText,
        canReveal = false,
    }: {
        name: string;
        path: string;
        mime: string;
        size: number;
        canLoad?: boolean;
        loadingFull?: boolean;
        onLoadFull?: () => void;
        fullText: string | null;
        canReveal?: boolean;
    } = $props();

    function formatSize(value: number): string {
        if (value < 1024) return `${value} B`;
        if (value < 1048576) return `${(value / 1024).toFixed(1)} KB`;
        return `${(value / 1048576).toFixed(2)} MB`;
    }

    async function copy() {
        if (fullText == null) return;
        try {
            await copyText(fullText);
            toast(i18n.t("wb.copyBodyDone"));
        } catch (error) {
            toast(String(error));
        }
    }

    async function save() {
        if (fullText == null) return;
        try {
            await saveTextFile(name, fullText);
            toast(i18n.t("cv.savedFile"));
        } catch (error) {
            toast(String(error));
        }
    }

    async function reveal() {
        try {
            await revealFile(path);
            if (!isTauri()) toast(i18n.t("cv.revealed"));
        } catch (error) {
            toast(isTauri() ? i18n.t("cv.revealFail") : i18n.t("cv.revealed"));
        }
    }
</script>

<div class="file-bar">
    <span class="file-ic">
        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
            <path d="M13 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V9z" />
            <path d="M13 3v6h6" />
        </svg>
    </span>
    <span class="file-meta">
        <span class="file-name">{name}</span>
        <span class="file-sub">
            <span>{formatSize(size)}</span><span class="dot"></span
            ><span>{mime}</span><span class="dot"></span><span>{path}</span>
        </span>
    </span>
    <span class="file-acts">
        {#if canLoad && !loadingFull}
            <button type="button" class="text-btn primary" onclick={onLoadFull}>
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                    <path d="M4 12v7a1 1 0 0 0 1 1h14a1 1 0 0 0 1-1v-7M12 3v13m0-13 4 4m-4-4-4 4" />
                </svg>
                {i18n.t("cv.loadFull")}
            </button>
        {/if}
        <button type="button" class="text-btn" onclick={copy}>
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                <rect x="9" y="9" width="11" height="11" rx="2" />
                <path d="M5 15V5a2 2 0 0 1 2-2h10" />
            </svg>
            {i18n.t("cv.copyAll")}
        </button>
        <button type="button" class="text-btn" onclick={save}>
            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                <path d="M12 3v12m0 0 4-4m-4 4-4-4M4 17v2a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-2" />
            </svg>
            {i18n.t("cv.saveAs")}
        </button>
        {#if canReveal}
            <button type="button" class="text-btn" onclick={reveal}>
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                    <path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" />
                </svg>
                {i18n.t("cv.reveal")}
            </button>
        {/if}
    </span>
</div>
