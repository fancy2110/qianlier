<script lang="ts">
    import { onDestroy } from "svelte";
    import { trafficStore } from "$lib/stores/trafficStore";
    import { loadTrafficDetail } from "$lib/services/trafficDetail";
    import type { TrafficDetail, ProxyTrafficDetail } from "$lib/types/traffic";
    import { bodyRecordText, prettyBody } from "$lib/utils/bodyContent";

    let diffIds = $state(trafficStore.getState().diffIds);
    let records = $state(trafficStore.getState().records);

    const unsubscribe = trafficStore.subscribe((s) => {
        diffIds = s.diffIds;
        records = s.records;
    });
    onDestroy(unsubscribe);

    let detailA = $state<TrafficDetail | null>(null);
    let detailB = $state<TrafficDetail | null>(null);
    let loading = $state(false);
    let error = $state("");

    let activeTab = $state<"request" | "response">("request");

    $effect(() => {
        const ids = diffIds;
        if (!ids) {
            detailA = null;
            detailB = null;
            loading = false;
            return;
        }
        loading = true;
        error = "";
        Promise.all([loadTrafficDetail(ids[0]), loadTrafficDetail(ids[1])])
            .then(([a, b]) => {
                detailA = a;
                detailB = b;
                loading = false;
            })
            .catch((e) => {
                error = String(e);
                loading = false;
            });
    });

    let proxyA = $derived(detailA as ProxyTrafficDetail | null);
    let proxyB = $derived(detailB as ProxyTrafficDetail | null);

    let labelA = $derived(() => {
        const id = diffIds?.[0];
        const r = records.find((x) => x.id === id);
        return r ? `${r.method} ${r.path}` : (id ?? "A");
    });
    let labelB = $derived(() => {
        const id = diffIds?.[1];
        const r = records.find((x) => x.id === id);
        return r ? `${r.method} ${r.path}` : (id ?? "B");
    });

    // ── Diff algorithm ──
    interface DiffLine {
        kind: "same" | "add" | "del";
        text: string;
    }

    function lineDiff(textA: string, textB: string): DiffLine[] {
        const linesA = textA.split("\n");
        const linesB = textB.split("\n");
        const m = linesA.length;
        const n = linesB.length;
        const dp: number[][] = Array.from({ length: m + 1 }, () =>
            new Array(n + 1).fill(0),
        );
        for (let i = 1; i <= m; i++) {
            for (let j = 1; j <= n; j++) {
                if (linesA[i - 1] === linesB[j - 1]) {
                    dp[i][j] = dp[i - 1][j - 1] + 1;
                } else {
                    dp[i][j] = Math.max(dp[i - 1][j], dp[i][j - 1]);
                }
            }
        }
        const rev: DiffLine[] = [];
        let i = m,
            j = n;
        while (i > 0 || j > 0) {
            if (i > 0 && j > 0 && linesA[i - 1] === linesB[j - 1]) {
                rev.push({ kind: "same", text: linesA[i - 1] });
                i--;
                j--;
            } else if (j > 0 && (i === 0 || dp[i][j - 1] >= dp[i - 1][j])) {
                rev.push({ kind: "add", text: linesB[j - 1] });
                j--;
            } else {
                rev.push({ kind: "del", text: linesA[i - 1] });
                i--;
            }
        }
        const result: DiffLine[] = [];
        for (let k = rev.length - 1; k >= 0; k--) result.push(rev[k]);
        return result;
    }

    function objectDiff(
        a: Record<string, string[]>,
        b: Record<string, string[]>,
    ): DiffLine[] {
        const keys = new Set([...Object.keys(a), ...Object.keys(b)]);
        const sorted = Array.from(keys).sort((x, y) =>
            x.toLowerCase().localeCompare(y.toLowerCase()),
        );
        const lines: string[] = [];
        for (const k of sorted) {
            const va = a[k]?.join("\n");
            const vb = b[k]?.join("\n");
            if (va !== undefined && vb !== undefined) {
                if (va === vb) {
                    lines.push(`${k}: ${va}`);
                } else {
                    lines.push(`-${k}: ${va}`);
                    lines.push(`+${k}: ${vb}`);
                }
            } else if (va !== undefined) {
                lines.push(`-${k}: ${va}`);
            } else {
                lines.push(`+${k}: ${vb}`);
            }
        }
        return lines.map((l) => {
            if (l.startsWith("+"))
                return { kind: "add" as const, text: l.slice(1) };
            if (l.startsWith("-"))
                return { kind: "del" as const, text: l.slice(1) };
            return { kind: "same" as const, text: l };
        });
    }

    let reqHdrDiff = $derived(() =>
        proxyA && proxyB
            ? objectDiff(proxyA.request.headers, proxyB.request.headers)
            : [],
    );
    let reqBodyDiff = $derived(() => {
        if (!proxyA || !proxyB) return [];
        const bodyA = proxyA.request.body
            ? prettyBody(proxyA.request.body.content)
            : "";
        const bodyB = proxyB.request.body
            ? prettyBody(proxyB.request.body.content)
            : "";
        return lineDiff(bodyA, bodyB);
    });
    let hasReqBody = $derived(
        () =>
            !!(
                bodyRecordText(proxyA?.request.body) ||
                bodyRecordText(proxyB?.request.body)
            ),
    );
    let resHdrDiff = $derived(() =>
        proxyA && proxyB
            ? objectDiff(
                  proxyA.response?.headers ?? {},
                  proxyB.response?.headers ?? {},
              )
            : [],
    );
    let resBodyDiff = $derived(() => {
        if (!proxyA || !proxyB) return [];
        const bodyA = proxyA.response?.body
            ? prettyBody(proxyA.response.body.content)
            : "";
        const bodyB = proxyB.response?.body
            ? prettyBody(proxyB.response.body.content)
            : "";
        return lineDiff(bodyA, bodyB);
    });
    let hasResBody = $derived(
        () =>
            !!(
                bodyRecordText(proxyA?.response?.body) ||
                bodyRecordText(proxyB?.response?.body)
            ),
    );

    function prefixIcon(kind: string): string {
        if (kind === "add") return "+";
        if (kind === "del") return "−";
        return " ";
    }
