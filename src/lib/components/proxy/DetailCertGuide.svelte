<script lang="ts">
    /**
     * Inline certificate-install guidance shown in the detail pane for HTTPS
     * sessions whose interception fails because Qianlier's root CA is not
     * trusted. Surfaces the install action where the user is looking instead
     * of relying solely on the global banner.
     */
    import { invoke, isTauri } from "$lib/utils/ipc";
    import { certNotice } from "$lib/stores/certNotice.svelte";
    import { settingsStore } from "$lib/stores/settingsStore";
    import { i18n } from "$lib/i18n/index.svelte";

    interface CaStatus {
        exists: boolean;
        trusted: boolean;
        platformSupported: boolean;
        path: string;
    }

    let trusted = $state(true);
    let supported = $state(true);
    let certPath = $state("");
    let busy = $state(false);
    let message = $state("");
    let messageError = $state(false);

    async function refresh() {
        if (!isTauri()) return;
        try {
            const status = await invoke<CaStatus>("get_ca_status");
            trusted = status.trusted;
            supported = status.platformSupported;
            certPath = status.path;
        } catch (cause) {
            console.warn("get_ca_status failed", cause);
        }
    }

    async function install() {
        busy = true;
        message = "";
        try {
            const result = await certNotice.install();
            message = result;
            messageError = false;
            await refresh();
        } catch (cause) {
            message = String(cause);
            messageError = true;
        } finally {
            busy = false;
        }
    }

    // Re-check whenever HTTPS inspection is switched.
    let lastEnabled: boolean | undefined;
    const unsub = settingsStore.subscribe((state) => {
        const enabled = state.settings.ssl_proxying_enabled;
        if (enabled !== lastEnabled) {
            lastEnabled = enabled;
            if (isTauri()) void refresh();
        }
    });

    void refresh();

    import { onDestroy } from "svelte";
    onDestroy(unsub);
</script>

{#if isTauri() && supported && !trusted}
    <div class="cert-guide" role="alert">
        <div class="cg-head">
            <span class="cg-icon" aria-hidden="true">
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8"><path d="M12 3l8 3.5v5c0 4.6-3.2 7.8-8 9.5-4.8-1.7-8-4.9-8-9.5v-5z" /><path d="M12 8v4M12 15.5h.01" /></svg>
            </span>
            <div class="cg-title">
                <strong>{i18n.t("cert.guide.title")}</strong>
                <p>{i18n.t("cert.guide.body")}</p>
            </div>
        </div>
        <ol class="cg-steps">
            <li>{i18n.t("cert.guide.step1")}</li>
            <li>{i18n.t("cert.guide.step2")}</li>
            <li>{i18n.t("cert.guide.step3")}</li>
        </ol>
        {#if certPath}<p class="cg-path">{certPath}</p>{/if}
        <p class="cg-cli">{i18n.t("cert.guide.cli")}</p>
        <button class="cg-install" type="button" disabled={busy} onclick={install}>
            {busy ? i18n.t("cert.guide.installing") : i18n.t("cert.guide.install")}
        </button>
        {#if message}
            <p class="cg-msg" class:error={messageError}>{message}</p>
        {/if}
    </div>
{/if}

<style>
    .cert-guide {
        margin: 8px 12px;
        padding: 11px 12px;
        border: 1px solid color-mix(in oklch, var(--warn) 45%, transparent);
        border-radius: 8px;
        background: color-mix(in oklch, var(--warn) 10%, var(--surface));
    }
    .cg-head { display: flex; gap: 10px; align-items: flex-start; }
    .cg-icon { width: 22px; height: 22px; flex: none; color: var(--warn); }
    .cg-title strong { font-size: 12px; font-weight: 700; color: var(--text); }
    .cg-title p { margin-top: 2px; font-size: 10.5px; color: var(--text-dim); line-height: 1.45; }
    .cg-steps { margin: 9px 0 6px 18px; display: flex; flex-direction: column; gap: 3px; color: var(--text-dim); font-size: 10.5px; line-height: 1.4; }
    .cg-path { font-family: var(--mono); font-size: 9px; color: var(--text-muted); word-break: break-all; }
    .cg-cli { margin-top: 6px; font-size: 10px; line-height: 1.45; color: var(--text-dim); }
    .cg-install {
        margin-top: 8px; padding: 6px 14px; border: 0; border-radius: 6px;
        background: var(--accent); color: white; font-size: 11px; font-weight: 650; cursor: pointer;
    }
    .cg-install:disabled { opacity: 0.6; }
    .cg-msg { margin-top: 7px; font-size: 10px; color: var(--green); }
    .cg-msg.error { color: var(--red); }
</style>
