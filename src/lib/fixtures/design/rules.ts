/**
 * Design-baseline rule corpus (browser preview only).
 *
 * Verbatim projection of the delivered prototype's breakpoint / rewrite /
 * devices rule lists (breakpoints.html, rewrite-rules.html). Persisted rule
 * shapes (`DaoSettings`) stay backend-compatible; the extra preview-only
 * fields (`hits`, `last_hit`, throttle bandwidth) are optional and only
 * populated by this dataset — never sent from the Tauri build.
 */
import type {
    BreakpointRule,
    DnsSpoofRule,
    MapRule,
    RewriteRule,
} from "$lib/types/settings";

export type DesignStage = "request" | "response" | "both";

/** Bilingual label, keyed by the app's i18n language tags. */
export interface LocalizedName {
    "zh-CN": string;
    en: string;
}

export interface DesignBreakpointRule
    extends Omit<BreakpointRule, "phase" | "name"> {
    name: LocalizedName;
    phase: DesignStage;
    /** Lifetime hit counter shown in the rules table. */
    hits: number;
    /** Last hit label, or null when the rule never fired. */
    last_hit: string | null;
}

export interface DesignThrottleRule {
    id: string;
    name: LocalizedName;
    enabled: boolean;
    /** Download bandwidth in kbps. */
    down: number;
    /** Upload bandwidth in kbps. */
    up: number;
    /** Added latency in milliseconds. */
    latency: number;
}

export const designBreakpointRules: DesignBreakpointRule[] = [
    {
        id: "bp-1",
        name: { "zh-CN": "Linear issue 更新", en: "Linear issue update" },
        url_pattern: "*/api/v2/issues/*",
        method: "PATCH",
        match_mode: "wildcard",
        phase: "both",
        enabled: true,
        hits: 7,
        last_hit: "14:06",
    },
    {
        id: "bp-2",
        name: { "zh-CN": "登录请求鉴权头", en: "Login auth header" },
        url_pattern: "*/auth/login",
        method: "POST",
        match_mode: "wildcard",
        phase: "request",
        enabled: true,
        hits: 3,
        last_hit: "09:41",
    },
    {
        id: "bp-3",
        name: { "zh-CN": "定价接口响应", en: "Pricing API response" },
        url_pattern: "r.jina.ai/*pricing*",
        method: "GET",
        match_mode: "wildcard",
        phase: "response",
        enabled: true,
        hits: 2,
        last_hit: "14:07",
    },
    {
        id: "bp-4",
        name: { "zh-CN": "全部 GraphQL 变更", en: "All GraphQL mutations" },
        url_pattern: "*/graphql",
        method: "POST",
        match_mode: "wildcard",
        phase: "request",
        enabled: false,
        hits: 0,
        last_hit: null,
    },
    {
        id: "bp-5",
        name: { "zh-CN": "5xx 错误响应", en: "5xx error responses" },
        url_pattern: "*",
        method: "ANY",
        match_mode: "wildcard",
        phase: "response",
        enabled: false,
        hits: 1,
        last_hit: "08:12",
    },
];

export const designMapRules: MapRule[] = [
    {
        id: "map-1",
        name: "生产 API → 预发",
        url_pattern: "https://api.example.dev/v1/*",
        type: "remote",
        target: "https://staging.example.dev/v1/*",
        enabled: true,
    },
    {
        id: "map-2",
        name: "本地 Mock 登录响应",
        url_pattern: "*/auth/login",
        type: "local",
        target: "~/mocks/login-200.json",
        enabled: true,
    },
    {
        id: "map-3",
        name: "CDN → 本地构建产物",
        url_pattern: "https://cdn.jsdelivr.net/npm/*",
        type: "remote",
        target: "http://localhost:5173/dist/*",
        enabled: false,
    },
];

/** Bilingual names for every design-corpus rule, keyed by rule id. */
export const designRuleNames: Record<string, LocalizedName> = {
    "bp-1": { "zh-CN": "Linear issue 更新", en: "Linear issue update" },
    "bp-2": { "zh-CN": "登录请求鉴权头", en: "Login auth header" },
    "bp-3": { "zh-CN": "定价接口响应", en: "Pricing API response" },
    "bp-4": { "zh-CN": "全部 GraphQL 变更", en: "All GraphQL mutations" },
    "bp-5": { "zh-CN": "5xx 错误响应", en: "5xx error responses" },
    "thr-1": { "zh-CN": "3G 弱网模拟", en: "3G network throttling" },
    "map-1": { "zh-CN": "生产 API → 预发", en: "Prod API → staging" },
    "map-2": {
        "zh-CN": "本地 Mock 登录响应",
        en: "Mock login response locally",
    },
    "map-3": {
        "zh-CN": "CDN → 本地构建产物",
        en: "CDN → local build output",
    },
    "rw-1": { "zh-CN": "去除埋点请求头", en: "Strip tracking header" },
    "rw-2": { "zh-CN": "CORS 允许全部来源", en: "CORS allow all origins" },
    "dns-1": {
        "zh-CN": "测试域名指回本机",
        en: "Point test domain to localhost",
    },
};

export const designRewriteRules: RewriteRule[] = [
    {
        id: "rw-1",
        name: "去除埋点请求头",
        url_pattern: "x-track-id: *",
        actions: [{ type: "set_header", name: "x-track-id", value: "" }],
        enabled: true,
    },
    {
        id: "rw-2",
        name: "CORS 允许全部来源",
        url_pattern: "access-control-allow-origin",
        actions: [
            {
                type: "set_header",
                name: "access-control-allow-origin",
                value: "*",
            },
        ],
        enabled: true,
    },
];

export const designDnsRules: DnsSpoofRule[] = [
    {
        id: "dns-1",
        name: "测试域名指回本机",
        host_pattern: "api.example.dev",
        target_ip: "127.0.0.1",
        enabled: true,
    },
];

export const designThrottleRules: DesignThrottleRule[] = [
    {
        id: "thr-1",
        name: { "zh-CN": "3G 弱网模拟", en: "3G network throttling" },
        enabled: false,
        down: 400,
        up: 100,
        latency: 260,
    },
];

/** Resolve a bilingual design name for the active language. */
export function designName(
    id: string,
    fallback: string,
    lang: "zh-CN" | "en",
): string {
    return designRuleNames[id]?.[lang] ?? fallback;
}
