<script lang="ts">
    import { onDestroy, onMount } from "svelte";
    import { listen, type UnlistenFn } from "@tauri-apps/api/event";
    import { invoke, isTauri } from "@tauri-apps/api/core";
    import { settingsStore } from "$lib/stores/settingsStore";
    import { i18n } from "$lib/i18n/index.svelte";
    import { toast } from "$lib/stores/toast.svelte";
    import { confirmDialog } from "$lib/stores/confirm.svelte";
    import type {
        BreakpointPhase,
        BreakpointRule,
        DaoSettings,
    } from "$lib/types/settings";
    import type { BreakpointHit } from "$lib/types/traffic";

    interface PendingHit {
        id: string;
        method: string;
        url: string;
        phase: BreakpointPhase;
    }

    let rules = $state<BreakpointRule[]>(
        settingsStore.getState().settings.breakpoint_rules ?? [],
    );
    let breakpointsEnabled = $state(
        !!settingsStore.getState().settings.breakpoints_enabled,
    );
    let search = $state("");
    let pending = $state<PendingHit[]>([]);
    let editorOpen = $state(false);
    let editing = $state<BreakpointRule | null>(null);

    // editor form
    let fName = $state("");
    let fUrl = $state("");
    let fMethod = $state("ANY");
    let fMode = $state<"wildcard" | "regex">("wildcard");
    let fPhase = $state<BreakpointPhase>("request");
    let fBodyCond = $state("");
    let fAutoAbort = $state(false);

    const unsub = settingsStore.subscribe((s) => {
        rules = s.settings.breakpoint_rules ?? [];
        breakpointsEnabled = !!s.settings.breakpoints_enabled;
    });

    let unlistenHit: UnlistenFn | undefined;
    onMount(() => {
        // Browser-preview fixture: one waiting POST hit (breakpoints.html).
        if (!isTauri()) {
            pending = [
                {
                    id: "preview-hit-1",
                    method: "POST",
                    url: "api.linear.app/graphql",
                    phase: "request",
                },
            ];
            return;
        }
        void listen<BreakpointHit>("breakpoint-hit", (ev) => {
            const h = ev.payload;
            pending = [
                ...pending,
                {
                    id: h.id,
                    method: h.message.method ?? "",
                    url: h.message.url ?? "",
                    phase: (h.phase as BreakpointPhase) ?? "request",
                },
            ];
        }).then((u) => (unlistenHit = u));
    });
    onDestroy(() => {
        unsub();
        unlistenHit?.();
    });

    const preview = !isTauri();
    const methods = ["ANY", "GET", "POST", "PUT", "PATCH", "DELETE"];
    const filtered = $derived(
        rules.filter((r) => {
            const q = search.trim().toLowerCase();
            if (!q) return true;
            return (
                r.name.toLowerCase().includes(q) ||
                r.url_pattern.toLowerCase().includes(q) ||
                (r.method ?? "").toLowerCase().includes(q)
            );
        }),
    );
    const enabledCount = $derived(rules.filter((r) => r.enabled).length);
    // Lifetime hits come from fixture/real counters; the design's "today"
    // aggregate and average hold time are preview-only constants.
    const todayHits = $derived(
        preview ? 12 : rules.reduce((sum, r) => sum + (r.hits ?? 0), 0),
    );
    const avgHold = $derived(preview ? "8.4s" : "—");

    async function patch(partial: Partial<DaoSettings>) {
        await settingsStore.getState().updateSettings(partial);
    }

    async function toggleEnabled(rule: BreakpointRule) {
        const next = rules.map((r) =>
            r.id === rule.id ? { ...r, enabled: !r.enabled } : r,
        );
        await patch({ breakpoint_rules: next });
        toast(
            next.find((r) => r.id === rule.id)?.enabled
                ? i18n.t("bp.enabled")
                : i18n.t("bp.disabled"),
        );
    }

    function openNew() {
        editing = null;
        fName = "";
        fUrl = "";
        fMethod = "ANY";
        fMode = "wildcard";
        fPhase = "request";
        fBodyCond = "";
        fAutoAbort = false;
        editorOpen = true;
    }

    function openEdit(rule: BreakpointRule) {
        editing = rule;
        fName = rule.name;
        fUrl = rule.url_pattern === "*" ? "" : rule.url_pattern;
        fMethod = rule.method ?? "ANY";
        fMode = rule.match_mode ?? "wildcard";
        fPhase = rule.phase;
        fBodyCond = rule.body_condition ?? "";
        fAutoAbort = rule.auto_abort ?? false;
        editorOpen = true;
    }

    async function save() {
        const url = fUrl.trim() || "*";
        if (!fName.trim()) return;
        const base: BreakpointRule = {
            id: editing?.id ?? crypto.randomUUID(),
            name: fName.trim(),
            url_pattern: url,
            method: fMethod === "ANY" ? undefined : fMethod,
            match_mode: fMode,
            phase: fPhase,
            body_condition: fBodyCond.trim() || undefined,
            auto_abort: fAutoAbort,
            enabled: editing?.enabled ?? true,
        };
        if (editing) {
            const next = rules.map((r) => (r.id === editing.id ? base : r));
            await patch({ breakpoint_rules: next });
        } else {
            await patch({ breakpoint_rules: [{ ...base, hits: 0, last_hit: null }, ...rules] });
        }
        toast(i18n.t("bp.saved"));
        editorOpen = false;
    }

    async function remove(rule: BreakpointRule | null) {
        if (!rule) return;
        const ok = await confirmDialog({
            title: i18n.t("bp.delTitle"),
            message: rule.name,
            confirmText: i18n.t("common.delete"),
        });
        if (!ok) return;
        await patch({
            breakpoint_rules: rules.filter((r) => r.id !== rule.id),
        });
        toast(i18n.t("bp.deleted"));
    }

    async function respond(hit: PendingHit, decision: { action: string }) {
        if (isTauri()) {
            try {
                await invoke("breakpoint_respond", { id: hit.id, decision });
            } catch (e) {
                console.error("breakpoint respond failed", e);
            }
        }
        pending = pending.filter((h) => h.id !== hit.id);
    }

    function stageClass(phase: BreakpointPhase): string {
        if (phase === "request") return "stage-req";
        if (phase === "response") return "stage-resp";
        return "stage-both";
    }
    function stageLabel(phase: BreakpointPhase): string {
        if (phase === "request") return i18n.t("bp.stageReq");
        if (phase === "response") return i18n.t("bp.stageResp");
        return i18n.t("bp.stageBoth");
    }
    function hitText(rule: BreakpointRule): string {
        const hits = rule.hits ?? 0;
        return rule.last_hit
            ? i18n.t("bp.lastHit", { t: rule.last_hit })
            : i18n.t("bp.never");
    }
