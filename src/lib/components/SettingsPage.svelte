<script lang="ts">
    import { settingsStore } from "$lib/stores/settingsStore";
    import { invoke, isTauri } from "@tauri-apps/api/core";
    import type {
        BreakpointRule,
        DaoSettings,
        DnsSpoofRule,
        MapRule,
        RewriteAction,
        RewriteRule,
        SystemProxyStatus,
    } from "$lib/types/settings";
    import { onMount, onDestroy } from "svelte";

    let { onclose }: { onclose: () => void } = $props();
    let activeSection = $state("proxy");
    let settings = $state(settingsStore.getState().settings);
    let restartRequired = $state(settingsStore.getState().restartRequired);
    let settingsError = $state(settingsStore.getState().error);
    const _unsub = settingsStore.subscribe((s) => {
        settings = s.settings;
        restartRequired = s.restartRequired;
        settingsError = s.error;
    });
    onDestroy(() => _unsub());

    const sections = [
        "proxy",
        "security",
        "storage",
        "rewrite",
        "breakpoint",
        "map",
        "dns",
        "about",
    ];

    function update(key: keyof DaoSettings, value: any) {
        settingsStore
            .getState()
            .updateSettings({ [key]: value } as Partial<DaoSettings>);
    }

    // ─── Download CA Certificate ───
    let certStatus = $state("");
    let trustingCa = $state(false);

    async function downloadCert() {
        certStatus = "Copying...";
        try {
            const msg: string = await invoke("copy_cert_to_downloads");
            certStatus = msg;
        } catch (e) {
            certStatus = `Error: ${e}`;
        }
    }

    async function trustCa() {
        trustingCa = true;
        certStatus = "Requesting keychain authorization...";
        try {
            const msg: string = await invoke("install_ca_trust");
            certStatus = msg;
        } catch (e) {
            certStatus = `Error: ${e}`;
        } finally {
            trustingCa = false;
        }
    }

    // ─── Installation Guide ───
    let showInstallGuide = $state(false);
    let expandedPlatform = $state("");
    let systemProxy = $state<SystemProxyStatus>({
        services: [],
        diagnostics: {
            backend: "network_setup",
            native_read_available: false,
            competing_proxy: false,
            endpoint_ready: false,
        },
    });
    let selectedNetworkService = $state("");
    let systemProxyError = $state("");

    async function loadSystemProxy() {
        if (!isTauri()) return;
        try {
            systemProxy = await invoke<SystemProxyStatus>(
                "get_system_proxy_status",
            );
            selectedNetworkService ||= systemProxy.services[0] ?? "";
            systemProxyError = "";
        } catch (error) {
            systemProxyError = String(error);
        }
    }

    async function enableSystemProxy() {
        if (!selectedNetworkService) return;
        try {
            systemProxy = await invoke<SystemProxyStatus>(
                "enable_system_proxy",
                { service: selectedNetworkService },
            );
            systemProxyError = "";
        } catch (error) {
            systemProxyError = String(error);
        }
    }

    async function restoreSystemProxy() {
        try {
            await invoke("disable_system_proxy");
            await loadSystemProxy();
        } catch (error) {
            systemProxyError = String(error);
        }
    }

    function toggleGuide() {
        showInstallGuide = !showInstallGuide;
    }

    function togglePlatform(platform: string) {
        expandedPlatform = expandedPlatform === platform ? "" : platform;
    }

    // ─── Rule management (persisted via settingsStore) ───
    let rewriteRules = $derived(settings.rewrite_rules);
    let breakpointRules = $derived(settings.breakpoint_rules);
    let mapRules = $derived(settings.map_rules);
    let dnsRules = $derived(settings.dns_spoof_rules);

    function ruleId(prefix: string) {
        return `${prefix}-${crypto.randomUUID()}`;
    }

    function addRewriteRule() {
        const updated: RewriteRule[] = [
            ...rewriteRules,
            {
                id: ruleId("rewrite"),
                name: "New rewrite rule",
                url_pattern: "https://example.com/*",
                method: "GET",
                actions: [
                    {
                        type: "set_header",
                        name: "x-qianlier",
                        value: "enabled",
                    },
                ],
                enabled: true,
            },
        ];
        settingsStore.getState().updateSettings({ rewrite_rules: updated });
    }
    function updateRewriteRule(index: number, patch: Partial<RewriteRule>) {
        settingsStore
            .getState()
            .updateSettings({
                rewrite_rules: rewriteRules.map((rule, i) =>
                    i === index ? { ...rule, ...patch } : rule,
                ),
            });
    }
    function replaceRewriteAction(index: number, type: RewriteAction["type"]) {
        const defaults: Record<RewriteAction["type"], RewriteAction> = {
            set_header: {
                type: "set_header",
                name: "x-qianlier",
                value: "enabled",
            },
            remove_header: { type: "remove_header", name: "x-header" },
            set_url: { type: "set_url", url: "https://example.com/" },
            set_body: { type: "set_body", body: "" },
            set_status: { type: "set_status", code: 200 },
            set_query: { type: "set_query", key: "key", value: "value" },
            remove_query: { type: "remove_query", key: "key" },
        };
        updateRewriteRule(index, { actions: [defaults[type]] });
    }
    function updateRewriteAction(index: number, action: RewriteAction) {
        updateRewriteRule(index, { actions: [action] });
    }
    function removeRewriteRule(index: number) {
        const updated = rewriteRules.filter((_, i) => i !== index);
        settingsStore.getState().updateSettings({ rewrite_rules: updated });
    }

    function addBreakpointRule() {
        const updated: BreakpointRule[] = [
            ...breakpointRules,
            {
                id: ruleId("breakpoint"),
                name: "New breakpoint",
                url_pattern: "https://example.com/*",
                method: "GET",
                phase: "request",
                enabled: true,
            },
        ];
        settingsStore.getState().updateSettings({ breakpoint_rules: updated });
    }
    function updateBreakpointRule(
        index: number,
        patch: Partial<BreakpointRule>,
    ) {
        settingsStore
            .getState()
            .updateSettings({
                breakpoint_rules: breakpointRules.map((rule, i) =>
                    i === index ? { ...rule, ...patch } : rule,
                ),
            });
    }
    function removeBreakpointRule(index: number) {
        const updated = breakpointRules.filter((_, i) => i !== index);
        settingsStore.getState().updateSettings({ breakpoint_rules: updated });
    }

    function addMapRule() {
        const updated: MapRule[] = [
            ...mapRules,
            {
                id: ruleId("map"),
                name: "New map rule",
                url_pattern: "https://example.com/*",
                type: "local",
                target: "/path/to/file",
                enabled: true,
            },
        ];
        settingsStore.getState().updateSettings({ map_rules: updated });
    }
    function updateMapRule(index: number, patch: Partial<MapRule>) {
        settingsStore
            .getState()
            .updateSettings({
                map_rules: mapRules.map((rule, i) =>
                    i === index ? { ...rule, ...patch } : rule,
                ),
            });
    }
    function removeMapRule(index: number) {
        const updated = mapRules.filter((_, i) => i !== index);
        settingsStore.getState().updateSettings({ map_rules: updated });
    }

    function addDnsRule() {
        const updated: DnsSpoofRule[] = [
            ...dnsRules,
            {
                id: ruleId("dns"),
                name: "New DNS rule",
                host_pattern: "api.example.com",
                target_ip: "127.0.0.1",
                enabled: true,
            },
        ];
        settingsStore
            .getState()
            .updateSettings({ dns_spoof_rules: updated });
    }
    function updateDnsRule(index: number, patch: Partial<DnsSpoofRule>) {
        settingsStore
            .getState()
            .updateSettings({
                dns_spoof_rules: dnsRules.map((rule, i) =>
                    i === index ? { ...rule, ...patch } : rule,
                ),
            });
    }
    function removeDnsRule(index: number) {
        const updated = dnsRules.filter((_, i) => i !== index);
        settingsStore
            .getState()
            .updateSettings({ dns_spoof_rules: updated });
    }

    onMount(() => {
        settingsStore.getState().loadSettings();
        loadSystemProxy();
    });
