<script lang="ts">
    import { onDestroy, onMount } from "svelte";
    import { listen, type UnlistenFn } from "@tauri-apps/api/event";
    import { invoke } from "@tauri-apps/api/core";
    import { settingsStore } from "$lib/stores/settingsStore";
    import { i18n } from "$lib/i18n/index.svelte";
    import { toast } from "$lib/stores/toast.svelte";
    import { confirmDialog } from "$lib/stores/confirm.svelte";
    import type { BreakpointRule, DaoSettings } from "$lib/types/settings";
    import type { BreakpointHit } from "$lib/types/traffic";

    type Phase = "request" | "response";
    interface PendingHit {
        id: string;
        method: string;
        host: string;
        path: string;
        phase: string;
    }

    let rules = $state<BreakpointRule[]>([]);
    let breakpointsEnabled = $state(false);
    let search = $state("");
    let pending = $state<PendingHit[]>([]);
    let editorOpen = $state(false);
    let editing = $state<BreakpointRule | null>(null);

    // editor form
    let fName = $state("");
    let fUrl = $state("");
    let fMethod = $state("ANY");
    let fPhase = $state<Phase>("request");

    const unsub = settingsStore.subscribe((s) => {
        rules = s.settings.breakpoint_rules ?? [];
        breakpointsEnabled = !!s.settings.breakpoints_enabled;
    });

    let unlistenHit: UnlistenFn | undefined;
    onMount(() => {
        void listen<BreakpointHit>("breakpoint-hit", (ev) => {
            const h = ev.payload;
            pending = [
                ...pending,
                {
                    id: h.id,
                    method: h.message.method ?? "",
                    host: "",
                    path: h.message.url ?? "",
                    phase: h.phase,
                },
            ];
        }).then((u) => (unlistenHit = u));
    });
    onDestroy(() => {
        unsub();
        unlistenHit?.();
    });

    const methods = ["ANY", "GET", "POST", "PUT", "PATCH", "DELETE"];
    const filtered = $derived(
        rules.filter((r) => {
            const q = search.trim().toLowerCase();
            if (!q) return true;
            return (
                r.name.toLowerCase().includes(q) ||
                r.url_pattern.toLowerCase().includes(q)
            );
        }),
    );
    const enabledCount = $derived(rules.filter((r) => r.enabled).length);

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
        fPhase = "request";
        editorOpen = true;
    }

    function openEdit(rule: BreakpointRule) {
        editing = rule;
        fName = rule.name;
        fUrl = rule.url_pattern;
        fMethod = rule.method ?? "ANY";
        fPhase = rule.phase;
        editorOpen = true;
    }

    async function save() {
        if (!fUrl.trim()) return;
        if (editing) {
            const next = rules.map((r) =>
                r.id === editing.id
                    ? {
                          ...r,
                          name: fName.trim() || fUrl,
                          url_pattern: fUrl.trim(),
                          method: fMethod === "ANY" ? undefined : fMethod,
                          phase: fPhase,
                      }
                    : r,
            );
            await patch({ breakpoint_rules: next });
        } else {
            const rule: BreakpointRule = {
                id: crypto.randomUUID(),
                name: fName.trim() || fUrl.trim(),
                url_pattern: fUrl.trim(),
                method: fMethod === "ANY" ? undefined : fMethod,
                phase: fPhase,
                enabled: true,
            };
            await patch({ breakpoint_rules: [...rules, rule] });
        }
        toast(i18n.t("bp.saved"));
        editorOpen = false;
    }

    async function remove(rule: BreakpointRule) {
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
        try {
            await invoke("breakpoint_respond", { id: hit.id, decision });
        } catch (e) {
            console.error("breakpoint respond failed", e);
        }
        pending = pending.filter((h) => h.id !== hit.id);
    }
</script>

<div class="page">
    <div class="page-head">
        <div>
            <h1>{i18n.t("bp.title")}</h1>
            <p>{i18n.t("bp.subtitle")}</p>
        </div>
        <div class="head-actions">
            <label class="sysmini" title={i18n.t("bp.armed")}>
                <input
                    type="checkbox"
                    checked={breakpointsEnabled}
                    onchange={() =>
                        patch({ breakpoints_enabled: !breakpointsEnabled })}
                />
                <span class="switch" aria-hidden="true"><span class="track"></span></span>
                <span class="sysmini-label">{i18n.t("bp.armed")}</span>
            </label>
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
                            <th style="width:230px">{i18n.t("bp.match")}</th>
                            <th style="width:90px">{i18n.t("bp.stage")}</th>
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
                                <td>{rule.name}</td>
                                <td>
                                    {#if rule.method && rule.method !== "ANY"}
                                        <span class="badge {rule.method}">{rule.method}</span>
                                    {/if}
                                    <code>{rule.url_pattern}</code>
                                </td>
                                <td>
                                    <span
                                        class="stage-pill {rule.phase === "request"
                                            ? "stage-req"
                                            : "stage-resp"}">{i18n.t(
                                            rule.phase === "request"
                                                ? "bp.stageReq"
                                                : "bp.stageResp",
                                        )}</span>
                                </td>
                                <td>
                                    <div class="row-actions">
                                        <button
                                            class="hbtn"
                                            aria-label="Edit"
                                            onclick={() => openEdit(rule)}
                                        >
                                            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                                                <path d="M4 20h4L18.5 9.5a2.1 2.1 0 0 0-3-3L5 17z" />
                                            </svg>
                                        </button>
                                        <button
                                            class="hbtn"
                                            aria-label="Delete"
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
                                <td colspan="5" class="empty-state" style="border:0">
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
                    <div class="panel-body">
                        {#each pending as hit (hit.id)}
                            <div class="queue-item">
                                <div class="qi-top">
                                    <span class="badge {hit.method}">{hit.method}</span>
                                    <span
                                        class="stage-pill {hit.phase === "request"
                                            ? "stage-req"
                                            : "stage-resp"}"
                                        >{i18n.t(
                                            hit.phase === "request"
                                                ? "bp.stageReq"
                                                : "bp.stageResp",
                                        )}</span
                                    >
                                </div>
                                <span class="qi-url">{hit.host}{hit.path}</span>
                                <div class="qi-actions">
                                    <button class="mini-btn danger" onclick={() => respond(hit, { action: "abort" })}>
                                        {i18n.t("bp.abort")}
                                    </button>
                                    <button class="mini-btn solid" onclick={() => respond(hit, { action: "forward" })}>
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
                    <span class="form-label">{i18n.t("bp.f.stage")}</span>
                    <div class="seg2">
                        <button
                            type="button"
                            class:active={fPhase === "request"}
                            onclick={() => (fPhase = "request")}
                        >
                            {i18n.t("bp.stageReq")}
                        </button>
                        <button
                            type="button"
                            class:active={fPhase === "response"}
                            onclick={() => (fPhase = "response")}
                        >
                            {i18n.t("bp.stageResp")}
                        </button>
                    </div>
                </div>
            </div>
            <div class="modal-foot">
                {#if editing}
                    <button class="tbtn danger" onclick={() => remove(editing).then(() => (editorOpen = false))}>
                        {i18n.t("common.delete")}
                    </button>
                {/if}
                <button class="tbtn" onclick={() => (editorOpen = false)}>
                    {i18n.t("common.cancel")}
                </button>
                <button class="tbtn primary" onclick={save} disabled={!fUrl.trim()}>
                    {i18n.t("common.save")}
                </button>
            </div>
        </div>
    </div>
{/if}
