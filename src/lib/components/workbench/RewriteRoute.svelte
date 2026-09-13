<script lang="ts">
    import { onDestroy } from "svelte";
    import { settingsStore } from "$lib/stores/settingsStore";
    import { i18n } from "$lib/i18n/index.svelte";
    import { toast } from "$lib/stores/toast.svelte";
    import { confirmDialog } from "$lib/stores/confirm.svelte";
    import type {
        DnsSpoofRule,
        MapRule,
        RewriteAction,
        RewriteRule,
    } from "$lib/types/settings";

    type RuleKind = "map-remote" | "map-local" | "rewrite" | "dns" | "throttle";
    type FilterKey = "all" | Exclude<RuleKind, "throttle"> | "throttle";

    interface UnifiedRow {
        id: string;
        kind: RuleKind;
        name: string;
        enabled: boolean;
        detail: string;
    }

    let mapRules = $state<MapRule[]>([]);
    let rewriteRules = $state<RewriteRule[]>([]);
    let dnsRules = $state<DnsSpoofRule[]>([]);
    let filter = $state<FilterKey>("all");

    const unsub = settingsStore.subscribe((s) => {
        mapRules = s.settings.map_rules ?? [];
        rewriteRules = s.settings.rewrite_rules ?? [];
        dnsRules = s.settings.dns_spoof_rules ?? [];
    });
    onDestroy(unsub);

    const patch = (p: Partial<import("$lib/types/settings").DaoSettings>) =>
        settingsStore.getState().updateSettings(p);

    const filters: FilterKey[] = [
        "all",
        "map-remote",
        "map-local",
        "rewrite",
        "dns",
        "throttle",
    ];

    const filterLabel: Record<FilterKey, string> = {
        all: "common.all",
        "map-remote": "rw.type.mapRemote",
        "map-local": "rw.type.mapLocal",
        rewrite: "rw.type.rewrite",
        dns: "rw.type.dns",
        throttle: "rw.type.throttle",
    };

    let rows = $derived.by<UnifiedRow[]>(() => {
        const out: UnifiedRow[] = [];
        for (const r of mapRules) {
            out.push({
                id: `map:${r.id}`,
                kind: r.type === "remote" ? "map-remote" : "map-local",
                name: r.name,
                enabled: r.enabled,
                detail: `${r.url_pattern} → ${r.target}`,
            });
        }
        for (const r of rewriteRules) {
            out.push({
                id: `rw:${r.id}`,
                kind: "rewrite",
                name: r.name,
                enabled: r.enabled,
                detail: r.actions
                    .map((a) => describeAction(a))
                    .join("; "),
            });
        }
        for (const r of dnsRules) {
            out.push({
                id: `dns:${r.id}`,
                kind: "dns",
                name: r.name,
                enabled: r.enabled,
                detail: `${r.host_pattern} → ${r.target_ip}`,
            });
        }
        return out;
    });

    let visible = $derived(
        filter === "all" ? rows : rows.filter((r) => r.kind === filter),
    );
    let activeCount = $derived(
        mapRules.filter((r) => r.enabled).length +
            rewriteRules.filter((r) => r.enabled).length +
            dnsRules.filter((r) => r.enabled).length,
    );
    let totalCount = $derived(
        mapRules.length + rewriteRules.length + dnsRules.length,
    );

    function describeAction(a: RewriteAction): string {
        switch (a.type) {
            case "set_header":
                return `${a.name}: ${a.value}`;
            case "remove_header":
                return `remove ${a.name}`;
            case "set_url":
                return `url → ${a.url}`;
            case "set_body":
                return "set body";
            case "set_status":
                return `status ${a.code}`;
            case "set_query":
                return `${a.key}=${a.value}`;
            case "remove_query":
                return `remove ${a.key}`;
        }
    }

    function kindLabel(k: RuleKind): string {
        switch (k) {
            case "map-remote":
                return i18n.t("rw.type.mapRemote");
            case "map-local":
                return i18n.t("rw.type.mapLocal");
            case "rewrite":
                return i18n.t("rw.type.rewrite");
            case "dns":
                return i18n.t("rw.type.dns");
            case "throttle":
                return i18n.t("rw.type.throttle");
        }
    }

    // ── editor ──────────────────────────────────────────────────────────
    let editorOpen = $state(false);
    let editorKind = $state<RuleKind>("map-remote");
    let editId = $state<string | null>(null);
    let fName = $state("");
    let fFrom = $state("");
    let fTo = $state("");
    let fHost = $state("");
    let fIp = $state("");
    let fEnabled = $state(true);
    // rewrite action pairs (set_header name/value)
    let pairs = $state<{ name: string; value: string }[]>([]);

    function reset() {
        fName = "";
        fFrom = "";
        fTo = "";
        fHost = "";
        fIp = "";
        fEnabled = true;
        pairs = [{ name: "", value: "" }];
    }

    function openNew(kind: RuleKind = "map-remote") {
        if (kind === "throttle") {
            toast(i18n.t("rw.unsupportedHint"));
            return;
        }
        editId = null;
        editorKind = kind;
        reset();
        editorOpen = true;
    }

    function openRow(row: UnifiedRow) {
        const [bucket, id] = row.id.split(":");
        editId = id;
        editorKind = row.kind;
        reset();
        if (bucket === "map") {
            const r = mapRules.find((x) => x.id === id);
            if (r) {
                fName = r.name;
                fFrom = r.url_pattern;
                fTo = r.target;
                fEnabled = r.enabled;
            }
        } else if (bucket === "rw") {
            const r = rewriteRules.find((x) => x.id === id);
            if (r) {
                fName = r.name;
                fFrom = r.url_pattern;
                fEnabled = r.enabled;
                pairs = r.actions
                    .filter(
                        (a): a is Extract<RewriteAction, { type: "set_header" }> =>
                            a.type === "set_header",
                    )
                    .map((a) => ({ name: a.name, value: a.value }));
                if (pairs.length === 0) pairs = [{ name: "", value: "" }];
            }
        } else if (bucket === "dns") {
            const r = dnsRules.find((x) => x.id === id);
            if (r) {
                fName = r.name;
                fHost = r.host_pattern;
                fIp = r.target_ip;
                fEnabled = r.enabled;
            }
        }
        editorOpen = true;
    }

    async function save() {
        const name = fName.trim() || fFrom || fHost || "rule";
        if (editorKind === "map-remote" || editorKind === "map-local") {
            if (!fFrom.trim() || !fTo.trim()) {
                toast(i18n.t("rw.errFromTo"));
                return;
            }
            const rule: MapRule = {
                id: editId ?? crypto.randomUUID(),
                name,
                url_pattern: fFrom.trim(),
                type: editorKind === "map-local" ? "local" : "remote",
                target: fTo.trim(),
                enabled: fEnabled,
            };
            const next = editId
                ? mapRules.map((r) => (r.id === editId ? rule : r))
                : [...mapRules, rule];
            await patch({ map_rules: next });
        } else if (editorKind === "rewrite") {
            if (!fFrom.trim()) {
                toast(i18n.t("rw.errFromTo"));
                return;
            }
            const actions: RewriteAction[] = pairs
                .filter((p) => p.name.trim())
                .map((p) => ({
                    type: "set_header" as const,
                    name: p.name.trim(),
                    value: p.value,
                }));
            const rule: RewriteRule = {
                id: editId ?? crypto.randomUUID(),
                name,
                url_pattern: fFrom.trim(),
                actions,
                enabled: fEnabled,
            };
            const next = editId
                ? rewriteRules.map((r) => (r.id === editId ? rule : r))
                : [...rewriteRules, rule];
            await patch({ rewrite_rules: next });
        } else if (editorKind === "dns") {
            if (!fHost.trim() || !fIp.trim()) {
                toast(i18n.t("rw.errFromTo"));
                return;
            }
            const rule: DnsSpoofRule = {
                id: editId ?? crypto.randomUUID(),
                name,
                host_pattern: fHost.trim(),
                target_ip: fIp.trim(),
                enabled: fEnabled,
            };
            const next = editId
                ? dnsRules.map((r) => (r.id === editId ? rule : r))
                : [...dnsRules, rule];
            await patch({ dns_spoof_rules: next });
        }
        toast(i18n.t("rw.saved"));
        editorOpen = false;
    }

    async function removeRow(row: UnifiedRow) {
        const ok = await confirmDialog({
            title: i18n.t("rw.delTitle"),
            message: row.name,
            confirmText: i18n.t("common.delete"),
        });
        if (!ok) return;
        const [bucket, id] = row.id.split(":");
        if (bucket === "map")
            await patch({ map_rules: mapRules.filter((r) => r.id !== id) });
        else if (bucket === "rw")
            await patch({
                rewrite_rules: rewriteRules.filter((r) => r.id !== id),
            });
        else if (bucket === "dns")
            await patch({ dns_spoof_rules: dnsRules.filter((r) => r.id !== id) });
        toast(i18n.t("rw.deleted"));
    }

    async function toggleRow(row: UnifiedRow) {
        const [bucket, id] = row.id.split(":");
        if (bucket === "map")
            await patch({
                map_rules: mapRules.map((r) =>
                    r.id === id ? { ...r, enabled: !r.enabled } : r,
                ),
            });
        else if (bucket === "rw")
            await patch({
                rewrite_rules: rewriteRules.map((r) =>
                    r.id === id ? { ...r, enabled: !r.enabled } : r,
                ),
            });
        else if (bucket === "dns")
            await patch({
                dns_spoof_rules: dnsRules.map((r) =>
                    r.id === id ? { ...r, enabled: !r.enabled } : r,
                ),
            });
    }
