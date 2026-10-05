<script lang="ts">
    import { onMount } from "svelte";
    import { invoke, isTauri } from "$lib/utils/ipc";
    import { getVersion } from "@tauri-apps/api/app";
    import { i18n } from "$lib/i18n/index.svelte";
    import { themeStore as theme } from "$lib/stores/theme.svelte";
    import { settingsStore } from "$lib/stores/settingsStore";
    import { toast } from "$lib/stores/toast.svelte";
    import type { DaoSettings } from "$lib/types/settings";
    import { systemProxy } from "$lib/stores/systemProxy.svelte";
    import { certNotice } from "$lib/stores/certNotice.svelte";

    let settings = $state<DaoSettings>(settingsStore.getState().settings);
    const unsub = settingsStore.subscribe((s) => (settings = s.settings));


    const patch = (p: Partial<DaoSettings>) =>
        settingsStore.getState().updateSettings(p);

    const sysManaged = $derived(systemProxy.managed);
    const sysStatusKey = $derived.by(() => {
        switch (systemProxy.statusDetail) {
            case "recovery_stale": return "sysproxy.stale";
            case "endpoint_unreachable": return "sysproxy.unreachable";
            case "competing_proxy":
            case "external_conflict": return "sysproxy.conflict";
            case "managed_ready": return "sysproxy.ready";
            default: return null;
        }
    });

    async function toggleSystemProxy() {
        const next = !sysManaged;
        try {
            await systemProxy.setManaged(next);
            toast(
                next
                    ? i18n.t("sysproxy.toastOn", { endpoint: systemProxy.endpoint })
                    : i18n.t("sysproxy.toastOff"),
            );
        } catch (cause) {
            toast(String(cause));
        }
    }

    async function exportCa() {
        if (!isTauri()) {
            toast("copy_cert_to_downloads");
            return;
        }
        try {
            const msg = await invoke<string>("copy_cert_to_downloads");
            toast(msg);
        } catch (cause) {
            toast(String(cause));
        }
    }

    async function installCa() {
        if (!isTauri()) {
            toast(i18n.t("set.caInstallPreview"));
            return;
        }
        try {
            const msg = await invoke<string>("install_ca_trust");
            toast(msg);
            await certNotice.checkCaTrust(true);
        } catch (cause) {
            toast(String(cause));
        }
    }

    async function untrustCa() {
        if (!isTauri()) return;
        try {
            toast(await invoke<string>("uninstall_ca_trust"));
            await certNotice.checkCaTrust(true);
        } catch (cause) {
            toast(String(cause));
        }
    }

    async function resetCa() {
        if (!isTauri()) return;
        try {
            toast(await invoke<string>("reset_root_ca"));
            await certNotice.checkCaTrust(true);
        } catch (cause) {
            toast(String(cause));
        }
    }

    let appVersion = $state("0.0.1");
    onMount(async () => {
        if (!isTauri()) return;
        try {
            appVersion = await getVersion();
        } catch {
            /* keep the build-time fallback */
        }
    });
    const shortcuts: { label: string; keys: string[] }[] = [
        { label: "set.kSearch", keys: ["⌘", "F"] },
        { label: "set.kClear", keys: ["⌘", "K"] },
        { label: "set.kReplay", keys: ["⌘", "R"] },
        { label: "set.kCapture", keys: ["⌘", "E"] },
        { label: "set.kTheme", keys: ["⌘", "⇧", "L"] },
    ];
</script>

