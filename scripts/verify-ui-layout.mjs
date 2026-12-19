#!/usr/bin/env node
// Deterministic UI layout/design contract.
//
// The high-fidelity design is authored as tokens + base chrome + route
// stylesheets, consumed by the new Svelte shell (src/lib/components/shell)
// and workbench (src/lib/components/workbench). This guard freezes the
// important values and selectors so future component refactors cannot
// silently drift the delivered visual system.
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { dirname, join } from "node:path";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");

const tokens = readFileSync(join(root, "src/lib/styles/tokens.css"), "utf8");
const base = readFileSync(join(root, "src/lib/styles/base.css"), "utf8");
const workbench = readFileSync(
    join(root, "src/lib/styles/routes/workbench.css"),
    "utf8",
);
const breakpoints = readFileSync(
    join(root, "src/lib/styles/routes/breakpoints.css"),
    "utf8",
);
const read = (p) => readFileSync(join(root, p), "utf8");

const checks = [];
const check = (name, ok) => checks.push({ name, ok });

const includesAll = (name, css, substrings) => {
    for (const s of substrings) {
        check(`${name}: ${JSON.stringify(s)}`, css.includes(s));
    }
};

// ── Design tokens (authoritative color + metrics) ───────────────────────
includesAll("tokens core", tokens, [
    "--titlebar-h: 38px",
    "--toolbar-h: 46px",
    "--statusbar-h: 26px",
    "--rail-w: 54px",
    "--radius: 7px",
    "--radius-sm: 5px",
]);
check("tokens define oklch dark palette", (tokens.match(/oklch/g) || []).length >= 20);
check("tokens provide light theme", tokens.includes(':root[data-theme="light"]'));
check("tokens expose semantic status colors",
    ["--ok", "--warn", "--err", "--info", "--violet"].every((v) => tokens.includes(v)));
check("tokens keep legacy aliases until old components migrate",
    tokens.includes("--panel:") && tokens.includes("--blue:") &&
    tokens.includes("--statusbar-height: var(--statusbar-h)"));

// ── Base chrome ─────────────────────────────────────────────────────────
includesAll("base shell", base, [
    ".app {",
    ".titlebar {",
    ".shell {",
    ".rail {",
    ".rail-item.active",
    ".badge-dot",
    ".route-host {",
    ".statusbar {",
    ".toolbar {",
    ".tbtn.capture-start",
    ".tbtn.capture-stop",
    ".seg",
]);
check("rail width follows token", base.includes("grid-template-columns: var(--rail-w) 1fr"));
check("rail icons share one color and active has no accent bar",
    /\.rail-item\s*\{[^}]*color: var\(--muted\)/.test(base) &&
        !base.includes(".rail-item.active::before"));

// ── Workbench three-pane layout ─────────────────────────────────────────
check(
    "workspace grid: sessions / handle / detail",
    workbench.includes(
        ".workspace { display: grid; grid-template-columns: 328px 7px 1fr;",
    ),
);
check("workspace min-height zero (flex fill)", workbench.includes("min-height: 0"));
includesAll("workbench panes", workbench, [
    ".sessions",
    ".sessions-head",
    ".filterbar",
    ".session-scroll",
    ".detail",
    ".tabbar",
    ".tab-body",
]);
check("sessions column fills its grid track",
    workbench.includes(".sessions { display: flex; flex-direction: column"));
check("resize affordance is a centered 1px bar with hit area",
    workbench.includes(".resize-handle {") &&
    workbench.includes("cursor: col-resize") &&
    workbench.includes(".resize-handle:hover"));

// ── Session rows ────────────────────────────────────────────────────────
check(
    "list srow is two lines: pure URL (scheme://host+path+query) on line 1, tunnel/method/status + detail meta on line 2; tree child compact",
    workbench.includes(".srow.row-list") &&
        workbench.includes(".li-line1") &&
        workbench.includes(".li-line2") &&
        workbench.includes(".li-scheme") &&
        workbench.includes(".li-loc") &&
        workbench.includes(".li-query") &&
        workbench.includes(".li-status") &&
        workbench.includes(".li-meta-right") &&
        workbench.includes(".row-compact"),
);
check("srow favorite star is an overlay (no dedicated column)",
    workbench.includes(".fav-star"));
check("srow selected uses accent", workbench.includes(".srow.selected"));
check("srow status color buckets exist",
    [".sc-2", ".sc-3", ".sc-4", ".sc-5"].every((s) => workbench.includes(s)));
