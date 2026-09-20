<script lang="ts">
    import { detailStore } from "$lib/stores/detailStore.svelte";
    import { sessionMarks } from "$lib/stores/sessionMarks.svelte";
    import { i18n } from "$lib/i18n/index.svelte";
    import type { ProxyTrafficDetail } from "$lib/types/traffic";

    const record = $derived(detailStore.record);
    const detail = $derived(detailStore.detail as ProxyTrafficDetail | null);
    const request = $derived(detail?.request ?? null);
    const response = $derived(detail?.response ?? null);
    const timing = $derived(detail?.timing ?? null);
    const metadata = $derived(detail?.metadata ?? null);
    const isWs = $derived(
        !!record?.ws_frame || (record?.ws_frames?.length ?? 0) > 0,
    );

    function formatSize(size: number | null | undefined): string {
        if (size == null) return "—";
        if (size < 1024) return `${size} B`;
        if (size < 1048576) return `${(size / 1024).toFixed(1)} KB`;
        return `${(size / 1048576).toFixed(2)} MB`;
    }

    const fullUrl = $derived(
        request
            ? `${request.scheme ?? "https"}://${request.host ?? ""}${record?.path ?? request.path}`
            : "—",
    );
    const methodClass = $derived((record?.method ?? "get").toUpperCase());
    const statusCell = $derived(
        isWs
            ? i18n.t("wb.wsOpen")
            : response
              ? `${response.status_code} ${response.status_text}`
              : "—",
    );
    const durationCell = $derived(
        record?.durationMs ? `${record.durationMs} ms` : i18n.t("wb.longDash"),
    );
    const alpn = $derived(
        metadata?.alpn ??
            (metadata?.http_version === "HTTP/2" ? "h2" : "http/1.1"),
    );
    const userTags = $derived(
        record ? sessionMarks.tagsOf(record.id) : [],
    );
    const systemTags = $derived.by(() => {
        if (metadata?.tags.length) return metadata.tags;
        if (!record) return [] as string[];
        if (isWs) {
            return record.sourceType === "tunnel"
                ? ["websocket", "tunnel"]
                : ["websocket"];
        }
        return [
            record.tlsEnabled ? "https" : "http",
            ...(record.graphqlOperation ? ["graphql"] : []),
        ];
    });
    const sourceLabel = $derived(
        record?.sourceType === "tunnel"
            ? `${i18n.t("src.device")}${record.deviceName ?? record.deviceId ?? ""}`
            : i18n.t("src.local"),
    );
</script>

{#if record && detail && request && metadata}
    <div class="dsec">
        <h3>General</h3>
        <div class="kv">
            <div class="kv-row">
                <span class="k">Request URL</span>
                <span class="v"><code>{fullUrl}</code></span>
            </div>
            <div class="kv-row">
                <span class="k">Method</span>
                <span class="v">
                    <span class="method-tag {methodClass}">{record.method}</span>
                </span>
            </div>
            <div class="kv-row">
                <span class="k">Status</span>
                <span class="v">{statusCell}</span>
            </div>
            <div class="kv-row">
                <span class="k">HTTP Version</span>
                <span class="v">{metadata.http_version}</span>
            </div>
            <div class="kv-row">
                <span class="k">Total Duration</span>
                <span class="v">{durationCell}</span>
            </div>
            <div class="kv-row">
                <span class="k">Response Size</span>
                <span class="v">{formatSize(record.responseSize)}</span>
            </div>
        </div>
    </div>

    <div class="dsec">
        <h3>Connection</h3>
        <div class="kv">
            <div class="kv-row">
                <span class="k">Client</span>
                <span class="v"><code>{metadata.client_addr}</code></span>
            </div>
            <div class="kv-row">
                <span class="k">Server</span>
                <span class="v"><code>{metadata.server_addr}</code></span>
            </div>
            <div class="kv-row">
                <span class="k">TLS</span>
                <span class="v">{metadata.tls_enabled ? "Enabled" : "Disabled"}</span>
            </div>
            <div class="kv-row">
                <span class="k">TLS Version</span>
                <span class="v">{metadata.tls_version ?? "—"}</span>
            </div>
            <div class="kv-row">
                <span class="k">Cipher Suite</span>
                <span class="v"><code>{metadata.cipher_suite ?? "—"}</code></span>
            </div>
            <div class="kv-row">
                <span class="k">ALPN</span>
                <span class="v">{alpn}</span>
            </div>
        </div>
    </div>

    <div class="dsec">
        <h3>Capture</h3>
        <div class="kv">
            <div class="kv-row">
                <span class="k">Request Body</span>
                <span class="v">{formatSize(request.body?.size)}</span>
            </div>
            <div class="kv-row">
                <span class="k">Response Body</span>
                <span class="v">{formatSize(record.responseSize)}</span>
            </div>
            <div class="kv-row">
                <span class="k">Source</span>
                <span class="v">{sourceLabel}</span>
            </div>
            <div class="kv-row ov-tags-row">
                <span class="k">{i18n.t("wb.tags")}</span>
                <span class="v ov-tags">
                    {#each userTags as tg (tg)}<span class="ov-tag">#{tg}</span>{/each}
                    {#if userTags.length === 0}<span class="ov-tag-none">{i18n.t("wb.tagNone")}</span>{/if}
                    {#each systemTags as tg (tg)}<span class="ov-tag-sys">{tg}</span>{/each}
                </span>
            </div>
        </div>
    </div>
{/if}