<div class="page">
    <div class="page-head">
        <div>
            <h1>{i18n.t("set.title")}</h1>
            <p>{i18n.t("set.subtitle")}</p>
        </div>
    </div>

    <div class="page-body narrow">
        <!-- General -->
        <section class="sec">
            <p class="sec-title">{i18n.t("set.general")}</p>
            <div class="panel">
                <div style="padding:4px 18px">
                    <div class="setting-row">
                        <div>
                            <div class="set-label">{i18n.t("set.language")}</div>
                            <div class="set-desc">{i18n.t("set.languageDesc")}</div>
                        </div>
                        <div class="set-control">
                            <div class="radio-group">
                                <button
                                    class:active={i18n.lang === "zh-CN"}
                                    onclick={() => i18n.setLang("zh-CN")}
                                >
                                    简体中文
                                </button>
                                <button
                                    class:active={i18n.lang === "en"}
                                    onclick={() => i18n.setLang("en")}
                                >
                                    English
                                </button>
                            </div>
                        </div>
                    </div>

                    <div class="setting-row">
                        <div>
                            <div class="set-label">{i18n.t("set.theme")}</div>
                            <div class="set-desc">{i18n.t("set.themeDesc")}</div>
                        </div>
                        <div class="set-control">
                            <div class="radio-group">
                                <button
                                    class:active={theme.theme === "dark"}
                                    onclick={() => theme.setTheme("dark")}
                                >
                                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
                                        <path d="M21 12.8A9 9 0 1 1 11.2 3a7 7 0 0 0 9.8 9.8z" />
                                    </svg>
                                    {i18n.t("set.dark")}
                                </button>
                                <button
                                    class:active={theme.theme === "light"}
                                    onclick={() => theme.setTheme("light")}
                                >
                                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
                                        <circle cx="12" cy="12" r="4.2" />
                                        <path d="M12 2.5v2.4M12 19.1v2.4M2.5 12H4.9M19.1 12h2.4M5 5l1.7 1.7M17.3 17.3 19 19M19 5l-1.7 1.7M6.7 17.3 5 19" />
                                    </svg>
                                    {i18n.t("set.light")}
                                </button>
                            </div>
                        </div>
                    </div>

                    <div class="setting-row">
                        <div><div class="set-label">{i18n.t("set.bodySpill")}</div>
                            <div class="set-desc">{i18n.t("set.bodySpillDesc")}</div>
                        </div>
                        <div class="set-control">
                            <label class="switch">
                                <input
                                    type="checkbox"
                                    checked={!!settings.body_spill_enabled}
                                    onchange={(e) =>
                                        patch({
                                            body_spill_enabled: e.currentTarget.checked,
                                        })}
                                />
                                <span class="track"></span>
                            </label>
                        </div>
                    </div>

                    <div class="setting-row">
                        <div><div class="set-label">{i18n.t("set.storage")}</div>
                            <div class="set-desc">{i18n.t("set.storageDesc")}</div>
                        </div>
                        <div class="set-control">
                            <label class="switch">
                                <input
                                    type="checkbox"
                                    checked={!!settings.full_persistence}
                                    onchange={(e) =>
                                        patch({ full_persistence: e.currentTarget.checked })}
                                />
                                <span class="track"></span>
                            </label>
                        </div>
                    </div>
                </div>
            </div>
        </section>

        <!-- Proxy -->
        <section class="sec">
            <p class="sec-title">{i18n.t("set.proxy")}</p>
            <div class="panel">
                <div style="padding:4px 18px">
                    <div class="setting-row">
                        <div>
                            <div class="set-label">{i18n.t("set.sysproxy")}</div>
                            <div class="set-desc">{i18n.t("set.sysproxyDesc")}</div>
                            {#if sysStatusKey}
                                <div class="set-status" class:warn={systemProxy.hasConflict || !systemProxy.endpointReady}>{i18n.t(sysStatusKey)}</div>
                            {/if}
                        </div>
                        <div class="set-control">
                            <label class="switch">
                                <input
                                    type="checkbox"
                                    checked={sysManaged}
                                    disabled={systemProxy.busy}
                                    onchange={toggleSystemProxy}
                                />
                                <span class="track"></span>
                            </label>
                        </div>
                    </div>

                    <div class="setting-row">
                        <div>
                            <div class="set-label">{i18n.t("set.port")}</div>
                            <div class="set-desc">{i18n.t("set.portDesc")}</div>
                        </div>
                        <div class="set-control">
                            <div class="field port-input">
                                <input
                                    type="number"
                                    min="1024"
                                    max="65535"
                                    value={settings.http_port ?? 8080}
                                    onchange={(e) => {
                                        const v = Number(e.currentTarget.value);
                                        if (v >= 1024 && v <= 65535)
                                            patch({ http_port: v });
                                    }}
                                />
                            </div>
                            <span class="mono" style="color:var(--faint);font-size:11px">
                                127.0.0.1:<b>{settings.http_port ?? 8080}</b>
                            </span>
                        </div>
                    </div>

                    <div class="setting-row">
                        <div>
                            <div class="set-label">{i18n.t("set.upstream")}</div>
                            <div class="set-desc">{i18n.t("set.upstreamDesc")}</div>
                        </div>
                        <div class="set-control set-control-wide">
                            <div class="field" style="width:100%">
                                <input
                                    type="text"
                                    placeholder="socks5://127.0.0.1:1080"
                                    value={settings.upstream_servers?.[0] ?? ""}
                                    onchange={(e) =>
                                        patch({
                                            upstream_servers: e.currentTarget.value
                                                ? [e.currentTarget.value]
                                                : [],
                                        })}
                                />
                            </div>
                        </div>
                    </div>
                </div>
            </div>
        </section>

        <!-- HTTPS / CA -->
        <section class="sec">
            <p class="sec-title">{i18n.t("set.https")}</p>
            <div class="panel">
                <div style="padding:4px 18px">
                    <div class="setting-row">
                        <div>
                            <div class="set-label">{i18n.t("set.ca")}</div>
                            <div class="set-desc">
                                <span class="ca-state ok">
                                    <span
                                        style="width:7px;height:7px;border-radius:50%;background:var(--ok);display:inline-block;margin-right:6px"
                                    ></span>
                                    "~/.qianlier/ca/root-ca.pem"
                                </span>
                            </div>
                        </div>
                        <div class="set-control">
                            <div class="ca-actions">
                                <button class="tbtn primary" onclick={installCa}>
                                    {i18n.t("set.caInstall")}
                                </button>
                                <button class="tbtn" onclick={untrustCa}>
                                    {i18n.t("set.caUntrust")}
                                </button>
                                <button class="tbtn" onclick={exportCa}>
                                    {i18n.t("set.caExport")}
                                </button>
                                <button class="tbtn danger" onclick={resetCa}>
                                    {i18n.t("set.caReset")}
                                </button>
                            </div>
                        </div>
                    </div>
                    <div class="ca-risk">{i18n.t("set.caRisk")}</div>
                    <div class="setting-row">
                        <div>
                            <div class="set-label">{i18n.t("set.decryptHttps")}</div>
                            <div class="set-desc">{i18n.t("set.decryptHttpsDesc")}</div>
                        </div>
                        <div class="set-control">
                            <label class="switch">
                                <input
                                    type="checkbox"
                                    checked={!!settings.ssl_proxying_enabled}
                                    onchange={(e) =>
                                        patch({
                                            ssl_proxying_enabled: e.currentTarget.checked,
                                        })}
                                />
                                <span class="track"></span>
                            </label>
                        </div>
                    </div>
                    <div class="setting-row">
                        <div>
                            <div class="set-label">{i18n.t("set.captureBody")}</div>
                            <div class="set-desc">{i18n.t("set.captureBodyDesc")}</div>
                        </div>
                        <div class="set-control">
                            <label class="switch">
                                <input
                                    type="checkbox"
                                    checked={!!settings.capture_body}
                                    onchange={(e) =>
                                        patch({ capture_body: e.currentTarget.checked })}
                                />
                                <span class="track"></span>
                            </label>
                        </div>
                    </div>
                </div>
            </div>
        </section>

        <!-- Shortcuts -->
        <section class="sec">
            <p class="sec-title">{i18n.t("set.shortcuts")}</p>
            <div class="panel">
                <div style="padding:4px 18px">
                    {#each shortcuts as sc (sc.label)}
                        <div class="shortcut">
                            <span>{i18n.t(sc.label)}</span>
                            <span class="keys">
                                {#each sc.keys as k (k)}
                                    <kbd class="key">{k}</kbd>
                                {/each}
                            </span>
                        </div>
                    {/each}
                </div>
            </div>
        </section>

        <!-- About -->
        <section class="sec">
            <p class="sec-title">{i18n.t("set.about")}</p>
            <div class="panel">
                <div style="padding:18px">
                    <div class="about-line">
                        <span class="about-logo">
                            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                                <path d="M3 12h18M3 6h18M3 18h12" />
                            </svg>
                        </span>
                        <div>
                            <div style="font-size:14px;font-weight:600">
                                Qianlier 千里耳
                                <span class="mono" style="color:var(--faint);font-weight:400;font-size:11px">
                                    v{appVersion}
                                </span>
                            </div>
                            <div style="font-size:11.5px;color:var(--faint);margin-top:2px">
                                {i18n.t("set.aboutDesc")}
                            </div>
                        </div>
                    </div>
                </div>
            </div>
        </section>
    </div>
</div>
