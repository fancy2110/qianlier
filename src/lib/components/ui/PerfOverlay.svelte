<script lang="ts">
    /**
     * On-demand performance viewer for the per-method monitoring scheme.
     * Toggle with Ctrl/Cmd+Alt+P. Shows two tables:
     *   - Backend: aggregate durations collected natively (perf.method spans).
     *   - Frontend: aggregate durations measured around every routed invoke.
     * Hidden by default and fully inert until first opened.
     */
    import { invoke, getPerfStats, type MethodStats } from "$lib/utils/ipc";

    interface BackendStats {
        name: string;
        count: number;
        last_ms: number;
        total_ms: number;
        max_ms: number;
    }

    let open = $state(false);
    let backend = $state<BackendStats[]>([]);
    let frontend = $state<MethodStats[]>([]);
    let pollTimer: ReturnType<typeof setInterval> | undefined;

    async function refresh(): Promise<void> {
        try {
            backend = await invoke<BackendStats[]>("get_perf_snapshot");
        } catch {
            backend = [];
        }
        frontend = getPerfStats();
    }

    function toggle(): void {
        open = !open;
        if (open) {
            void refresh();
            pollTimer = setInterval(() => void refresh(), 1000);
        } else if (pollTimer) {
            clearInterval(pollTimer);
            pollTimer = undefined;
        }
    }

    function onKey(event: KeyboardEvent): void {
        if (event.altKey && (event.metaKey || event.ctrlKey) && event.key.toLowerCase() === "p") {
            event.preventDefault();
            toggle();
        }
        if (event.key === "Escape" && open) toggle();
    }

    function fmt(ms: number): string {
        return ms.toFixed(ms < 10 ? 2 : 1);
    }

    function avg(total: number, count: number): string {
        return count ? fmt(total / count) : "–";
    }
</script>

<svelte:window onkeydown={onKey} />

{#if open}
    <div class="perf-overlay" role="dialog" aria-label="Performance monitor">
        <header>
            <span>性能监控 · 方法耗时 (ms)</span>
            <div class="actions">
                <button type="button" onclick={() => void refresh()}>刷新</button>
                <button type="button" onclick={toggle}>关闭</button>
            </div>
        </header>

        <div class="tables">
            <section>
                <h2>后端命令 (native)</h2>
                <table>
                    <thead>
                        <tr><th>方法</th><th class="num">次数</th><th class="num">最近</th><th class="num">平均</th><th class="num">最大</th></tr>
                    </thead>
                    <tbody>
                        {#each backend as row (row.name)}
                            <tr>
                                <td class="name">{row.name}</td>
                                <td class="num">{row.count}</td>
                                <td class="num">{fmt(row.last_ms)}</td>
                                <td class="num">{avg(row.total_ms, row.count)}</td>
                                <td class="num">{fmt(row.max_ms)}</td>
                            </tr>
                        {/each}
                        {#if backend.length === 0}
                            <tr><td class="name dim">暂无数据</td><td></td><td></td><td></td><td></td></tr>
                        {/if}
                    </tbody>
                </table>
            </section>

            <section>
                <h2>前端调用 (webview 往返)</h2>
                <table>
                    <thead>
                        <tr><th>方法</th><th class="num">次数</th><th class="num">最近</th><th class="num">平均</th><th class="num">最大</th></tr>
                    </thead>
                    <tbody>
                        {#each frontend as row (row.name)}
                            <tr>
                                <td class="name">{row.name}</td>
                                <td class="num">{row.count}</td>
                                <td class="num">{fmt(row.lastMs)}</td>
                                <td class="num">{avg(row.totalMs, row.count)}</td>
                                <td class="num">{fmt(row.maxMs)}</td>
                            </tr>
                        {/each}
                        {#if frontend.length === 0}
                            <tr><td class="name dim">暂无数据</td><td></td><td></td><td></td><td></td></tr>
                        {/if}
                    </tbody>
                </table>
            </section>
        </div>
        <footer>Ctrl/Cmd + Alt + P 切换</footer>
    </div>
{/if}

<style>
    .perf-overlay {
        position: fixed;
        top: 48px;
        right: 16px;
        bottom: 48px;
        width: min(640px, 86vw);
        z-index: 99998;
        display: flex;
        flex-direction: column;
        background: rgba(16, 18, 22, 0.97);
        border: 1px solid rgba(255, 255, 255, 0.1);
        border-radius: 12px;
        box-shadow: 0 18px 48px rgba(0, 0, 0, 0.55);
        color: #e5e7eb;
        font: 12px/1.4 ui-monospace, SFMono-Regular, Menlo, monospace;
        overflow: hidden;
    }
    header {
        display: flex;
        align-items: center;
        justify-content: space-between;
        padding: 10px 14px;
        border-bottom: 1px solid rgba(255, 255, 255, 0.08);
        font-weight: 600;
    }
    .actions {
        display: flex;
        gap: 6px;
    }
    button {
        background: rgba(255, 255, 255, 0.08);
        color: inherit;
        border: 1px solid rgba(255, 255, 255, 0.12);
        border-radius: 6px;
        padding: 3px 10px;
        font: inherit;
        cursor: pointer;
    }
    button:hover {
        background: rgba(255, 255, 255, 0.16);
    }
    .tables {
        flex: 1;
        overflow-y: auto;
        padding: 10px 14px;
        display: flex;
        flex-direction: column;
        gap: 16px;
    }
    h2 {
        margin: 0 0 6px;
        font-size: 11px;
        text-transform: uppercase;
        letter-spacing: 0.06em;
        color: #9ca3af;
    }
    table {
        width: 100%;
        border-collapse: collapse;
    }
    th,
    td {
        padding: 3px 6px;
        text-align: left;
        border-bottom: 1px solid rgba(255, 255, 255, 0.05);
    }
    th {
        color: #9ca3af;
        font-weight: 500;
    }
    .num {
        text-align: right;
        font-variant-numeric: tabular-nums;
    }
    .name {
        max-width: 280px;
        overflow: hidden;
        text-overflow: ellipsis;
        white-space: nowrap;
    }
    .dim {
        color: #6b7280;
    }
    footer {
        padding: 7px 14px;
        border-top: 1px solid rgba(255, 255, 255, 0.08);
        color: #6b7280;
    }
</style>