</script>

<div class="settings-backdrop open">
    <button class="settings-scrim" aria-label="Close settings" onclick={onclose}
    ></button>
    <section class="settings-dialog">
        <header class="settings-title">
            <span>Settings</span>
            <button
                class="small-icon-button"
                aria-label="Close settings"
                title="Close settings"
                onclick={onclose}>×</button
            >
        </header>

        <div class="settings-body">
            <nav class="settings-nav">
                {#each sections as s}
                    <button
                        class:active={activeSection === s}
                        onclick={() => (activeSection = s)}
                    >
                        {s.charAt(0).toUpperCase() + s.slice(1)}
                    </button>
                {/each}
            </nav>

            <select
                class="field settings-section-select"
                aria-label="Settings section"
                bind:value={activeSection}
            >
                {#each sections as s}
                    <option value={s}
                        >{s.charAt(0).toUpperCase() + s.slice(1)}</option
                    >
                {/each}
            </select>

            <div class="settings-panel">
                {#if restartRequired}
                    <div class="settings-notice" role="status">
                        Restart the active proxy to apply these changes.
                    </div>
                {/if}
                {#if settingsError}
                    <div class="settings-notice error" role="alert">
                        {settingsError}
                    </div>
                {/if}
                {#if activeSection === "proxy"}
                    <h3 class="settings-heading">Proxy Settings</h3>
                    <div class="setting-row">
                        <strong>HTTP Port</strong><input
                            type="number"
                            class="field"
                            value={settings.http_port || ""}
                            placeholder="8080"
                            onchange={(e) =>
                                update(
                                    "http_port",
                                    parseInt(
                                        (e.target as HTMLInputElement).value,
                                    ) || undefined,
                                )}
                        />
                    </div>
                    <div class="setting-row">
                        <strong>HTTPS Port</strong><input
                            type="number"
                            class="field"
                            value={settings.https_port || ""}
                            placeholder="8443"
                            onchange={(e) =>
                                update(
                                    "https_port",
                                    parseInt(
                                        (e.target as HTMLInputElement).value,
                                    ) || undefined,
                                )}
                        />
                    </div>
                    <div class="setting-row">
                        <strong>Max Clients</strong><input
                            type="number"
                            class="field"
                            value={settings.max_clients}
                            onchange={(e) =>
                                update(
                                    "max_clients",
                                    parseInt(
                                        (e.target as HTMLInputElement).value,
                                    ) || 512,
                                )}
                        />
                    </div>
                    <div class="setting-row">
                        <strong>Max Streams</strong><input
                            type="number"
                            class="field"
                            value={settings.max_concurrent_streams}
                            onchange={(e) =>
                                update(
                                    "max_concurrent_streams",
                                    parseInt(e.currentTarget.value) || 64,
                                )}
                        />
                    </div>
                    <div class="setting-row">
                        <strong>Client Idle Timeout</strong><input
                            type="number"
                            class="field"
                            min="1"
                            value={settings.proxy_idle_timeout_secs}
                            onchange={(e) =>
                                update(
                                    "proxy_idle_timeout_secs",
                                    parseInt(e.currentTarget.value) || 20,
                                )}
                        />
                    </div>
                    <div class="setting-row">
                        <strong>Upstream Idle Timeout</strong><input
                            type="number"
                            class="field"
                            min="1"
                            value={settings.upstream_idle_timeout_secs}
                            onchange={(e) =>
                                update(
                                    "upstream_idle_timeout_secs",
                                    parseInt(e.currentTarget.value) || 20,
                                )}
                        />
                    </div>
                    <label class="setting-row"
                        ><strong>Keepalive</strong><input
                            type="checkbox"
                            checked={settings.keepalive}
                            onchange={(e) =>
                                update(
                                    "keepalive",
                                    (e.target as HTMLInputElement).checked,
                                )}
                        /></label
                    >
                    <label class="setting-row"
                        ><strong>Capture HTTP Body</strong><input
                            type="checkbox"
                            checked={settings.capture_body}
                            onchange={(e) =>
                                update(
                                    "capture_body",
                                    (e.target as HTMLInputElement).checked,
                                )}
                        /></label
                    >
                    <div class="setting-row">
                        <strong>Max Body Bytes</strong><input
                            type="number"
                            class="field"
                            min="1"
                            value={settings.max_body_capture_size}
                            onchange={(e) =>
                                update(
                                    "max_body_capture_size",
                                    parseInt(e.currentTarget.value) ||
                                        2_097_152,
                                )}
                        />
                    </div>
                    <label class="setting-row"
                        ><strong>No-Cache Headers</strong><input
                            type="checkbox"
                            checked={settings.no_cache_enabled}
                            onchange={(e) =>
                                update(
                                    "no_cache_enabled",
                                    e.currentTarget.checked,
                                )}
                        /></label
                    >
                    <label class="setting-row"
                        ><strong>Network Throttle</strong><input
                            type="checkbox"
                            checked={settings.throttle_enabled}
                            onchange={(e) =>
                                update(
                                    "throttle_enabled",
                                    e.currentTarget.checked,
                                )}
                        /></label
                    >
                    <div class="setting-row">
                        <strong>Throttle Profile</strong><select
                            class="field"
                            value={settings.throttle_profile}
                            disabled={!settings.throttle_enabled}
                            onchange={(e) =>
                                update(
                                    "throttle_profile",
                                    e.currentTarget.value,
                                )}
                            ><option>No Limit</option><option>WiFi</option
                            ><option>4G/LTE</option><option>3G</option><option
                                >ISDN</option
                            ><option>56K Modem</option></select
                        >
                    </div>
                {:else if activeSection === "security"}
                    <h3 class="settings-heading">SSL / Security</h3>
                    <label class="setting-row"
                        ><strong>SSL/TLS MITM</strong><input
                            type="checkbox"
                            checked={settings.ssl_proxying_enabled}
                            onchange={(e) =>
                                update(
                                    "ssl_proxying_enabled",
                                    (e.target as HTMLInputElement).checked,
                                )}
                        /></label
                    >
                    <div class="setting-row">
                        <strong>macOS System Proxy</strong>
                        {#if systemProxy.managed}
                            <button
                                class="btn btn-sm"
                                onclick={restoreSystemProxy}
                                >Restore {systemProxy.managed.service}</button
                            >
                        {:else}
                            <span class="setting-inline-control">
                                <select
                                    class="field"
                                    aria-label="Network service"
                                    bind:value={selectedNetworkService}
                                    disabled={systemProxy.services.length === 0}
                                >
                                    {#each systemProxy.services as service}<option
                                            value={service}>{service}</option
                                        >{/each}
                                </select>
                                <button
                                    class="btn btn-sm"
                                    disabled={!selectedNetworkService}
                                    onclick={enableSystemProxy}>Enable</button
                                >
                            </span>
                        {/if}
                    </div>
                    <label class="setting-row"
                        ><strong>Auto-manage with proxy</strong>
                        <input
                            type="checkbox"
                            checked={settings.auto_set_system_proxy}
                            onchange={(e) =>
                                update(
                                    "auto_set_system_proxy",
                                    (e.target as HTMLInputElement).checked,
                                )}
                        /></label
                    >
                    <p class="setting-hint">
                        When on, starting capture sets the macOS HTTP/HTTPS proxy
                        for the primary network service (Wi-Fi/Ethernet) and
                        stopping restores it.
                    </p>
                    {#if systemProxyError}<div
                            class="settings-notice error"
                            role="alert"
                        >
                            {systemProxyError}
                        </div>{/if}
                    <div class="setting-row">
                        <strong>CA Certificate</strong>
                        <span class="ca-actions">
                            <button
                                class="btn btn-sm primary"
                                onclick={downloadCert}
                                >Download CA Certificate</button
                            >
                            <button
                                class="btn btn-sm"
                                onclick={trustCa}
                                disabled={trustingCa}
                                title="Add and trust the CA in the macOS System keychain (prompts for admin password)"
                                >Trust in Keychain</button
                            >
                        </span>
                    </div>
                    {#if certStatus}
                        <div class="setting-row">
                            <span></span>
                            <span class="text-muted" style="font-size:11px"
                                >{certStatus}</span
                            >
                        </div>
                    {/if}
                    <!-- Installation Guide -->
                    <button class="guide-toggle" onclick={toggleGuide}>
                        <span
                            class="guide-arrow"
                            class:expanded={showInstallGuide}>▶</span
                        >
                        Installation Guide
                    </button>
                    {#if showInstallGuide}
                        <div class="install-guide">
                            <p class="guide-desc">
                                Install the CA certificate on your device or OS
                                to trust HTTPS traffic intercepted by Qianlier.
                            </p>
                            <!-- macOS -->
                            <div class="platform-section">
                                <button
                                    class="platform-header"
                                    onclick={() => togglePlatform("macos")}
                                >
                                    <span
                                        class="platform-arrow"
                                        class:expanded={expandedPlatform ===
                                            "macos"}>▶</span
                                    >
                                    macOS
                                </button>
                                {#if expandedPlatform === "macos"}
                                    <div class="platform-body">
                                        <ol class="guide-steps">
                                            <li>
                                                Download the certificate, then <strong
                                                    >double-click</strong
                                                >
                                                the <code>.pem</code> file to
                                                open
                                                <strong>Keychain Access</strong
                                                >.
                                            </li>
                                            <li>
                                                Drag the certificate into the <strong
                                                    >System</strong
                                                > keychain (you may be prompted for
                                                your password).
                                            </li>
                                            <li>
                                                In Keychain Access, double-click
                                                the <strong>Qianlier CA</strong> certificate
                                                entry.
                                            </li>
                                            <li>
                                                Expand <strong>Trust</strong>
                                                and set
                                                <strong
                                                    >When using this certificate</strong
                                                >
                                                to
                                                <strong>Always Trust</strong>.
                                            </li>
                                        </ol>
                                        <div class="guide-cmd">
                                            sudo security add-trusted-cert -d -r
                                            trustRoot -k
                                            /Library/Keychains/System.keychain
                                            ~/Downloads/qianlier-ca.pem
                                        </div>
                                    </div>
                                {/if}
                            </div>
                            <!-- iOS / Android -->
                            <div class="platform-section">
                                <button
                                    class="platform-header"
                                    onclick={() => togglePlatform("ios")}
                                >
                                    <span
                                        class="platform-arrow"
                                        class:expanded={expandedPlatform ===
                                            "ios"}>▶</span
                                    >
                                    iOS / Android
                                </button>
                                {#if expandedPlatform === "ios"}
                                    <div class="platform-body">
                                        <ol class="guide-steps">
                                            <li>
                                                Start the proxy, then on your
                                                mobile device visit <code
                                                    >http://&lt;your-computer-ip&gt;:8080</code
                                                > to download the certificate.
                                            </li>
                                            <li>
                                                <strong>iOS:</strong> Settings → Profile
                                                Downloaded → Install. Then Settings
                                                → General → About → Certificate Trust
                                                Settings → enable Qianlier CA.
                                            </li>
                                            <li>
                                                <strong>Android:</strong> Settings
                                                → Security → Install from storage
                                                → select the downloaded certificate.
                                            </li>
                                        </ol>
                                    </div>
                                {/if}
                            </div>
                            <!-- Windows -->
                            <div class="platform-section">
                                <button
                                    class="platform-header"
                                    onclick={() => togglePlatform("windows")}
                                >
                                    <span
                                        class="platform-arrow"
                                        class:expanded={expandedPlatform ===
                                            "windows"}>▶</span
                                    >
                                    Windows
                                </button>
                                {#if expandedPlatform === "windows"}
                                    <div class="platform-body">
                                        <div class="guide-cmd">
                                            certutil -addstore Root
                                            qianlier-ca.pem
                                        </div>
                                    </div>
                                {/if}
                            </div>
                            <!-- Linux -->
                            <div class="platform-section">
                                <button
                                    class="platform-header"
                                    onclick={() => togglePlatform("linux")}
                                >
                                    <span
                                        class="platform-arrow"
                                        class:expanded={expandedPlatform ===
                                            "linux"}>▶</span
                                    >
                                    Linux
                                </button>
                                {#if expandedPlatform === "linux"}
                                    <div class="platform-body">
                                        <div class="guide-cmd">
                                            sudo cp qianlier-ca.pem
                                            /usr/local/share/ca-certificates/ &&
                                            sudo update-ca-certificates
                                        </div>
                                    </div>
                                {/if}
                            </div>
                        </div>
                    {/if}
                {:else if activeSection === "storage"}
                    <h3 class="settings-heading">Storage & Persistence</h3>
                    <label class="setting-row"
                        ><strong>Traffic storage</strong><input
                            type="checkbox"
                            checked={settings.storage_enabled}
                            onchange={(e) =>
                                update(
                                    "storage_enabled",
                                    (e.target as HTMLInputElement).checked,
                                )}
                        /></label
                    >
                    <label class="setting-row"
                        ><strong>Full body persistence</strong><input
                            type="checkbox"
                            checked={settings.full_persistence}
                            onchange={(e) =>
                                update(
                                    "full_persistence",
                                    (e.target as HTMLInputElement).checked,
                                )}
                        /></label
                    >
                    <label class="setting-row"
                        ><strong>Disk body cache (long sessions)</strong
                        ><input
                            type="checkbox"
                            checked={settings.body_spill_enabled}
                            onchange={(e) =>
                                update(
                                    "body_spill_enabled",
                                    (e.target as HTMLInputElement).checked,
                                )}
                        />
                        <small>
                            Keep older records browsable past the 256 MiB
                            in-memory window: summaries stay in memory and full
                            bodies are cached on disk (7-day retention), loaded
                            on demand when you open a record.
                        </small></label
                    >
                    <div class="setting-row">
                        <strong>Retention Days</strong><input
                            type="number"
                            class="field"
                            min="1"
                            value={settings.storage_retention_days}
                            disabled={!settings.storage_enabled}
                            onchange={(e) =>
                                update(
                                    "storage_retention_days",
                                    parseInt(e.currentTarget.value) || 7,
                                )}
                        />
                    </div>
                    <div class="setting-row">
                        <strong>Maximum Records</strong><input
                            type="number"
                            class="field"
                            min="1"
                            value={settings.storage_max_records}
                            disabled={!settings.storage_enabled}
                            onchange={(e) =>
                                update(
                                    "storage_max_records",
                                    parseInt(e.currentTarget.value) || 100_000,
                                )}
                        />
                    </div>
                {:else if activeSection === "rewrite"}
                    <h3 class="settings-heading">Rewrite Rules</h3>
                    <p class="settings-description">
                        Modify request/response on the fly by URL pattern
                        matching.
                    </p>
                    {#each rewriteRules as rule, i}
                        {@const action = rule.actions[0]}
                        <div class="settings-rule-editor">
                            <input
                                class="field rule-name"
                                aria-label="Rule name"
                                value={rule.name}
                                onchange={(e) =>
                                    updateRewriteRule(i, {
                                        name: e.currentTarget.value,
                                    })}
                            />
                            <input
                                class="field rule-pattern"
                                aria-label="URL pattern"
                                value={rule.url_pattern}
                                onchange={(e) =>
                                    updateRewriteRule(i, {
                                        url_pattern: e.currentTarget.value,
                                    })}
                            />
                            <select
                                class="field"
                                aria-label="HTTP method"
                                value={rule.method ?? ""}
                                onchange={(e) =>
                                    updateRewriteRule(i, {
                                        method:
                                            e.currentTarget.value || undefined,
                                    })}
                            >
                                <option value="">Any method</option><option
                                    >GET</option
                                ><option>POST</option><option>PUT</option
                                ><option>PATCH</option><option>DELETE</option>
                            </select>
                            <label class="rule-enabled"
                                ><input
                                    type="checkbox"
                                    checked={rule.enabled}
                                    onchange={(e) =>
                                        updateRewriteRule(i, {
                                            enabled: e.currentTarget.checked,
                                        })}
                                /> Enabled</label
                            >
                            <button
                                class="small-icon-button danger"
                                aria-label="Remove rewrite rule"
                                title="Remove rule"
                                onclick={() => removeRewriteRule(i)}>×</button
                            >
                            <div class="rule-action-editor">
                                <select
                                    class="field"
                                    aria-label="Rewrite action"
                                    value={action?.type ?? "set_header"}
                                    onchange={(e) =>
                                        replaceRewriteAction(
                                            i,
                                            e.currentTarget
                                                .value as RewriteAction["type"],
                                        )}
                                >
                                    <option value="set_header"
                                        >Set header</option
                                    ><option value="remove_header"
                                        >Remove header</option
                                    ><option value="set_url">Set URL</option
                                    ><option value="set_body">Set body</option
                                    ><option value="set_status"
                                        >Set status</option
                                    ><option value="set_query">Set query</option
                                    ><option value="remove_query"
                                        >Remove query</option
                                    >
                                </select>
                                {#if action?.type === "set_header"}
                                    <input
                                        class="field"
                                        aria-label="Header name"
                                        value={action.name}
                                        onchange={(e) =>
                                            updateRewriteAction(i, {
                                                ...action,
                                                name: e.currentTarget.value,
                                            })}
                                    />
                                    <input
                                        class="field"
                                        aria-label="Header value"
                                        value={action.value}
                                        onchange={(e) =>
                                            updateRewriteAction(i, {
                                                ...action,
                                                value: e.currentTarget.value,
                                            })}
                                    />
                                {:else if action?.type === "remove_header"}
                                    <input
                                        class="field"
                                        aria-label="Header name"
                                        value={action.name}
                                        onchange={(e) =>
                                            updateRewriteAction(i, {
                                                ...action,
                                                name: e.currentTarget.value,
                                            })}
                                    />
                                {:else if action?.type === "set_url"}
                                    <input
                                        class="field"
                                        aria-label="Replacement URL"
                                        value={action.url}
                                        onchange={(e) =>
                                            updateRewriteAction(i, {
                                                ...action,
                                                url: e.currentTarget.value,
                                            })}
                                    />
                                {:else if action?.type === "set_body"}
                                    <input
                                        class="field"
                                        aria-label="Replacement body"
                                        value={action.body}
                                        onchange={(e) =>
                                            updateRewriteAction(i, {
                                                ...action,
                                                body: e.currentTarget.value,
                                            })}
                                    />
                                {:else if action?.type === "set_status"}
                                    <input
                                        class="field"
                                        type="number"
                                        min="100"
                                        max="599"
                                        aria-label="Status code"
                                        value={action.code}
                                        onchange={(e) =>
                                            updateRewriteAction(i, {
                                                ...action,
                                                code: Number(
                                                    e.currentTarget.value,
                                                ),
                                            })}
                                    />
                                {:else if action?.type === "set_query"}
                                    <input
                                        class="field"
                                        aria-label="Query key"
                                        value={action.key}
                                        onchange={(e) =>
                                            updateRewriteAction(i, {
                                                ...action,
                                                key: e.currentTarget.value,
                                            })}
                                    />
                                    <input
                                        class="field"
                                        aria-label="Query value"
                                        value={action.value}
                                        onchange={(e) =>
                                            updateRewriteAction(i, {
                                                ...action,
                                                value: e.currentTarget.value,
                                            })}
                                    />
                                {:else if action?.type === "remove_query"}
                                    <input
                                        class="field"
                                        aria-label="Query key"
                                        value={action.key}
                                        onchange={(e) =>
                                            updateRewriteAction(i, {
                                                ...action,
                                                key: e.currentTarget.value,
                                            })}
                                    />
                                {/if}
                            </div>
                        </div>
                    {/each}
                    {#if rewriteRules.length === 0}
                        <div class="settings-empty">
                            No rewrite rules configured.
                        </div>
                    {/if}
                    <button class="btn btn-sm add-rule" onclick={addRewriteRule}
                        >+ Add Rule</button
                    >
                {:else if activeSection === "breakpoint"}
                    <h3 class="settings-heading">Breakpoint Rules</h3>
                    <label class="setting-row"
                        ><strong>Breakpoints</strong><input
                            type="checkbox"
                            checked={settings.breakpoints_enabled}
                            onchange={(e) =>
                                update(
                                    "breakpoints_enabled",
                                    e.currentTarget.checked,
                                )}
                        /></label
                    >
                    <p class="settings-description">
                        Pause matching requests or responses for inspection
                        before forwarding.
                    </p>
                    {#each breakpointRules as rule, i}
                        <div class="settings-rule-editor">
                            <input
                                class="field rule-name"
                                aria-label="Rule name"
                                value={rule.name}
                                onchange={(e) =>
                                    updateBreakpointRule(i, {
                                        name: e.currentTarget.value,
                                    })}
                            />
                            <input
                                class="field rule-pattern"
                                aria-label="URL pattern"
                                value={rule.url_pattern}
                                onchange={(e) =>
                                    updateBreakpointRule(i, {
                                        url_pattern: e.currentTarget.value,
                                    })}
                            />
                            <select
                                class="field"
                                aria-label="Breakpoint phase"
                                value={rule.phase}
                                onchange={(e) =>
                                    updateBreakpointRule(i, {
                                        phase: e.currentTarget
                                            .value as BreakpointRule["phase"],
                                    })}
                                ><option value="request">Request</option><option
                                    value="response">Response</option
                                ></select
                            >
                            <label class="rule-enabled"
                                ><input
                                    type="checkbox"
                                    checked={rule.enabled}
                                    onchange={(e) =>
                                        updateBreakpointRule(i, {
                                            enabled: e.currentTarget.checked,
                                        })}
                                /> Enabled</label
                            >
                            <button
                                class="small-icon-button danger"
                                aria-label="Remove breakpoint rule"
                                title="Remove rule"
                                onclick={() => removeBreakpointRule(i)}
                                >×</button
                            >
                        </div>
                    {/each}
                    {#if breakpointRules.length === 0}
                        <div class="settings-empty">
                            No breakpoint rules configured.
                        </div>
                    {/if}
                    <button
                        class="btn btn-sm add-rule"
                        onclick={addBreakpointRule}>+ Add Rule</button
                    >
                {:else if activeSection === "map"}
                    <h3 class="settings-heading">Map Local / Remote</h3>
                    <p class="settings-description">
                        Redirect matching requests to local files or remote
                        servers.
                    </p>
                    {#each mapRules as rule, i}
                        <div class="settings-rule-editor map-rule">
                            <input
                                class="field rule-name"
                                aria-label="Rule name"
                                value={rule.name}
                                onchange={(e) =>
                                    updateMapRule(i, {
                                        name: e.currentTarget.value,
                                    })}
                            />
                            <input
                                class="field rule-pattern"
                                aria-label="URL pattern"
                                value={rule.url_pattern}
                                onchange={(e) =>
                                    updateMapRule(i, {
                                        url_pattern: e.currentTarget.value,
                                    })}
                            />
                            <select
                                class="field"
                                aria-label="Map type"
                                value={rule.type}
                                onchange={(e) =>
                                    updateMapRule(i, {
                                        type: e.currentTarget
                                            .value as MapRule["type"],
                                    })}
                                ><option value="local">Local</option><option
                                    value="remote">Remote</option
                                ></select
                            >
                            <label class="rule-enabled"
                                ><input
                                    type="checkbox"
                                    checked={rule.enabled}
                                    onchange={(e) =>
                                        updateMapRule(i, {
                                            enabled: e.currentTarget.checked,
                                        })}
                                /> Enabled</label
                            >
                            <button
                                class="small-icon-button danger"
                                aria-label="Remove map rule"
                                title="Remove rule"
                                onclick={() => removeMapRule(i)}>×</button
                            >
                            <input
                                class="field rule-target"
                                aria-label="Map target"
                                value={rule.target}
                                onchange={(e) =>
                                    updateMapRule(i, {
                                        target: e.currentTarget.value,
                                    })}
                            />
                        </div>
                    {/each}
                    {#if mapRules.length === 0}
                        <div class="settings-empty">
                            No map rules configured.
                        </div>
                    {/if}
                    <button class="btn btn-sm add-rule" onclick={addMapRule}
                        >+ Add Rule</button
                    >
                {:else if activeSection === "dns"}
                    <h3 class="settings-heading">DNS Spoofing</h3>
                    <p class="settings-description">
                        Resolve matching hosts to a fixed IP address (supports
                        *, ^...$ and substring patterns). Applies to requests
                        going through the proxy.
                    </p>
                    {#each dnsRules as rule, i}
                        <div class="settings-rule-editor map-rule">
                            <input
                                class="field rule-name"
                                aria-label="Rule name"
                                value={rule.name}
                                onchange={(e) =>
                                    updateDnsRule(i, {
                                        name: e.currentTarget.value,
                                    })}
                            />
                            <input
                                class="field rule-pattern"
                                aria-label="Host pattern"
                                placeholder="host pattern"
                                value={rule.host_pattern}
                                onchange={(e) =>
                                    updateDnsRule(i, {
                                        host_pattern: e.currentTarget.value,
                                    })}
                            />
                            <input
                                class="field rule-target"
                                aria-label="Target IP"
                                placeholder="target IP"
                                value={rule.target_ip}
                                onchange={(e) =>
                                    updateDnsRule(i, {
                                        target_ip: e.currentTarget.value,
                                    })}
                            />
                            <label class="rule-enabled"
                                ><input
                                    type="checkbox"
                                    checked={rule.enabled}
                                    onchange={(e) =>
                                        updateDnsRule(i, {
                                            enabled: e.currentTarget.checked,
                                        })}
                                /> Enabled</label
                            >
                            <button
                                class="small-icon-button danger"
                                aria-label="Remove DNS rule"
                                title="Remove rule"
                                onclick={() => removeDnsRule(i)}>×</button
                            >
                        </div>
                    {/each}
                    {#if dnsRules.length === 0}
                        <div class="settings-empty">
                            No DNS spoofing rules configured.
                        </div>
                    {/if}
                    <button class="btn btn-sm add-rule" onclick={addDnsRule}
                        >+ Add Rule</button
                    >
                {:else if activeSection === "about"}
                    <h3 class="settings-heading">About</h3>
                    <div class="setting-row">
                        <strong>Application</strong><span
                            >Qianlier — Traffic Inspector</span
                        >
                    </div>
                    <div class="setting-row">
                        <strong>Version</strong><span>0.0.1</span>
                    </div>
                    <div class="setting-row">
                        <strong>Runtime</strong><span>Tauri 2.x + Svelte 5</span
                        >
                    </div>
                {/if}
            </div>
        </div>
    </section>
</div>

<style>
    .ca-actions {
        display: inline-flex;
        gap: 8px;
    }
    .guide-toggle {
        display: flex;
        align-items: center;
        gap: 6px;
        width: 100%;
        height: 28px;
        margin-top: 8px;
        border: 0;
        border-radius: var(--radius);
        background: transparent;
        color: var(--text-muted);
        font-size: 11px;
        cursor: pointer;
        padding: 0 8px;
    }
    .guide-toggle:hover {
        background: var(--panel-soft);
        color: var(--text);
    }
    .guide-arrow {
        display: inline-block;
        font-size: 10px;
        transition: transform 0.15s ease;
    }
    .guide-arrow.expanded {
        transform: rotate(90deg);
    }
    .install-guide {
        padding: 8px 0;
    }
    .guide-desc {
        color: var(--text-muted);
        font-size: 11px;
        margin-bottom: 8px;
        padding: 0 0 6px;
        border-bottom: 1px solid var(--border-soft);
    }
    .platform-section {
        margin-bottom: 2px;
    }
    .platform-header {
        display: flex;
        align-items: center;
        gap: 6px;
        width: 100%;
        height: 26px;
        border: 0;
        border-radius: var(--radius-sm);
        background: transparent;
        color: var(--text-muted);
        font-size: 11px;
        cursor: pointer;
        padding: 0 8px;
    }
    .platform-header:hover {
        background: var(--panel-soft);
        color: var(--text);
    }
    .platform-arrow {
        display: inline-block;
        font-size: 9px;
        transition: transform 0.15s ease;
    }
    .platform-arrow.expanded {
        transform: rotate(90deg);
    }
    .platform-body {
        padding: 6px 0 10px 20px;
    }
    .guide-steps {
        margin: 0;
        padding: 0 0 0 16px;
        font-size: 11px;
        color: var(--text-muted);
        line-height: 1.65;
    }
    .guide-steps li {
        margin-bottom: 4px;
    }
    .guide-steps code {
        font-family: var(--mono);
        font-size: 10px;
        background: var(--panel-raised);
        padding: 1px 5px;
        border-radius: 3px;
        color: var(--text);
    }
    .guide-steps strong {
        color: var(--text);
    }
    .guide-cmd {
        margin-top: 6px;
        padding: 7px 10px;
        font-family: var(--mono);
        font-size: 10px;
        background: var(--panel-raised);
        border: 1px solid var(--border-soft);
        border-radius: var(--radius-sm);
        color: var(--text);
        overflow-x: auto;
        white-space: nowrap;
    }
</style>
