/**
 * Design-baseline script corpus (browser preview only).
 *
 * Verbatim projection of scripts.html. The proxy engine has no JS sandbox
 * yet, so this dataset drives the preview UI only — it is never persisted or
 * executed (the code textarea stays a static sample).
 */
import type { Lang } from "$lib/i18n/strings";

export type ScriptEvent = "request" | "response";
export type ScriptLogLevel = "ok" | "info" | "err";
export type ScriptLog = [time: string, level: ScriptLogLevel, message: string];

export interface DesignScript {
    id: string;
    enabled: boolean;
    event: ScriptEvent;
    name: Record<Lang, string>;
    match: string;
    methods: string[];
    hits: number;
    code: string;
    logs: ScriptLog[];
}

export const designScripts: DesignScript[] = [
    {
        id: "s1",
        enabled: true,
        event: "request",
        name: {
            "zh-CN": "注入鉴权头",
            en: "Inject auth header",
        },
        match: "https://api.example.dev/*",
        methods: ["GET", "POST"],
        hits: 128,
        code: '// 请求发出前统一注入鉴权头\nctx.setHeader("Authorization", "Bearer " + secrets.token);\nctx.log("auth header attached");',
        logs: [
            ["14:08:41", "ok", "auth header attached → api.example.dev/v1/me"],
            [
                "14:07:58",
                "ok",
                "auth header attached → api.example.dev/v1/orders",
            ],
        ],
    },
    {
        id: "s2",
        enabled: true,
        event: "response",
        name: {
            "zh-CN": "GraphQL 错误脱敏",
            en: "Mask GraphQL errors",
        },
        match: "https://api.linear.app/graphql",
        methods: ["POST"],
        hits: 42,
        code: '// 响应返回后改写 JSON 正文\nconst body = ctx.response.json();\nif (body.errors) {\n  body.errors = body.errors.map(e => ({ message: "redacted" }));\n  ctx.setBody(body);\n}',
        logs: [["14:08:39", "info", "no errors field, skipped"]],
    },
    {
        id: "s3",
        enabled: false,
        event: "request",
        name: {
            "zh-CN": "定价接口 Mock",
            en: "Mock pricing endpoint",
        },
        match: "https://api.example.dev/pricing",
        methods: ["GET"],
        hits: 0,
        code: '// 短路：不发真实请求，直接返回 mock\nctx.mock(200, { plan: "pro", price: 0, seats: 999 });',
        logs: [],
    },
];