check("tree child method/status use a single neutral color, no per-method hues",
    workbench.includes(".row-compact .mtd") &&
        workbench.includes("color: var(--muted);") &&
        !/\.row-compact \.mtd\.GET/.test(workbench));
check("rows have no left accent bar",
    !/\.srow[^\n]*\{[^}]*border-left/.test(workbench));
check("tree group label exists", workbench.includes(".tree-group-label"));
check("tree groups are neutral with a divider at each group bottom, no per-host hue",
    workbench.includes(".tree-group { border-bottom: 1px solid var(--border); }") &&
        !workbench.includes("--host-accent"));
check("tree child method/status collapse at the tail and expand on hover/focus",
    workbench.includes(".compact-tail") &&
        workbench.includes("max-width: 0") &&
        workbench.includes(".srow:focus-within .compact-tail"));
check("replayed list rows have a tinted background",
    workbench.includes(".srow.replay-child.row-list") &&
        workbench.includes("box-shadow: inset 2px 0 0 var(--border)"));

// ── Detail / record header / tabs ───────────────────────────────────────
includesAll("detail chrome", workbench, [
    ".rechead",
    ".rechead-line1",
    ".method-tag",
    ".rec-url",
    ".rec-actions",
    ".rechead-line2",
    ".chip-meta",
]);
check("tab active underline", workbench.includes(".tab.active"));
check("detail empty state exists", workbench.includes(".empty-state"));

// ── Responsive adaptation ───────────────────────────────────────────────
check("workbench collapses grids at <=1080px",
    workbench.includes("@media (max-width: 1080px)") &&
    workbench.includes("grid-template-columns: 1fr"));

// ── Workbench Svelte wiring ─────────────────────────────────────────────
includesAll("workbench route", read("src/lib/components/workbench/WorkbenchRoute.svelte"), [
    "CaptureToolbar",
    "SessionsPane",
    "DetailPane",
    'class="workspace"',
    "qianlier-sidebar-width",
    "clamp(240px, var(--sessions-w, 328px), 480px)",
]);
check("legacy record header restyled to prototype rechead",
    read("src/lib/styles/routes/workbench.css")
        .includes("Detail record header (legacy RecordHeader"));
includesAll("sessions pane", read("src/lib/components/workbench/SessionsPane.svelte"), [
    "SessionRow",
    'class="sessions"',
    "class=\"chip\"",
    'class:active={activeChip === chip.key}',
]);
includesAll("detail pane", read("src/lib/components/workbench/DetailPane.svelte"), [
    'class="tabbar"',
    "wb.tab.overview",
    "wb.tab.request",
    "wb.tab.response",
    "wb.tab.timing",
    "wb.tab.tags",
]);
check("capture toolbar owns start/stop + system proxy",
    read("src/lib/components/workbench/CaptureToolbar.svelte").includes("capture-stop"));

