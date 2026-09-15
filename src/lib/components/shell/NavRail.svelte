<script lang="ts">
    import { router, type Route } from "$lib/stores/router.svelte";
    import { i18n } from "$lib/i18n/index.svelte";

    interface NavItem {
        id: Route;
        icon: string;
        dot?: boolean;
    }

    const NAV: NavItem[] = [
        { id: "proxy", icon: '<path d="M3 12h18M3 6h18M3 18h12"/>' },
        {
            id: "capture",
            icon: '<rect x="3" y="4" width="18" height="14" rx="2"/><path d="M8 21h8M12 18v3"/><circle cx="8.5" cy="11" r="1.6"/><path d="M12 9.4h3.5M12 12.6h3.5"/>',
        },
        {
            id: "breakpoints",
            icon: '<circle cx="12" cy="7" r="4.2"/><path d="M12 11.2V21M8.5 16.5 12 20l3.5-3.5"/>',
            dot: true,
        },
        {
            id: "rewrite",
            icon: '<path d="M4 7h13M4 12h9M4 17h13"/><path d="M18 4l3 3-3 3M16 14l-3 3 3 3"/>',
        },
        {
            id: "scripts",
            icon: '<path d="M8 9 4 12l4 3M16 9l4 3-4 3M13.5 6l-3 12"/>',
        },
        {
            id: "devices",
            icon: '<rect x="7" y="2.5" width="10" height="19" rx="2.2"/><path d="M11 18.5h2"/>',
        },
    ];

    const NAV_BOTTOM: NavItem[] = [
        {
            id: "settings",
            icon: '<path d="M4 7h10M18 7h2M4 12h2M10 12h10M4 17h12M20 17h0"/><circle cx="16" cy="7" r="2.2"/><circle cx="8" cy="12" r="2.2"/><circle cx="18" cy="17" r="2.2"/>',
        },
    ];

    function go(item: NavItem): void {
        router.goto(item.id);
    }
</script>

<nav class="rail" aria-label={i18n.t("app.name")}>
    {#each NAV as item (item.id)}
        <button
            class="rail-item"
            class:active={router.route === item.id}
            title={i18n.t("nav." + item.id)}
            aria-label={i18n.t("nav." + item.id)}
            aria-current={router.route === item.id ? "page" : undefined}
            onclick={() => go(item)}
        >
            {#if item.dot}<span class="badge-dot" aria-hidden="true"></span>{/if}
            <svg
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                stroke-width="1.7"
                aria-hidden="true"
            >
                {@html item.icon}
            </svg>
        </button>
    {/each}

    <span class="rail-spacer" aria-hidden="true"></span>

    {#each NAV_BOTTOM as item (item.id)}
        <button
            class="rail-item"
            class:active={router.route === item.id}
            title={i18n.t("nav." + item.id)}
            aria-label={i18n.t("nav." + item.id)}
            aria-current={router.route === item.id ? "page" : undefined}
            onclick={() => go(item)}
        >
            <svg
                viewBox="0 0 24 24"
                fill="none"
                stroke="currentColor"
                stroke-width="1.7"
                aria-hidden="true"
            >
                {@html item.icon}
            </svg>
        </button>
    {/each}
</nav>
