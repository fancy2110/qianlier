<script lang="ts">
    import { isTauri } from "@tauri-apps/api/core";
    import { i18n } from "$lib/i18n/index.svelte";
    import { toast } from "$lib/stores/toast.svelte";
    import { confirmDialog } from "$lib/stores/confirm.svelte";
    import {
        designScripts,
        type DesignScript,
        type ScriptLog,
    } from "$lib/fixtures/design/scripts";

    const preview = !isTauri();

    // Browser preview edits the design corpus in memory; the Tauri build has
    // no scripting engine and renders the examples read-only with a notice.
    let scripts = $state<DesignScript[]>(
        designScripts.map((s) => ({ ...s, logs: [...s.logs] })),
    );
    let currentId = $state(designScripts[0].id);

    // editable draft fields
    let fName = $state("");
    let fMatch = $state("");
    let fCode = $state("");
    let fEvent = $state<"request" | "response">("request");
    let fMethods = $state<Set<string>>(new Set());
    let fEnabled = $state(true);

    const allMethods = ["GET", "POST", "PUT", "PATCH", "DELETE"];
    const current = $derived(
        scripts.find((s) => s.id === currentId) ?? scripts[0],
    );
    const enabledCount = $derived(scripts.filter((s) => s.enabled).length);

    function syncDraft(s: DesignScript): void {
        fName = s.name[i18n.lang] ?? s.name.en;
        fMatch = s.match;
        fCode = s.code;
        fEvent = s.event;
        fMethods = new Set(s.methods);
        fEnabled = s.enabled;
    }

    $effect(() => {
        if (current) syncDraft(current);
    });

    function select(id: string): void {
        commit();
        currentId = id;
    }

    /** Push draft fields back into the selected script without persisting. */
    function commit(): void {
        const s = scripts.find((x) => x.id === currentId);
        if (!s) return;
        s.match = fMatch;
        s.code = fCode;
        s.event = fEvent;
        s.methods = [...fMethods];
        s.enabled = fEnabled;
        const localized = { ...s.name, [i18n.lang]: fName };
        s.name = localized;
    }

    function toggleMethod(m: string): void {
        const next = new Set(fMethods);
        if (next.has(m)) {
            if (next.size === 1) {
                toast(i18n.t("sc.methodMin"));
                return;
            }
            next.delete(m);
        } else {
            next.add(m);
        }
        fMethods = next;
    }

    function toggleEnabled(): void {
        fEnabled = !fEnabled;
        commit();
    }

    function save(): void {
        if (!fMatch.trim()) {
            toast(i18n.t("sc.matchRequired"));
            return;
        }
        if (fMethods.size === 0) {
            toast(i18n.t("sc.methodMin"));
            return;
        }
        if (!fName.trim()) {
            toast(i18n.t("sc.nameRequired"));
            return;
        }
        commit();
        toast(i18n.t("sc.saved"));
    }

    async function remove(): Promise<void> {
        if (scripts.length <= 1) {
            toast(i18n.t("sc.keepOne"));
            return;
        }
        const ok = await confirmDialog({
            title: i18n.t("sc.delTitle"),
            message: current.name[i18n.lang] ?? current.name.en,
            confirmText: i18n.t("common.delete"),
        });
        if (!ok) return;
        const index = scripts.findIndex((s) => s.id === currentId);
        scripts = scripts.filter((s) => s.id !== currentId);
        currentId = scripts[Math.max(0, index - 1)].id;
        toast(i18n.t("sc.deleted"));
    }

    function create(): void {
        commit();
        const id = `s-${Date.now()}`;
        const script: DesignScript = {
            id,
            enabled: false,
            event: "request",
            name: {
                "zh-CN": i18n.t("sc.newName"),
                en: i18n.t("sc.newName"),
            },
            match: "https://*",
            methods: ["GET"],
            hits: 0,
            code: i18n.t("sc.newCode").replace(/\\n/g, "\n"),
            logs: [],
        };
        scripts = [script, ...scripts];
        currentId = id;
    }

    function runTest(): void {
        const now = new Date();
        const hm = [now.getHours(), now.getMinutes(), now.getSeconds()]
            .map((n) => String(n).padStart(2, "0"))
            .join(":");
        let line: ScriptLog;
        if (/ctx\.fail\(/.test(fCode)) {
            line = [hm, "err", i18n.t("sc.testFail")];
        } else if (/ctx\.mock\(/.test(fCode)) {
            line = [hm, "ok", i18n.t("sc.testMock")];
        } else {
            line = [hm, "ok", i18n.t("sc.testPass")];
        }
        commit();
        current.logs = [line, ...current.logs];
        toast(i18n.t("sc.testDone"));
    }

    function eventLabel(event: "request" | "response"): string {
        return event === "request"
            ? i18n.t("sc.eventReq")
            : i18n.t("sc.eventResp");
    }
    function logGlyph(level: string): string {
        return level === "ok" ? "✓" : level === "err" ? "✕" : "ℹ";
    }
</script>

<div class="page">
    <div class="page-head">
        <div>
            <h1>{i18n.t("sc.title")}</h1>
            <p>{i18n.t("sc.subtitle")}</p>
        </div>
        <div class="head-actions">
            <button class="tbtn primary" onclick={create} disabled={!preview}>
                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
                    <path d="M12 5v14M5 12h14" />
                </svg>
                <span class="lbl">{i18n.t("sc.new")}</span>
            </button>
        </div>
    </div>

    <div class="page-body">
        <div class="scripts-layout">
            <div class="panel">
                <div class="panel-head">
                    <h2>{i18n.t("sc.scripts")}</h2>
                    <span class="count-pill">{scripts.length}</span>
                    <div class="head-actions">
                        <span class="sub">{i18n.t("sc.enabledCount", {
                            n: enabledCount,
                        })}</span>
                    </div>
                </div>
                <div class="script-list">
                    {#each scripts as s (s.id)}
                        <button
                            type="button"
                            class="script-item"
                            class:active={s.id === currentId}
                            class:off={!s.enabled}
                            onclick={() => select(s.id)}
                        >
                            <span class="si-dot"></span>
                            <span class="si-main">
                                <span class="si-name">{s.name[i18n.lang] ??
                                    s.name.en}</span>
                                <span class="si-sub">{eventLabel(s.event)} · {s.match}</span>
                            </span>
                            <span class="si-hits">{s.hits}</span>
                        </button>
                    {/each}
                </div>
            </div>

            <div class="panel">
                <div class="panel-head">
                    <div class="editor-head" style="width:100%">
                        <h2>{current.name[i18n.lang] ?? current.name.en}</h2>
                        <label class="check-row" style="margin-left:14px">
                            <span class="switch">
                                <input
                                    type="checkbox"
                                    checked={fEnabled}
                                    onchange={toggleEnabled}
                                    disabled={!preview}
                                />
                                <span class="track"></span>
                            </span>
                            <span>{i18n.t("sc.enabled")}</span>
                        </label>
                        <div class="head-actions">
                            <button class="tbtn" onclick={runTest} disabled={!preview}>
                                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                                    <path d="M8 5.5v13l11-6.5z" />
                                </svg>
                                <span class="lbl">{i18n.t("sc.test")}</span>
                            </button>
                            <button class="tbtn" onclick={remove} disabled={!preview}>
                                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                                    <path d="M4 7h16M9 7V5h6v2M7 7l1 13h8l1-13" />
                                </svg>
                                <span class="lbl">{i18n.t("common.delete")}</span>
                            </button>
                            <button class="tbtn primary" onclick={save} disabled={!preview}>
                                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                                    <path d="M5 12.5 10 17l9-10" />
                                </svg>
                                <span class="lbl">{i18n.t("common.save")}</span>
                            </button>
                        </div>
                    </div>
                </div>
                {#if !preview}
                    <div class="script-soon">
                        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" style="width:15px;height:15px;flex:none">
                            <path d="M12 8v5M12 16.5v.5M10.3 3.6 2.4 17a2 2 0 0 0 1.7 3h15.8a2 2 0 0 0 1.7-3L13.7 3.6a2 2 0 0 0-3.4 0z" />
                        </svg>
                        <span>{i18n.t("sc.soon")}</span>
                    </div>
                {/if}
                <div style="padding:16px">
                    <div class="editor-cols">
                        <div style="display:flex;flex-direction:column;gap:12px">
                            <div class="field field-col">
                                <label for="sc-name">{i18n.t("sc.name")}</label>
                                <input
                                    id="sc-name"
                                    type="text"
                                    bind:value={fName}
                                    readonly={!preview}
                                />
                            </div>
                            <div class="field field-col">
                                <span class="form-label">{i18n.t("sc.event")}</span>
                                <div class="seg event-seg">
                                    <button
                                        type="button"
                                        class:active={fEvent === "request"}
                                        disabled={!preview}
                                        onclick={() => (fEvent = "request")}
                                    >
                                        {i18n.t("sc.eventReq")}
                                    </button>
                                    <button
                                        type="button"
                                        class:active={fEvent === "response"}
                                        disabled={!preview}
                                        onclick={() => (fEvent = "response")}
                                    >
                                        {i18n.t("sc.eventResp")}
                                    </button>
                                </div>
                            </div>
                            <div class="field field-col">
                                <label for="sc-match">{i18n.t("sc.match")}</label>
                                <input
                                    id="sc-match"
                                    type="text"
                                    class="mono"
                                    bind:value={fMatch}
                                    readonly={!preview}
                                    spellcheck="false"
                                />
                            </div>
                            <div class="field field-col">
                                <span class="form-label">{i18n.t("sc.methods")}</span>
                                <div class="method-chips">
                                    {#each allMethods as m (m)}
                                        <button
                                            type="button"
                                            class="chip m-{m}"
                                            class:active={fMethods.has(m)}
                                            disabled={!preview}
                                            onclick={() => toggleMethod(m)}
                                        >
                                            {m}
                                        </button>
                                    {/each}
                                </div>
                            </div>
                            <div class="api-hint">
                                <b>ctx</b>.request · <b>ctx</b>.response · <b>ctx</b>.url<br />
                                ctx.setHeader(k, v) · ctx.setBody(obj) · ctx.mock(status, body)<br />
                                ctx.log(msg) · ctx.fail(msg)
                            </div>
                        </div>
                        <div style="display:flex;flex-direction:column;gap:12px;min-width:0">
                            <div class="field field-col" style="min-width:0">
                                <label for="sc-code">{i18n.t("sc.code")}</label>
                                <textarea
                                    id="sc-code"
                                    class="code-edit"
                                    bind:value={fCode}
                                    readonly={!preview}
                                    spellcheck="false"
                                ></textarea>
                            </div>
                            <div class="field field-col">
                                <span class="form-label">{i18n.t("sc.console")}</span>
                                {#if current.logs.length > 0}
                                    <div class="console">
                                        {#each current.logs as log, i (i)}
                                            <div>
                                                <span class="cl-time">{log[0]}</span>
                                                <span class="cl-{log[1]}">{logGlyph(log[1])}</span>
                                                {log[2]}
                                            </div>
                                        {/each}
                                    </div>
                                {:else}
                                    <div class="console console-empty">
                                        {i18n.t("sc.consoleEmpty")}
                                    </div>
                                {/if}
                            </div>
                        </div>
                    </div>
                </div>
            </div>
        </div>
    </div>
</div>