// ── Breakpoints route ───────────────────────────────────────────────────
includesAll("breakpoints css", breakpoints, [
    ".rule-layout",
    ".stage-pill",
    ".stage-req",
    ".stage-resp",
    ".queue-item",
    ".mini-btn",
    ".seg2",
]);
includesAll(
    "breakpoints route",
    read("src/lib/components/workbench/BreakpointsRoute.svelte"),
    [
        "breakpoint_rules",
        "breakpoint_respond",
        "class=\"rule-layout\"",
        "class=\"data\"",
        "class=\"queue-item\"",
    ],
);
check("breakpoints css has no bare hex",
    (breakpoints.match(/#[0-9a-fA-F]{6}\b/g) || []).length === 0);

// ── Rewrite / Scripts / Devices routes ──────────────────────────────────
const rewriteCss = read("src/lib/styles/routes/rewrite.css");
const scriptsCss = read("src/lib/styles/routes/scripts.css");
const devicesCss = read("src/lib/styles/routes/devices.css");
includesAll("rewrite css", rewriteCss, [".pipeline", ".type-card", ".kv-editor", ".seg2"]);
includesAll("scripts css", scriptsCss, [
    ".scripts-layout",
    ".script-item",
    ".code-edit",
    ".console",
    ".script-soon",
]);
includesAll("devices css", devicesCss, [
    ".dev-grid",
    ".dev-card",
    ".setup-grid",
    ".steps",
    ".cert-box",
    ".gw-code",
]);
includesAll("rewrite route", read("src/lib/components/workbench/RewriteRoute.svelte"), [
    "map_rules",
    "rewrite_rules",
    "dns_spoof_rules",
    "class=\"pipeline\"",
]);
includesAll("devices route", read("src/lib/components/workbench/DevicesRoute.svelte"), [
    "getTunnelGatewayStatus",
    "getLocalLanIp",
    "revokeTunnelDevice",
    "DeviceConnectionDialog",
    "copy_cert_to_downloads",
]);
check("devices route does not hard-code a fake LAN address",
    !read("src/lib/components/workbench/DevicesRoute.svelte").includes("192.168."));
check("native backend exposes the LAN helper to desktop callers",
    read("backend/src/commands/tunnel.rs").includes("pub async fn get_local_lan_ip")
    && read("backend/src/commands/mod.rs").includes("pub mod tunnel;")
    && read("backend/src/lib.rs").includes("pub mod commands;"));
includesAll("scripts route", read("src/lib/components/workbench/ScriptsRoute.svelte"), [
    "sc.soon",
    "readonly",
]);
for (const [n, css] of [
    ["rewrite", rewriteCss],
    ["scripts", scriptsCss],
    ["devices", devicesCss],
]) {
    check(`${n} css has no bare hex`,
        (css.match(/#[0-9a-fA-F]{6}\b/g) || []).length === 0);
}

// ── Capture route ──────────────────────────────────────────────────────────
const captureCss = read("src/lib/styles/routes/capture.css");
includesAll("capture css", captureCss, [
    ".capture-toolbar",
    ".metric-strip",
    ".capture-split",
    "table.packets",
    ".decoder",
    ".layer-fields",
    ".hex-pane",
    ".rhandle-h",
    ".rhandle-v",
]);
includesAll("capture route", read("src/lib/components/workbench/CaptureRoute.svelte"), [
    'invoke<NetDevice[]>("list_devices")',
    "startCapture",
    'class="metric-strip"',
    'class="capture-split"',
    "hexLines",
    // split ratios must be complementary fr units, not 1fr vs N*100fr
    "(1 - detailRatio).toFixed(3)",
    "(1 - hexRatio).toFixed(3)",
]);
check("capture split never uses the 1fr-vs-Nfr clamp bug",
    !read("src/lib/components/workbench/CaptureRoute.svelte").includes("* 100"));

// ── Settings route ──────────────────────────────────────────────────────
const settingsCss = read("src/lib/styles/routes/settings.css");
includesAll("settings css", settingsCss, [
    ".radio-group",
    ".shortcut",
    ".about-line",
    ".ca-risk",
    "kbd.key",
]);
includesAll("settings route", read("src/lib/components/workbench/SettingsRoute.svelte"), [
    'i18n.setLang',
    "theme.setTheme",
    "systemProxy",
    "toggleSystemProxy",
    "copy_cert_to_downloads",
    "ssl_proxying_enabled",
    "getVersion",
]);
check("system proxy commands live in the shared store",
    read("src/lib/stores/systemProxy.svelte.ts").includes("get_system_proxy_status") &&
    read("src/lib/stores/systemProxy.svelte.ts").includes("enable_system_proxy"));
check("capture toolbar derives endpoint from settings port",
    read("src/lib/components/workbench/CaptureToolbar.svelte").includes("http_port"));
for (const [n, css] of [
    ["capture", captureCss],
    ["settings", settingsCss],
]) {
    check(`${n} css has no bare hex`,
        (css.match(/#[0-9a-fA-F]{6}\b/g) || []).length === 0);
}

// ── No bare hex colors in new component-scoped visuals (tokens only) ─────
const newCss =
    base +
    workbench +
    breakpoints +
    rewriteCss +
    scriptsCss +
    devicesCss +
    captureCss +
    settingsCss;
const bareHex = newCss.match(/#[0-9a-fA-F]{6}\b/g) || [];
check("new stylesheets use tokens, not bare hex", bareHex.length === 0);

let failed = 0;
for (const c of checks) {
    if (!c.ok) {
        failed += 1;
        console.error(`✗ ${c.name}`);
    }
}

if (failed > 0) {
    console.error(`\nUI layout contract failed (${failed}/${checks.length} checks).`);
    process.exit(1);
}
console.log(`UI layout contract passed (${checks.length} checks).`);
