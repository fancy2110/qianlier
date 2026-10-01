<script lang="ts">
    import type { TrafficRecord } from "$lib/types/traffic";
    import { i18n } from "$lib/i18n/index.svelte";
    import { designAppShort, designAppSub } from "$lib/fixtures/design/records";
    import { sessionMarks } from "$lib/stores/sessionMarks.svelte";
    import { sslProxying } from "$lib/stores/sslProxying.svelte";

    let {
        record,
        selected = false,
        collapsed = false,
        showHost = true,
        compact = false,
        onclick,
        ontoggle,
        onfav,
        oncontextmenu,
        ondblclick,
    }: {
        record: TrafficRecord;
        selected?: boolean;
        collapsed?: boolean;
        /** Show the host on line 1. Tree mode hides it (the group owns it). */
        showHost?: boolean;
        /** Tree child rows: collapse the two lines into one indented line. */
        compact?: boolean;
        onclick?: (e: MouseEvent) => void;
        ontoggle?: (e: MouseEvent) => void;
        onfav?: (id: string) => void;
        oncontextmenu?: (e: MouseEvent) => void;
        ondblclick?: (e: MouseEvent) => void;
    } = $props();

    const method = $derived(record.method || "");
    const host = $derived(record.host || "");
    const path = $derived(record.path || "/");
    const query = $derived(record.query || "");
    const scheme = $derived(
        record.tlsEnabled || record.method === "CONNECT"
            ? "https"
            : "http",
    );
    const sc = $derived(record.statusCode ?? 0);
    const isReplay = $derived(!!record.replay);
    const isTunnel = $derived(
        record.sourceType === "tunnel" || !!record.deviceId,
    );
    const isGql = $derived(!!record.graphqlOperation);
    const replyCount = $derived(record.replies?.length ?? 0);
    const statusClass = $derived(sc >= 100 ? `sc-${Math.floor(sc / 100)}` : "sc-0");
    // Live proxy records carry the resolved app label; preview/design
    // records fall back to the design-catalog short name.
    const appTag = $derived(
        record.appLabel ?? designAppShort(record.appId, i18n.lang),
    );
    const appTagTitle = $derived(
        record.appLabel
            ? record.appId
            : record.appId
              ? (designAppSub(record.appId) ?? record.appId)
              : undefined,
    );
    const isWs = $derived(record.method === "WS");
    // HTTPS sessions: distinguish decrypted (inspected) vs tunnelled.
    const isHttpsRow = $derived(
        Boolean(record.tlsEnabled) ||
            Boolean(record.tlsVersion) ||
            record.method === "CONNECT",
    );
    const rowDecrypted = $derived(
        isHttpsRow && sslProxying.isDecrypted(host),
    );
    const fav = $derived(sessionMarks.isFav(record.id));
    const statusLabel = $derived(sc > 0 ? String(sc) : isWs ? "WS" : "—");
    // Show at most three user tags; "+n" covers the rest.
    const visibleTags = $derived(sessionMarks.tagsOf(record.id).slice(0, 3));
    const hiddenTagCount = $derived(
        Math.max(0, sessionMarks.tagsOf(record.id).length - 3),
    );

    function formatSize(size: number | undefined): string {
        if (size == null) return "";
        if (size < 1024) return `${size} B`;
        if (size < 1048704) return `${(size / 1024).toFixed(1)} KB`;
        return `${(size / 1048576).toFixed(2)} MB`;
    }

    function signedDelta(ms: number): string {
        return `${ms > 0 ? "+" : ""}${Math.round(ms)} ms`;
    }

    function formatDuration(ms: number | undefined): string {
        if (ms == null) return "";
        if (ms < 1000) return `${Math.round(ms)}ms`;
        return `${(ms / 1000).toFixed(ms < 10000 ? 2 : 1)}s`;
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
    class:row-list={!compact}
    class:selected
    onclick={(e) => onclick?.(e)}
    oncontextmenu={(e) => {
        e.preventDefault();
        oncontextmenu?.(e);
    }}
    ondblclick={(e) => ondblclick?.(e)}
    title={`${host}${path}${query ? `?${query}` : ""}`}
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

    {#if compact}
        <!-- Tree child: path leads; method + status collapse at the tail
             and expand only when the row is hovered or keyboard-focused. -->
        <span class="row-compact">
            {#if isReplay}<span class="rp-seq">#{record.replay?.seq}</span>{/if}
            {#if isHttpsRow}
                <span
                    class="ssl-lock"
                    class:on={rowDecrypted}
                    title={rowDecrypted ? i18n.t("wb.sslDecrypted") : i18n.t("wb.sslTunnelled")}
                >
                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><rect x="5" y="11" width="14" height="9" rx="2" /><path d="M8 11V8a4 4 0 0 1 8 0v3" /></svg>
                </span>
            {/if}
            <span class="r-path">{path}</span>{#if query}<span class="r-query">?{query}</span>{/if}
            {#if isWs}<span class="mini-badge gql">WS</span>{/if}
            {#if isTunnel}<span class="mini-badge tunnel">{i18n.t("wb.tunnel")}</span>{/if}
            {#if isGql}<span class="mini-badge gql">GraphQL</span>{/if}
            {#if replyCount > 0}<span class="r-dim replay-count" title={i18n.t("wb.replayCount")}>↻ {replyCount}</span>{/if}
            {#if visibleTags.length > 0}
                <span class="r-tags">
                    {#each visibleTags as tg (tg)}<span class="r-tag" title={`#${tg}`}>#{tg}</span>{/each}
                    {#if hiddenTagCount > 0}<span class="r-dim">+{hiddenTagCount}</span>{/if}
                </span>
            {/if}
            <span class="compact-tail" aria-hidden="true">
                <span class="mtd {method}">{method || "•"}</span>
                <span class="srow-status {statusClass}">{statusLabel}</span>
            </span>
        </span>
    {:else}
        <!-- List mode: two lines. Line 1 is the pure URL; line 2 carries
             the tunnel badge, method/status and all other metadata. -->
        <span class="li-line1">
            {#if replyCount > 0}
                <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
                <span
                    class="li-thread"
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

            {#if isReplay}<span class="rp-seq">#{record.replay?.seq}</span>{/if}
            <span class="li-url">
                {#if showHost && host}
                    <span class="li-scheme">{scheme}://</span><span class="li-host">{host}</span>
                {/if}
                <span class="li-loc">{path}{#if query}<span class="li-query">?{query}</span>{/if}</span>
            </span>
        </span>

        <span class="li-line2">
            <span class="li-meta-left">
                {#if isWs}<span class="li-mini violet">WS</span>{/if}
                {#if isTunnel}<span class="li-mini info">{i18n.t("wb.tunnel")}</span>{/if}
                {#if isGql}<span class="li-mini violet">GraphQL</span>{/if}
                <span class="li-method {method}">{method || "•"}</span>
                <span class="li-status {statusClass}">{statusLabel}</span>
                {#if replyCount > 0}<span class="li-replay" title={i18n.t("wb.replayCount")}>↻{replyCount}</span>{/if}
                {#if visibleTags.length > 0}
                    <span class="li-tags">
                        {#each visibleTags as tg (tg)}<span class="r-tag" title={`#${tg}`}>#{tg}</span>{/each}
                        {#if hiddenTagCount > 0}<span class="li-more">+{hiddenTagCount}</span>{/if}
                    </span>
                {/if}
            </span>
            <span class="li-meta-right">
                {#if appTag}<span class="li-hb-app" title={appTagTitle}>{appTag}</span>{/if}
                {#if formatSize(record.responseSize)}<span>{formatSize(record.responseSize)}</span>{/if}
                {#if formatDuration(record.durationMs)}<span>{formatDuration(record.durationMs)}</span>{/if}
                {#if record.time}<span>{record.time}</span>{/if}
            </span>
        </span>
    {/if}
</button>
