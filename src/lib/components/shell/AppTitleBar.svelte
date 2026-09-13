<script lang="ts">
    import { themeStore } from "$lib/stores/theme.svelte";
    import { i18n } from "$lib/i18n/index.svelte";
    import { router } from "$lib/stores/router.svelte";

    let { documentTitle = "" }: { documentTitle?: string } = $props();

    const ICON_SUN =
        '<circle cx="12" cy="12" r="4.2"/><path d="M12 2.5v2.4M12 19.1v2.4M2.5 12H4.9M19.1 12h2.4M5 5l1.7 1.7M17.3 17.3 19 19M19 5l-1.7 1.7M6.7 17.3 5 19"/>';
    const ICON_MOON =
        '<path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z"/>';

    const themeTitle = $derived(
        themeStore.theme === "light"
            ? i18n.t("theme.toDark")
            : i18n.t("theme.toLight"),
    );
    const navLabel = $derived(i18n.t("nav." + router.route));
</script>

<header class="titlebar" data-tauri-drag-region>
    <span class="traffic" aria-hidden="true"><i></i><i></i><i></i></span>
    <span class="title-doc">
        <strong>{i18n.t("app.short")}</strong> · {navLabel}{documentTitle
            ? ` — ${documentTitle}`
            : ""}
    </span>
    <div class="titlebar-right" data-tauri-drag-region="false">
        <button
            class="win-btn lang-toggle"
            title={i18n.t("lang.toggle")}
            aria-label={i18n.t("lang.toggle")}
            onclick={() => i18n.toggleLang()}
        >
            {i18n.isEn ? "中" : "EN"}
        </button>
        <button
            class="win-btn"
            title={themeTitle}
            aria-label={themeTitle}
            onclick={() => themeStore.toggle()}
        >
            <svg
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                stroke-width="1.7"
                aria-hidden="true"
            >
                {@html themeStore.theme === "light" ? ICON_MOON : ICON_SUN}
            </svg>
        </button>
    </div>
</header>