</script>

<div class="page">
    <div class="page-head">
        <div>
            <h1>{i18n.t("rw.title")}</h1>
            <p>{i18n.t("rw.subtitle")}</p>
        </div>
        <div class="head-actions">
            <button class="tbtn primary" onclick={() => openNew("map-remote")}>
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                    <path d="M12 5v14M5 12h14" />
                </svg>
                <span class="lbl">{i18n.t("rw.new")}</span>
            </button>
        </div>
    </div>

    <div class="page-body narrow">
        <div class="panel" style="margin-bottom:16px">
            <div class="panel-head">
                <h2>{i18n.t("rw.pipeline")}</h2>
                <span class="sub">{i18n.t("rw.pipelineHint")}</span>
            </div>
            <div style="padding:12px 16px">
                <div class="pipeline">
                    <span class="step">{i18n.t("rw.stage.bp")}</span>
                    <span class="arr">→</span>
                    <span class="step active"><b>{i18n.t("rw.type.mapRemote")}</b></span>
                    <span class="arr">→</span>
                    <span class="step active"><b>{i18n.t("rw.type.mapLocal")}</b></span>
                    <span class="arr">→</span>
                    <span class="step active"><b>{i18n.t("rw.type.rewrite")}</b></span>
                    <span class="arr">→</span>
                    <span class="step active"><b>{i18n.t("rw.type.dns")}</b></span>
                    <span class="arr">→</span>
                    <span class="step" title={i18n.t("rw.unsupportedHint")}>
                        {i18n.t("rw.type.throttle")}
                    </span>
                </div>
            </div>
        </div>

        <div class="panel">
            <div class="panel-head">
                <h2>{i18n.t("rw.rules")}</h2>
                <span class="count-pill">{totalCount}</span>
                <div class="head-actions">
                    <div class="type-filters">
                        {#each filters as f (f)}
                            <button
                                class="chip"
                                class:active={filter === f}
                                onclick={() => (filter = f)}
                            >
                                {i18n.t(filterLabel[f])}
                            </button>
                        {/each}
                    </div>
                </div>
            </div>
            <table class="data">
                <thead>
                    <tr>
                        <th style="width:46px"></th>
                        <th style="width:128px">{i18n.t("common.type")}</th>
                        <th>{i18n.t("common.name")}</th>
                        <th>{i18n.t("rw.rules")}</th>
                        <th style="width:84px">{i18n.t("common.actions")}</th>
                    </tr>
                </thead>
                <tbody>
                    {#each visible as row (row.id)}
                        <tr>
                            <td>
                                <label class="switch toggle-mini">
                                    <input
                                        type="checkbox"
                                        checked={row.enabled}
                                        onchange={() => toggleRow(row)}
                                    />
                                    <span class="track"></span>
                                </label>
                            </td>
                            <td><span class="badge">{kindLabel(row.kind)}</span></td>
                            <td>{row.name}</td>
                            <td>
                                <span class="map-flow">
                                    <span class="from">{row.detail}</span>
                                </span>
                            </td>
                            <td>
                                <div class="row-actions">
                                    <button
                                        class="hbtn"
                                        aria-label="Edit"
                                        onclick={() => openRow(row)}
                                    >
                                        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                                            <path d="M4 20h4L18.5 9.5a2.1 2.1 0 0 0-3-3L5 17z" />
                                        </svg>
                                    </button>
                                    <button
                                        class="hbtn"
                                        aria-label="Delete"
                                        onclick={() => removeRow(row)}
                                    >
                                        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                                            <path d="M5 7h14M9 7V5h6v2M6.5 7l1 13h9l1-13" />
                                        </svg>
                                    </button>
                                </div>
                            </td>
                        </tr>
                    {/each}
                    {#if visible.length === 0}
                        <tr>
                            <td colspan="5" class="empty-state" style="border:0">
                                <p>{i18n.t("rw.empty")}</p>
                            </td>
                        </tr>
                    {/if}
                </tbody>
            </table>
        </div>
    </div>
</div>

{#if editorOpen}
    <!-- svelte-ignore a11y_no_static_element_interactions -->
    <div
        class="backdrop"
        role="presentation"
        onmousedown={(e) => e.target === e.currentTarget && (editorOpen = false)}
    >
        <div class="modal" role="dialog" aria-modal="true">
            <div class="modal-head">
                <h3>{editId ? i18n.t("rw.editTitle") : i18n.t("rw.newTitle")}</h3>
                <button class="hbtn" aria-label="Close" onclick={() => (editorOpen = false)}>
                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                        <path d="M6 6l12 12M18 6 6 18" />
                    </svg>
                </button>
            </div>
            <div class="modal-body">
                <div class="type-grid">
                    {#each ["map-remote", "map-local", "rewrite", "dns"] as k (k)}
                        <button
                            type="button"
                            class="type-card"
                            class:active={editorKind === k}
                            onclick={() => (editorKind = k as RuleKind)}
                        >
                            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                                {#if k === "map-remote"}
                                    <path d="M4 12h13M13 7l5 5-5 5" />
                                {:else if k === "map-local"}
                                    <path d="M4 5h16v14H4zM4 9h16" />
                                {:else if k === "rewrite"}
                                    <path d="M4 7h13M4 12h9M4 17h13M17 4l3 3-3 3" />
                                {:else}
                                    <circle cx="12" cy="12" r="8" />
                                    <path d="M4 12h16M12 4c2.5 2.3 2.5 13.7 0 16M12 4c-2.5 2.3-2.5 13.7 0 16" />
                                {/if}
                            </svg>
                            <span>{kindLabel(k as RuleKind)}</span>
                        </button>
                    {/each}
                </div>

                <div class="field">
                    <label for="rw-name">{i18n.t("rw.f.name")}</label>
                    <input id="rw-name" type="text" bind:value={fName} />
                </div>

                {#if editorKind === "map-remote" || editorKind === "map-local"}
                    <div class="field">
                        <label for="rw-from">{i18n.t("rw.f.match")}</label>
                        <input
                            id="rw-from"
                            type="text"
                            bind:value={fFrom}
                            placeholder="https://api.example.dev/v1/*"
                        />
                    </div>
                    <div class="field">
                        <label for="rw-to">
                            {editorKind === "map-local"
                                ? i18n.t("rw.f.localTo")
                                : i18n.t("rw.f.remoteTo")}
                        </label>
                        <input id="rw-to" type="text" bind:value={fTo} />
                    </div>
                {:else if editorKind === "rewrite"}
                    <div class="field">
                        <label for="rw-rfrom">{i18n.t("rw.f.match")}</label>
                        <input id="rw-rfrom" type="text" bind:value={fFrom} placeholder="*/api/*" />
                    </div>
                    <span
                        class="kv-caption"
                        style="font-size:11.5px;color:var(--muted);display:block;margin-bottom:6px"
                    >
                        {i18n.t("rw.f.findReplace")}
                    </span>
                    <div class="kv-editor">
                        {#each pairs as pair, i (i)}
                            <div class="kr">
                                <input
                                    type="text"
                                    placeholder="Header name"
                                    bind:value={pair.name}
                                />
                                <input type="text" placeholder="Value" bind:value={pair.value} />
                                <button
                                    type="button"
                                    class="kdel"
                                    aria-label="Remove"
                                    onclick={() => pairs = pairs.filter((_, j) => j !== i)}
                                >
                                    ×
                                </button>
                            </div>
                        {/each}
                    </div>
                    <button
                        type="button"
                        class="kv-add"
                        onclick={() => (pairs = [...pairs, { name: "", value: "" }])}
                    >
                        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                            <path d="M12 5v14M5 12h14" />
                        </svg>
                        <span>{i18n.t("rw.f.addPair")}</span>
                    </button>
                {:else if editorKind === "dns"}
                    <div class="form-grid">
                        <label for="rw-host">{i18n.t("rw.f.host")}</label>
                        <input id="rw-host" type="text" bind:value={fHost} placeholder="api.example.dev" />
                        <label for="rw-ip">IP</label>
                        <input id="rw-ip" type="text" bind:value={fIp} placeholder="127.0.0.1" />
                    </div>
                {/if}

                <label class="check-row">
                    <input type="checkbox" bind:checked={fEnabled} />
                    <span>{i18n.t("rw.f.enabled")}</span>
                </label>
            </div>
            <div class="modal-foot">
                {#if editId}
                    <button
                        class="tbtn danger"
                        onclick={() => {
                            const row = rows.find((r) => r.id.endsWith(`:${editId}`));
                            if (row) void removeRow(row).then(() => (editorOpen = false));
                        }}
                    >
                        {i18n.t("common.delete")}
                    </button>
                {/if}
                <button class="tbtn" onclick={() => (editorOpen = false)}>
                    {i18n.t("common.cancel")}
                </button>
                <button class="tbtn primary" onclick={save}>
                    {i18n.t("common.save")}
                </button>
            </div>
        </div>
    </div>
{/if}