</script>

{#if error}
    <div class="empty text-red">Diff Error: {error}</div>
{:else if loading}
    <div class="empty">Loading diff details…</div>
{:else if proxyA && proxyB}
    <div class="diff-panel">
        <div class="diff-tabs">
            <button
                class="diff-tab"
                class:active={activeTab === "request"}
                onclick={() => (activeTab = "request")}>Request Diff</button
            >
            <button
                class="diff-tab"
                class:active={activeTab === "response"}
                onclick={() => (activeTab = "response")}>Response Diff</button
            >
        </div>
        <div class="diff-headers">
            <span class="diff-label-a">{labelA()}</span>
            <span class="diff-label-b">{labelB()}</span>
        </div>
        <div class="diff-body">
            {#if activeTab === "request"}
                {@const reqA = proxyA.request}
                {@const reqB = proxyB.request}
                <section class="card diff-section">
                    <h3 class="card-title">Overview</h3>
                    <div class="kv-row">
                        <span class="kv-key">Method</span
                        >{#if reqA.method === reqB.method}<span class="kv-val"
                                >{reqA.method}</span
                            >{:else}<span class="kv-val"
                                ><span class="diff-del">{reqA.method}</span> →
                                <span class="diff-add">{reqB.method}</span
                                ></span
                            >{/if}
                    </div>
                    <div class="kv-row">
                        <span class="kv-key">URL</span
                        >{#if reqA.uri === reqB.uri}<span class="kv-val mono"
                                >{reqA.uri}</span
                            >{:else}<span class="kv-val mono"
                                ><span class="diff-del">{reqA.uri}</span> →
                                <span class="diff-add">{reqB.uri}</span></span
                            >{/if}
                    </div>
                </section>
                <section class="card diff-section">
                    <h3 class="card-title">Headers</h3>
                    {#if reqHdrDiff().length === 0}
                        <div class="empty text-sm">No headers</div>
                    {:else}
                        <div class="diff-lines">
                            {#each reqHdrDiff() as line (line.text + line.kind)}
                                <div
                                    class="diff-line"
                                    class:diff-add={line.kind === "add"}
                                    class:diff-del={line.kind === "del"}
                                >
                                    <span class="diff-prefix"
                                        >{prefixIcon(line.kind)}</span
                                    ><span class="diff-text">{line.text}</span>
                                </div>
                            {/each}
                        </div>
                    {/if}
                </section>
                <section class="card diff-section">
                    <h3 class="card-title">Body</h3>
                    {#if !hasReqBody()}
                        <div class="empty text-sm">
                            No request body in either record
                        </div>
                    {:else}
                        <div class="diff-lines diff-body-scroll">
                            {#each reqBodyDiff() as line (line.text + line.kind)}
                                <div
                                    class="diff-line"
                                    class:diff-add={line.kind === "add"}
                                    class:diff-del={line.kind === "del"}
                                >
                                    <span class="diff-prefix"
                                        >{prefixIcon(line.kind)}</span
                                    ><span class="diff-text"
                                        ><code>{line.text || " "}</code></span
                                    >
                                </div>
                            {/each}
                        </div>
                    {/if}
                </section>
            {:else}
                {@const resA = proxyA.response}
                {@const resB = proxyB.response}
                <section class="card diff-section">
                    <h3 class="card-title">Status</h3>
                    <div class="kv-row">
                        <span class="kv-key">Status Code</span>
                        {#if resA && resB}{#if resA.status_code === resB.status_code}<span
                                    class="kv-val"
                                    >{resA.status_code} {resA.status_text}</span
                                >{:else}<span class="kv-val"
                                    ><span class="diff-del"
                                        >{resA.status_code}</span
                                    >
                                    →
                                    <span class="diff-add"
                                        >{resB.status_code}
                                        {resB.status_text}</span
                                    ></span
                                >{/if}{:else if resA}<span class="kv-val"
                                ><span class="diff-del">{resA.status_code}</span
                                >
                                →
                                <span class="diff-del">(no response)</span
                                ></span
                            >{:else if resB}<span class="kv-val"
                                ><span class="diff-del">(no response)</span> →
                                <span class="diff-add"
                                    >{resB.status_code} {resB.status_text}</span
                                ></span
                            >{:else}<span class="kv-val text-dim"
                                >No response in either</span
                            >{/if}
                    </div>
                </section>
                <section class="card diff-section">
                    <h3 class="card-title">Headers</h3>
                    {#if resHdrDiff().length === 0}
                        <div class="empty text-sm">No headers</div>
                    {:else}
                        <div class="diff-lines">
                            {#each resHdrDiff() as line (line.text + line.kind)}
                                <div
                                    class="diff-line"
                                    class:diff-add={line.kind === "add"}
                                    class:diff-del={line.kind === "del"}
                                >
                                    <span class="diff-prefix"
                                        >{prefixIcon(line.kind)}</span
                                    ><span class="diff-text">{line.text}</span>
                                </div>
                            {/each}
                        </div>
                    {/if}
                </section>
                <section class="card diff-section">
                    <h3 class="card-title">Body</h3>
                    {#if !hasResBody()}
                        <div class="empty text-sm">
                            No response body in either record
                        </div>
                    {:else}
                        <div class="diff-lines diff-body-scroll">
                            {#each resBodyDiff() as line (line.text + line.kind)}
                                <div
                                    class="diff-line"
                                    class:diff-add={line.kind === "add"}
                                    class:diff-del={line.kind === "del"}
                                >
                                    <span class="diff-prefix"
                                        >{prefixIcon(line.kind)}</span
                                    ><span class="diff-text"
                                        ><code>{line.text || " "}</code></span
                                    >
                                </div>
                            {/each}
                        </div>
                    {/if}
                </section>
            {/if}
        </div>
    </div>
{/if}

<style>
    .diff-panel {
        display: flex;
        flex-direction: column;
        height: 100%;
        min-height: 0;
    }
    .diff-tabs {
        display: flex;
        gap: 2px;
        padding: 0 6px;
        background: var(--panel);
        border-bottom: 1px solid var(--border);
    }
    .diff-tab {
        height: 32px;
        display: inline-flex;
        align-items: center;
        border: 0;
        border-bottom: 2px solid transparent;
        padding: 0 14px;
        background: transparent;
        color: var(--text-muted);
        cursor: pointer;
        white-space: nowrap;
        font-size: 12px;
    }
    .diff-tab:hover {
        color: var(--text);
    }
    .diff-tab.active {
        color: var(--violet);
        border-bottom-color: var(--violet);
        font-weight: 700;
    }
    .diff-headers {
        display: grid;
        grid-template-columns: 1fr 1fr;
        gap: 10px;
        padding: 6px 14px;
        background: var(--panel-raised);
        border-bottom: 1px solid var(--border);
    }
    .diff-label-a {
        color: var(--blue);
        font-family: var(--mono);
        font-size: 11px;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
    }
    .diff-label-b {
        color: var(--violet);
        font-family: var(--mono);
        font-size: 11px;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
    }
    .diff-body {
        min-height: 0;
        overflow: auto;
        padding: 12px;
        display: flex;
        flex-direction: column;
        gap: 12px;
    }
    .diff-section {
        min-width: 0;
    }
    .diff-lines {
        font-family: var(--mono);
        font-size: 11px;
        line-height: 1.6;
    }
    .diff-body-scroll {
        max-height: 400px;
        overflow: auto;
        background: var(--panel-soft);
        border-radius: var(--radius-sm);
        padding: 6px 0;
    }
    .diff-line {
        display: flex;
        gap: 6px;
        padding: 1px 8px;
        min-height: 20px;
    }
    .diff-line.diff-add {
        background: rgba(53, 208, 127, 0.12);
    }
    .diff-line.diff-del {
        background: rgba(248, 113, 113, 0.12);
    }
    .diff-prefix {
        width: 14px;
        flex-shrink: 0;
        text-align: center;
        user-select: none;
        color: var(--text-dim);
    }
    .diff-line.diff-add .diff-prefix {
        color: var(--green);
        font-weight: 700;
    }
    .diff-line.diff-del .diff-prefix {
        color: var(--red);
        font-weight: 700;
    }
    .diff-text {
        min-width: 0;
        word-break: break-all;
        white-space: pre-wrap;
    }
    .diff-line.diff-add .diff-text {
        color: var(--green);
    }
    .diff-line.diff-del .diff-text {
        color: var(--red);
    }
    .diff-add {
        color: var(--green);
    }
    .diff-del {
        color: var(--red);
    }
    .mono {
        font-family: var(--mono);
    }
    .text-sm {
        font-size: 11px;
    }
    .text-dim {
        color: var(--text-dim);
    }
    .text-red {
        color: var(--red);
    }
</style>