</script>

<div class="page">
    <div class="page-head">
        <div>
            <h1>{i18n.t("bp.title")}</h1>
            <p>{i18n.t("bp.subtitle")}</p>
        </div>
        <div class="head-actions">
            <button class="tbtn primary" onclick={openNew}>
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                    <path d="M12 5v14M5 12h14" />
                </svg>
                <span class="lbl">{i18n.t("bp.new")}</span>
            </button>
        </div>
    </div>

    <div class="page-body">
        <div class="rule-layout">
            <div class="panel">
                <div class="panel-head">
                    <h2>{i18n.t("bp.rules")}</h2>
                    <span class="count-pill">{rules.length}</span>
                    <div class="head-actions">
                        <div class="search" style="height:26px">
                            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                                <circle cx="11" cy="11" r="6.5" />
                                <path d="m20 20-3.8-3.8" />
                            </svg>
                            <input
                                type="text"
                                placeholder={i18n.t("bp.searchPh")}
                                bind:value={search}
                            />
                        </div>
                    </div>
                </div>
                <table class="data">
                        <thead>
                            <tr>
                                <th style="width:46px"></th>
                                <th>{i18n.t("common.name")}</th>
                                <th style="width:210px">{i18n.t("bp.match")}</th>
                                <th style="width:84px">{i18n.t("bp.stage")}</th>
                                <th style="width:110px">{i18n.t("bp.hits")}</th>
                                <th style="width:84px">{i18n.t("common.actions")}</th>
                            </tr>
                        </thead>
                        <tbody>
                            {#each filtered as rule (rule.id)}
                                <tr>
                                    <td>
                                        <label class="switch toggle-mini">
                                            <input
                                                type="checkbox"
                                                checked={rule.enabled}
                                                onchange={() => toggleEnabled(rule)}
                                            />
                                            <span class="track"></span>
                                        </label>
                                    </td>
                                    <td>
                                        <span class="cell-main">{rule.name}</span>
                                        <span class="cell-sub" title={rule.url_pattern}>
                                            {rule.method ?? "ANY"} {rule.url_pattern}
                                        </span>
                                    </td>
                                    <td class="mono">
                                        {rule.method && rule.method !== "ANY"
                                            ? rule.method
                                            : "*"}
                                        · {rule.match_mode === "regex" ? "RegExp" : "wildcard"}
                                    </td>
                                    <td>
                                        <span class="stage-pill {stageClass(rule.phase)}">
                                            {stageLabel(rule.phase)}
                                        </span>
                                    </td>
                                    <td class="hits">
                                        <b>{rule.hits ?? 0}</b> · {hitText(rule)}
                                    </td>
                                    <td>
                                        <div class="row-actions">
                                            <button
                                                class="hbtn"
                                                title={i18n.t("common.edit")}
                                                onclick={() => openEdit(rule)}
                                            >
                                                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                                                    <path d="M4 20h4L19 9l-4-4L4 16v4z" />
                                                    <path d="m13.5 6.5 4 4" />
                                                </svg>
                                            </button>
                                            <button
                                                class="hbtn"
                                                title={i18n.t("common.delete")}
                                                onclick={() => remove(rule)}
                                            >
                                                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                                                    <path d="M5 7h14M9 7V5h6v2M6.5 7l1 13h9l1-13" />
                                                </svg>
                                            </button>
                                        </div>
                                    </td>
                                </tr>
                            {/each}
                            {#if filtered.length === 0}
                                <tr>
                                    <td colspan="6" class="empty-state" style="border:0">
                                        <p>{i18n.t("bp.empty")}</p>
                                    </td>
                                </tr>
                            {/if}
                        </tbody>
                </table>
            </div>

            <aside class="side-card">
                <div class="panel">
                    <div class="panel-head">
                        <h2>{i18n.t("bp.pending")}</h2>
                        {#if pending.length > 0}
                            <span class="count-pill">{pending.length}</span>
                        {/if}
                    </div>
                    <div class="panel-body" style="padding:12px 14px">
                        {#each pending as hit (hit.id)}
                            <div class="queue-item">
                                <div class="qi-top">
                                    <span class="badge req">{hit.method}</span>
                                    <span class="stage-pill {stageClass(hit.phase)}">
                                        {stageLabel(hit.phase)}
                                    </span>
                                </div>
                                <span class="qi-url">{hit.url}</span>
                                <div class="qi-actions">
                                    <button
                                        class="mini-btn danger"
                                        onclick={() => respond(hit, { action: "abort" })}
                                    >
                                        {i18n.t("bp.abort")}
                                    </button>
                                    <button
                                        class="mini-btn"
                                        onclick={() => respond(hit, { action: "edit" })}
                                    >
                                        {i18n.t("bp.editGo")}
                                    </button>
                                    <button
                                        class="mini-btn solid"
                                        onclick={() => respond(hit, { action: "forward" })}
                                    >
                                        {i18n.t("bp.go")}
                                    </button>
                                </div>
                            </div>
                        {:else}
                            <span class="hint">—</span>
                        {/each}
                    </div>
                </div>
                <div class="panel">
                    <div class="panel-head"><h2>{i18n.t("bp.stats")}</h2></div>
                    <div class="panel-body">
                        <div class="side-stat">
                            <span class="k">{i18n.t("bp.stEnabled")}</span>
                            <span class="v">{enabledCount}</span>
                        </div>
                        <div class="side-stat">
                            <span class="k">{i18n.t("bp.stHits")}</span>
                            <span class="v">{todayHits}</span>
                        </div>
                        <div class="side-stat">
                            <span class="k">{i18n.t("bp.stAvgHold")}</span>
                            <span class="v">{avgHold}</span>
                        </div>
                    </div>
                </div>
            </aside>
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
                <h3>{editing ? i18n.t("bp.editTitle") : i18n.t("bp.newTitle")}</h3>
                <button class="hbtn" aria-label="Close" onclick={() => (editorOpen = false)}>
                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                        <path d="M6 6l12 12M18 6 6 18" />
                    </svg>
                </button>
            </div>
            <div class="modal-body">
                <div class="field">
                    <label for="bp-name">{i18n.t("bp.f.name")}</label>
                    <input id="bp-name" type="text" bind:value={fName} />
                </div>
                <div class="form-grid">
                    <label for="bp-method">{i18n.t("bp.f.method")}</label>
                    <select id="bp-method" bind:value={fMethod}>
                        {#each methods as m (m)}
                            <option value={m}>{m}</option>
                        {/each}
                    </select>
                    <label for="bp-url">{i18n.t("bp.f.url")}</label>
                    <input id="bp-url" type="text" bind:value={fUrl} placeholder="*/api/v2/issues/*" />
                    <span class="form-label">{i18n.t("bp.f.mode")}</span>
                    <div class="seg2">
                        <button
                            type="button"
                            class:active={fMode === "wildcard"}
                            onclick={() => (fMode = "wildcard")}
                        >
                            {i18n.t("bp.f.wildcard")}
                        </button>
                        <button
                            type="button"
                            class:active={fMode === "regex"}
                            onclick={() => (fMode = "regex")}
                        >
                            {i18n.t("bp.f.regex")}
                        </button>
                    </div>
                    <span class="form-label">{i18n.t("bp.f.stage")}</span>
                    <div class="seg2 seg3">
                        <button type="button" class:active={fPhase === "request"} onclick={() => (fPhase = "request")}>
                            {i18n.t("bp.stageReq")}
                        </button>
                        <button type="button" class:active={fPhase === "response"} onclick={() => (fPhase = "response")}>
                            {i18n.t("bp.stageResp")}
                        </button>
                        <button type="button" class:active={fPhase === "both"} onclick={() => (fPhase = "both")}>
                            {i18n.t("bp.stageBoth")}
                        </button>
                    </div>
                </div>
                <div class="field" style="margin-top:4px">
                    <label for="bp-cond">{i18n.t("bp.f.bodyCond")}</label>
                    <input
                        id="bp-cond"
                        type="text"
                        bind:value={fBodyCond}
                        placeholder="$.state == 'In Review'"
                    />
                </div>
                <label class="check-row">
                    <input type="checkbox" bind:checked={fAutoAbort} />
                    <span>{i18n.t("bp.f.autoAbort")}</span>
                </label>
            </div>
            <div class="modal-foot">
                {#if editing}
                    <button
                        class="tbtn danger"
                        onclick={() => remove(editing).then(() => (editorOpen = false))}
                    >
                        {i18n.t("common.delete")}
                    </button>
                {/if}
                <button class="tbtn" onclick={() => (editorOpen = false)}>
                    {i18n.t("common.cancel")}
                </button>
                <button class="tbtn primary" onclick={save} disabled={!fName.trim()}>
                    {i18n.t("common.save")}
                </button>
            </div>
        </div>
    </div>
{/if}
