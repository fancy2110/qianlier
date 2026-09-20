<script lang="ts">
    import type { TrafficRecord } from "$lib/types/traffic";
    import { i18n } from "$lib/i18n/index.svelte";
    import { designAppShort, designAppSub } from "$lib/fixtures/design/records";
    import { sessionMarks } from "$lib/stores/sessionMarks.svelte";

    let {
        record,
        selected = false,
        collapsed = false,
        onclick,
        ontoggle,
        onfav,
        oncontextmenu,
        ondblclick,
    }: {
        record: TrafficRecord;
        selected?: boolean;
        collapsed?: boolean;
        onclick?: (e: MouseEvent) => void;
        ontoggle?: (e: MouseEvent) => void;
        onfav?: (id: string) => void;
        oncontextmenu?: (e: MouseEvent) => void;
        ondblclick?: (e: MouseEvent) => void;
    } = $props();

    const method = $derived(record.method || "");
    const host = $derived(record.host || "");
    const path = $derived(record.path || "");
    const sc = $derived(record.statusCode ?? 0);
    const isReplay = $derived(!!record.replay);
    const isTunnel = $derived(
        record.sourceType === "tunnel" || !!record.deviceId,
    );
    const isGql = $derived(!!record.graphqlOperation);
    const replyCount = $derived(record.replies?.length ?? 0);
    const statusClass = $derived(sc >= 100 ? `sc-${Math.floor(sc / 100)}` : "sc-0");
    const appTag = $derived(
        record.appLabel ?? designAppShort(record.appId, i18n.lang),
    );
    const appTagTitle = $derived(
        record.appId
            ? (designAppSub(record.appId) ?? record.appId)
            : undefined,
    );
    const isWs = $derived(record.method === "WS");
    const fav = $derived(sessionMarks.isFav(record.id));
    // Show at most three user tags in the meta row; "+n" covers the rest.
    const visibleTags = $derived(sessionMarks.tagsOf(record.id).slice(0, 3));
    const hiddenTagCount = $derived(
        Math.max(0, sessionMarks.tagsOf(record.id).length - 3),
    );

    function formatSize(size: number | undefined): string {
        if (size == null) return "—";
        if (size < 1024) return `${size} B`;
        if (size < 1048576) return `${(size / 1024).toFixed(1)} KB`;
        return `${(size / 1048576).toFixed(2)} MB`;
    }

    function signedDelta(ms: number): string {
        return `${ms > 0 ? "+" : ""}${Math.round(ms)} ms`;
    }

    function starKeydown(e: KeyboardEvent) {
        if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            e.stopPropagation();
            onfav?.(record.id);
        }
    }
</script>

<button
    class="srow"
    class:replay-child={isReplay}
    class:selected
    onclick={(e) => onclick?.(e)}
    oncontextmenu={(e) => {
        e.preventDefault();
        oncontextmenu?.(e);
    }}
    ondblclick={(e) => ondblclick?.(e)}
    title={`${host}${path}`}
>
    {#if !isReplay}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <span
            class="fav-star"
            class:on={fav}
            role="button"
            tabindex="0"
            aria-pressed={fav}
            title={fav ? i18n.t("wb.unfav") : i18n.t("wb.fav")}
            aria-label={fav ? i18n.t("wb.unfav") : i18n.t("wb.fav")}
            onclick={(e) => {
                e.stopPropagation();
                onfav?.(record.id);
            }}
            onkeydown={starKeydown}
        >
            <svg viewBox="0 0 24 24" fill={fav ? "currentColor" : "none"} stroke="currentColor" stroke-width="1.7">
                <path d="M12 3.2l2.6 5.3 5.9.9-4.3 4.1 1 5.8L12 16.5l-5.2 2.8 1-5.8-4.3-4.1 5.9-.9z" />
            </svg>
        </span>
    {/if}

    {#if isReplay}
        <span class="mtd">↻</span>
        <span class="srow-main">
            <span class="srow-path">
                <span class="rp-seq">#{record.replay?.seq}</span>
                <span class="ptext">
                    {i18n.t("wb.replayN", { n: record.replay?.seq ?? 0 })} · {record.statusText ?? ""}
                </span>
            </span>
            <span class="srow-meta">
                <span class="rp-delta" title={i18n.t("wb.deltaMs")}>
                    Δ {signedDelta(record.replay?.deltaMs ?? 0)}
                </span>
                <span>{formatSize(record.responseSize)}</span>
                <span>{record.time ?? ""}</span>
                {#if appTag}<span class="srow-app" title={appTagTitle}>{appTag}</span>{/if}
            </span>
        </span>
        <span class="srow-status {statusClass}">{sc > 0 ? sc : "—"}</span>
    {:else}
        <span class="mtd {method}">{method || "•"}</span>
        <span class="srow-main">
            <span class="srow-path">
                {#if replyCount > 0}
                    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
                    <span
                        class="thread-toggle"
                        class:open={!collapsed}
                        role="button"
                        tabindex="0"
                        title={i18n.t("wb.threadToggle")}
                        onclick={(e) => {
                            e.stopPropagation();
                            ontoggle?.(e);
                        }}
                    >
                        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4">
                            <path d="m9 6 6 6-6 6" />
                        </svg>
                    </span>
                {/if}
                <span class="ptext">{path || host}{#if isWs}  · WebSocket{/if}</span>
                {#if replyCount > 0}
                    <span class="replay-count" title={i18n.t("wb.replayCount")}>
                        ↻ {replyCount}
                    </span>
                {/if}
            </span>
            <span class="srow-meta">
                <span class="srow-host">https://{host}</span>
                <span>{formatSize(record.responseSize)}</span>
                <span>{record.time ?? ""}</span>
                {#if appTag}<span class="srow-app" title={appTagTitle}>{appTag}</span>{/if}
                {#if visibleTags.length > 0}
                    <span class="srow-tags">
                        {#each visibleTags as tg (tg)}
                            <span class="srow-tag" title={`#${tg}`}>#{tg}</span>
                        {/each}
                        {#if hiddenTagCount > 0}<span class="srow-tagmore">+{hiddenTagCount}</span>{/if}
                    </span>
                {/if}
                {#if isTunnel || isGql}
                    <span class="srow-badges">
                        {#if isTunnel}
                            <span class="mini-badge tunnel">{i18n.t("wb.tunnel")}</span>
                        {/if}
                        {#if isGql}
                            <span class="mini-badge gql">GraphQL</span>
                        {/if}
                    </span>
                {/if}
            </span>
        </span>
        <span class="srow-status {statusClass}">{sc > 0 ? sc : "WS"}</span>
    {/if}
</button>
