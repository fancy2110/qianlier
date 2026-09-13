<script lang="ts">
    import { i18n } from "$lib/i18n/index.svelte";
    import { toast } from "$lib/stores/toast.svelte";

    // Static design-preview examples only. The JS scripting sandbox does not
    // exist in the proxy engine yet, so nothing here is persisted or executed.
    interface ExampleScript {
        id: string;
        enabled: boolean;
        event: "request" | "response";
        name: { zh: string; en: string };
        match: string;
        methods: string[];
        code: string;
    }

    const examples: ExampleScript[] = [
        {
            id: "s1",
            enabled: true,
            event: "request",
            name: { zh: "注入鉴权头", en: "Inject auth header" },
            match: "https://api.example.dev/*",
            methods: ["GET", "POST"],
            code: '// 请求发出前统一注入鉴权头\nctx.setHeader("Authorization", "Bearer " + secrets.token);\nctx.log("auth header attached");',
        },
        {
            id: "s2",
            enabled: false,
            event: "response",
            name: { zh: "Mock 登录响应", en: "Mock login response" },
            match: "*/auth/login",
            methods: ["POST"],
            code: '// 响应阶段短路为本地 mock\nctx.mock(200, { ok: true, user: { id: 1, name: "demo" } });',
        },
    ];

    let selectedId = $state("s1");
    let selected = $derived(examples.find((s) => s.id === selectedId) ?? examples[0]);
    const allMethods = ["GET", "POST", "PUT", "PATCH", "DELETE"];

    function notAvailable() {
        toast(i18n.t("sc.soon"));
    }

    const methodClass: Record<string, string> = {
        GET: "m-GET",
        POST: "m-POST",
        PUT: "m-PUT",
        PATCH: "m-PATCH",
        DELETE: "m-DELETE",
    };
</script>

<div class="page">
    <div class="page-head">
        <div>
            <h1>{i18n.t("sc.title")}</h1>
            <p>{i18n.t("sc.subtitle")}</p>
        </div>
        <div class="head-actions">
            <button class="tbtn primary" onclick={notAvailable}>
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
                    <span class="count-pill">{examples.length}</span>
                </div>
                <div class="script-list">
                    {#each examples as s (s.id)}
                        <button
                            type="button"
                            class="script-item"
                            class:active={s.id === selectedId}
                            class:off={!s.enabled}
                            onclick={() => (selectedId = s.id)}
                        >
                            <span class="si-dot"></span>
                            <span class="si-main">
                                <span class="si-name">
                                    {i18n.lang === "zh-CN" ? s.name.zh : s.name.en}
                                </span>
                                <span class="si-sub">{s.match}</span>
                            </span>
                        </button>
                    {/each}
                </div>
            </div>

            <div class="panel">
                <div class="panel-head">
                    <div class="editor-head" style="width:100%">
                        <h2>{i18n.t("sc.editor")}</h2>
                        <span class="badge" style="margin-left:12px">{i18n.t("sc.readonly")}</span>
                        <div class="head-actions">
                            <button class="tbtn" onclick={notAvailable}>
                                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                                    <path d="M8 5.5v13l11-6.5z" />
                                </svg>
                                <span class="lbl">{i18n.t("sc.test")}</span>
                            </button>
                            <button class="tbtn primary" onclick={notAvailable}>
                                <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                                    <path d="M5 12.5 10 17l9-10" />
                                </svg>
                                <span class="lbl">{i18n.t("common.save")}</span>
                            </button>
                        </div>
                    </div>
                </div>
                <div class="script-soon">
                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7" style="width:15px;height:15px;flex:none">
                        <path d="M12 8v5M12 16.5v.5M10.3 3.6 2.4 17a2 2 0 0 0 1.7 3h15.8a2 2 0 0 0 1.7-3L13.7 3.6a2 2 0 0 0-3.4 0z" />
                    </svg>
                    <span>{i18n.t("sc.soon")}</span>
                </div>
                <div style="padding:16px">
                    <div class="editor-cols">
                        <div style="display:flex;flex-direction:column;gap:12px">
                            <div class="field">
                                <label for="sc-name">{i18n.t("sc.name")}</label>
                                <input
                                    id="sc-name"
                                    type="text"
                                    value={i18n.lang === "zh-CN" ? selected.name.zh : selected.name.en}
                                    readonly
                                />
                            </div>
                            <div class="field">
                                <span class="form-label" style="font-size:12px;color:var(--muted)">
                                    {i18n.t("sc.event")}
                                </span>
                                <div class="seg event-seg">
                                    <button type="button" class:active={selected.event === "request"} disabled>
                                        {i18n.t("sc.eventReq")}
                                    </button>
                                    <button type="button" class:active={selected.event === "response"} disabled>
                                        {i18n.t("sc.eventResp")}
                                    </button>
                                </div>
                            </div>
                            <div class="field">
                                <label for="sc-match">{i18n.t("sc.match")}</label>
                                <input
                                    id="sc-match"
                                    type="text"
                                    class="mono"
                                    value={selected.match}
                                    readonly
                                    spellcheck="false"
                                />
                            </div>
                            <div class="field">
                                <span class="form-label" style="font-size:12px;color:var(--muted)">
                                    {i18n.t("sc.methods")}
                                </span>
                                <div class="method-chips">
                                    {#each allMethods as m (m)}
                                        <button
                                            type="button"
                                            class="chip {methodClass[m]}"
                                            class:active={selected.methods.includes(m)}
                                            disabled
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
                            <div class="field" style="min-width:0">
                                <label for="sc-code">{i18n.t("sc.code")}</label>
                                <textarea id="sc-code" class="code-edit" readonly spellcheck="false">{selected.code}</textarea>
                            </div>
                            <div class="field">
                                <span class="form-label" style="font-size:12px;color:var(--muted)">
                                    {i18n.t("sc.console")}
                                </span>
                                <div class="console" data-empty={i18n.t("sc.consoleEmpty")}></div>
                            </div>
                        </div>
                    </div>
                </div>
            </div>
        </div>
    </div>
</div>
