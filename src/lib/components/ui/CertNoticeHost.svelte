<script lang="ts">
    import { certNotice } from "$lib/stores/certNotice.svelte";
    import { settingsStore } from "$lib/stores/settingsStore";
    import { toast } from "$lib/stores/toast.svelte";
    import { i18n } from "$lib/i18n/index.svelte";

    let busy = $state<number | null>(null);

    async function install(id: number) {
        busy = id;
        try {
            const message = await certNotice.install();
            toast(message);
            const enabled = settingsStore.getState().settings.ssl_proxying_enabled;
            await certNotice.checkCaTrust(enabled);
            if (!certNotice.items.some((item) => item.id === id)) return;
            certNotice.dismiss(id);
        } catch (cause) {
            toast(String(cause));
        } finally {
            busy = null;
        }
    }

    function textKey(item: { kind: string }) {
        return item.kind === "untrusted" ? "cert.notice.caBody" : "cert.notice.body";
    }
</script>

<div class="cert-notice-stack" aria-live="polite">
    {#each certNotice.items as item (item.id)}
        <div class="cert-notice" role="alert">
            <div class="cert-notice-body">
                <div class="cert-notice-title">
                    <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.8">
                        <path d="M12 3 4 6.5v5c0 4.5 3.4 7.6 8 9.5 4.6-1.9 8-5 8-9.5v-5L12 3Z" />
                        <path d="M12 8.5v4" />
                        <path d="M12 16h.01" />
                    </svg>
                    {i18n.t("cert.notice.title")}
                </div>
                <div class="cert-notice-text">
                    {i18n.t(textKey(item), {
                        host: item.host,
                        reason: item.reason,
                    })}
                </div>
            </div>
            <div class="cert-notice-actions">
                <button
                    type="button"
                    class="cert-btn primary"
                    disabled={busy === item.id}
                    onclick={() => install(item.id)}
                >
                    {busy === item.id ? "…" : i18n.t("cert.notice.install")}
                </button>
                <button
                    type="button"
                    class="cert-btn"
                    onclick={() => certNotice.dismiss(item.id)}
                >
                    {i18n.t("cert.notice.dismiss")}
                </button>
            </div>
        </div>
    {/each}
</div>

<style>
    .cert-notice-stack {
        position: fixed;
        top: 46px;
        right: 14px;
        display: flex;
        flex-direction: column;
        gap: 10px;
        z-index: 58;
        max-width: 340px;
    }

    .cert-notice {
        display: flex;
        gap: 12px;
        align-items: flex-start;
        justify-content: space-between;
        background: var(--surface-2);
        border: 1px solid color-mix(in oklch, var(--warn, #e0a13c) 55%, var(--border));
        border-left: 3px solid var(--warn, #e0a13c);
        border-radius: var(--radius);
        box-shadow: 0 10px 28px color-mix(in oklch, var(--black) 42%, transparent);
        padding: 12px 14px;
    }

    .cert-notice-title {
        display: flex;
        align-items: center;
        gap: 6px;
        font-size: 12.5px;
        font-weight: 600;
        color: var(--fg);
    }

    .cert-notice-text {
        margin-top: 4px;
        font-size: 12px;
        line-height: 1.5;
        color: var(--faint);
    }

    .cert-notice-actions {
        display: flex;
        flex-direction: column;
        gap: 6px;
        flex-shrink: 0;
    }

    .cert-btn {
        font-size: 11.5px;
        padding: 5px 10px;
        border-radius: var(--radius-sm, 6px);
        border: 1px solid var(--border);
        background: transparent;
        color: var(--fg);
        cursor: pointer;
        white-space: nowrap;
    }

    .cert-btn.primary {
        background: var(--accent, #2f6fed);
        border-color: transparent;
        color: #fff;
    }

    .cert-btn:disabled {
        opacity: 0.6;
        cursor: default;
    }
</style>
