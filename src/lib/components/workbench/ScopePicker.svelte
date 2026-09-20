<script lang="ts">
    import { onDestroy } from "svelte";
    import { i18n } from "$lib/i18n/index.svelte";
    import { toast } from "$lib/stores/toast.svelte";
    import { captureScope, type ScopeApp } from "$lib/stores/captureScope.svelte";

    let open = $state(false);
    let buttonEl = $state<HTMLButtonElement | null>(null);
    let popEl = $state<HTMLDivElement | null>(null);
    let popStyle = $state("");
    let saveRowOpen = $state(false);
    let saveName = $state("");

    const appCount = $derived(captureScope.apps.size);
    const label = $derived(
        appCount === 0
            ? i18n.t("scope.all")
            : i18n.t("scope.multi", { n: appCount }),
    );
    const localApps = $derived(
        captureScope.catalogApps.filter((a) => a.group === "local"),
    );
    const tunnelApps = $derived(
        captureScope.catalogApps.filter((a) => a.group === "tunnel"),
    );
    const canSave = $derived(
        appCount > 0 && !captureScope.filters.some((f) => captureScope.filterActive(f)),
    );

    function shortLabel(short: ScopeApp["short"]): string {
        return typeof short === "string"
            ? short
            : (short[i18n.lang === "en" ? "en" : "zh-CN"] ?? short.en);
    }

    function filterName(name: { "zh-CN": string; en: string }): string {
        return name[i18n.lang === "en" ? "en" : "zh-CN"] ?? name.en;
    }

    function toggle() {
        open = !open;
        saveRowOpen = false;
        if (open) requestAnimationFrame(place);
    }

    function place() {
        if (!buttonEl || !popEl) return;
        const rect = buttonEl.getBoundingClientRect();
        const width = 300;
        const left = Math.max(10, Math.min(rect.left, window.innerWidth - width - 10));
        const top = Math.min(rect.bottom + 6, window.innerHeight - popEl.offsetHeight - 10);
        popStyle = `left:${left}px;top:${top}px;width:${width}px`;
    }

    function onDocClick(event: MouseEvent) {
        if (!open) return;
        if (popEl?.contains(event.target as Node) || buttonEl?.contains(event.target as Node)) return;
        open = false;
    }
    function onKey(event: KeyboardEvent) {
        if (event.key === "Escape") open = false;
        if (event.key === "Enter" && saveRowOpen && document.activeElement?.classList.contains("sp-save-input")) {
            commitSave();
        }
    }

    $effect(() => {
        if (open) {
            document.addEventListener("click", onDocClick, true);
            document.addEventListener("keydown", onKey);
            window.addEventListener("resize", place);
            return () => {
                document.removeEventListener("click", onDocClick, true);
                document.removeEventListener("keydown", onKey);
                window.removeEventListener("resize", place);
            };
        }
    });
    onDestroy(() => (open = false));

    function pickApp(id: string) {
        captureScope.toggleApp(id);
        requestAnimationFrame(place);
    }

    function applySaved(id: string) {
        const filter = captureScope.filters.find((f) => f.id === id);
        if (filter && !captureScope.filterActive(filter)) {
            captureScope.applyFilter(filter);
            toast(i18n.t("scope.applyToast", { name: filterName(filter.name) }));
        }
        requestAnimationFrame(place);
    }

    function deleteSaved(event: MouseEvent, id: string) {
        event.stopPropagation();
        const filter = captureScope.filters.find((f) => f.id === id);
        captureScope.deleteFilter(id);
        if (filter) toast(i18n.t("scope.deletedToast", { name: filterName(filter.name) }));
        requestAnimationFrame(place);
    }

    function commitSave() {
        const name = saveName.trim() || i18n.t("scope.unnamed");
        captureScope.saveCurrentFilter(name);
        toast(i18n.t("scope.savedToast", { name }));
        saveName = "";
        saveRowOpen = false;
        requestAnimationFrame(place);
    }
</script>

<button
    bind:this={buttonEl}
    type="button"
    class="scope-btn"
    aria-haspopup="true"
    aria-expanded={open}
    title={i18n.t("scope.title")}
    onclick={toggle}
>
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
        <circle cx="12" cy="12" r="8.5" />
        <circle cx="12" cy="12" r="4.2" />
        <path d="M12 3.5v2.6M12 17.9v2.6M3.5 12h2.6M17.9 12h2.6" />
    </svg>
    <span>{i18n.t("scope.label")}</span>
    <b>{label}</b>
    <svg class="caret" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
        <path d="m6 9 6 6 6-6" />
    </svg>
</button>

{#if open}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions, a11y_click_events_have_key_events -->
    <div bind:this={popEl} class="scope-pop" role="dialog" tabindex="-1" aria-label={i18n.t("scope.title")} style={popStyle} onclick={(e) => e.stopPropagation()}>
        <div class="sp-title">
            <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.7">
                <circle cx="12" cy="12" r="8.5" />
                <circle cx="12" cy="12" r="4.2" />
            </svg>
            {i18n.t("scope.title")}
            <span class="count-pill">{appCount}</span>
            <button
                type="button"
                class="hbtn"
                title={i18n.t("scope.clear")}
                aria-label={i18n.t("scope.clear")}
                style="margin-left:2px;opacity:{appCount ? 1 : 0.4};pointer-events:{appCount ? 'auto' : 'none'}"
                onclick={() => captureScope.clearApps()}
            >
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.9">
                    <path d="M4 7h16M9 7V5h6v2M7 7l1 13h8l1-13" />
                </svg>
            </button>
        </div>

        <div class="sp-saved">
            <div class="sp-saved-head">
                <span class="sp-saved-label">{i18n.t("scope.saved")}</span>
                <button
                    type="button"
                    class="sp-save-toggle"
                    disabled={!canSave}
                    title={i18n.t("scope.saveCurrent")}
                    onclick={() => (saveRowOpen = true)}
                >
                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                        <path d="M12 5v14M5 12h14" />
                    </svg>
                </button>
            </div>
            {#if saveRowOpen}
                <div class="sp-save-row">
                    <input
                        class="sp-save-input"
                        type="text"
                        maxlength="24"
                        placeholder={i18n.t("scope.savePh")}
                        aria-label={i18n.t("scope.savePh")}
                        bind:value={saveName}
                    />
                    <button type="button" class="hbtn sp-save-ok" title={i18n.t("scope.saveBtn")} aria-label={i18n.t("scope.saveBtn")} onclick={commitSave}>
                        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2">
                            <path d="M5 12.5 10 17l9-10" />
                        </svg>
                    </button>
                </div>
            {/if}
            {#if captureScope.filters.length}
                <div class="sp-chips">
                    {#each captureScope.filters as filter (filter.id)}
                        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
                        <div
                            class="sp-chip"
                            class:active={captureScope.filterActive(filter)}
                            role="button"
                            tabindex="0"
                            title={`${filterName(filter.name)} · ${filter.apps.length}`}
                            onclick={() => applySaved(filter.id)}
                        >
                            {#if captureScope.filterActive(filter)}
                                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4">
                                    <path d="M5 12.5 10 17l9-10" />
                                </svg>
                            {/if}
                            <span class="spc-name">{filterName(filter.name)}</span>
                            <span class="spc-count">{filter.apps.length}</span>
                            <button
                                type="button"
                                class="spc-del"
                                title={i18n.t("scope.delete")}
                                aria-label={i18n.t("scope.delete")}
                                onclick={(e) => deleteSaved(e, filter.id)}
                            >
                                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                                    <path d="M6 6l12 12M18 6 6 18" />
                                </svg>
                            </button>
                        </div>
                    {/each}
                </div>
            {:else}
                <div class="sp-saved-empty">{i18n.t("scope.savedEmpty")}</div>
            {/if}
        </div>

        <div class="scope-list">
            <button
                type="button"
                class="sp-group-toggle"
                aria-pressed={captureScope.groupSelected("local") === "all"}
                onclick={() => captureScope.toggleGroup("local")}
            >
                <span class="sp-gcb" class:some={captureScope.groupSelected("local") === "some"}>
                    {#if captureScope.groupSelected("local") !== "none"}
                        <svg viewBox="0 0 16 16" fill="currentColor">
                            {#if captureScope.groupSelected("local") === "all"}
                                <path d="M4.5 8 3.2 9.3 7 13.1 13.4 6.7 12.1 5.4 7 10.5z" />
                            {:else}
                                <path d="M3.5 8h9v1.6h-9z" />
                            {/if}
                        </svg>
                    {/if}
                </span>
                {i18n.t("scope.local")}
                <span class="sp-gcount">{localApps.filter((a) => captureScope.hasApp(a.id)).length}/{localApps.length}</span>
            </button>
            {#each localApps as app (app.id)}
                {@render appRow(app)}
            {/each}

            <button
                type="button"
                class="sp-group-toggle second"
                aria-pressed={captureScope.groupSelected("tunnel") === "all"}
                onclick={() => captureScope.toggleGroup("tunnel")}
            >
                <span class="sp-gcb" class:some={captureScope.groupSelected("tunnel") === "some"}>
                    {#if captureScope.groupSelected("tunnel") !== "none"}
                        <svg viewBox="0 0 16 16" fill="currentColor">
                            {#if captureScope.groupSelected("tunnel") === "all"}
                                <path d="M4.5 8 3.2 9.3 7 13.1 13.4 6.7 12.1 5.4 7 10.5z" />
                            {:else}
                                <path d="M3.5 8h9v1.6h-9z" />
                            {/if}
                        </svg>
                    {/if}
                </span>
                {i18n.t("scope.tunnel")}
                <span class="sp-gcount">{tunnelApps.filter((a) => captureScope.hasApp(a.id)).length}/{tunnelApps.length}</span>
            </button>
            {#if tunnelApps.length}
                {#each tunnelApps as app (app.id)}
                    {@render appRow(app)}
                {/each}
            {:else}
                <div class="sp-empty">{i18n.t("scope.emptyTunnel")}</div>
            {/if}
        </div>
        <div class="sp-hint">{i18n.t("scope.hint")}</div>
    </div>
{/if}

{#snippet appRow(app: ScopeApp)}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions, a11y_click_events_have_key_events -->
    <label class="sp-app" class:checked={captureScope.hasApp(app.id)}>
        <span class="sp-ico">{app.icon}</span>
        <span class="sp-meta">
            <span class="sp-name">{app.name}</span>
            <span class="sp-id">{app.sub}</span>
        </span>
        <input type="checkbox" checked={captureScope.hasApp(app.id)} aria-label={app.name} onchange={() => pickApp(app.id)} />
    </label>
{/snippet}
