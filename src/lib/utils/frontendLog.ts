import { invoke } from "@tauri-apps/api/core";

/**
 * Forward uncaught frontend errors and unhandled promise rejections to the
 * Rust runtime log file (target `qianlier_frontend`). Ordinary console
 * output is intentionally NOT forwarded.
 *
 * Sending is throttled (one message per second, bursting one queued item)
 * and capped per session so an error loop cannot spam the log file.
 */

const MIN_INTERVAL_MS = 1000;
const MAX_FORWARDS = 50;

let sentCount = 0;
let cooldownUntil = 0;
let queued: { level: string; message: string; source: string } | null = null;
let queueTimer: ReturnType<typeof setTimeout> | null = null;

function forward(entry: { level: string; message: string; source: string }) {
    if (sentCount >= MAX_FORWARDS) {
        return;
    }
    sentCount += 1;
    invoke("write_frontend_log", {
        level: entry.level,
        message: entry.message,
        source: entry.source,
    }).catch(() => {
        // Running outside Tauri (unit tests, plain browser) — nothing to do.
    });
}

function schedule(entry: { level: string; message: string; source: string }) {
    const now = Date.now();
    if (now >= cooldownUntil) {
        cooldownUntil = now + MIN_INTERVAL_MS;
        forward(entry);
        return;
    }
    // Coalesce bursts: keep only the latest pending message.
    queued = entry;
    if (queueTimer === null) {
        queueTimer = setTimeout(() => {
            queueTimer = null;
            if (queued) {
                const pending = queued;
                queued = null;
                cooldownUntil = Date.now() + MIN_INTERVAL_MS;
                forward(pending);
            }
        }, cooldownUntil - now);
    }
}

function reasonToText(reason: unknown): string {
    if (reason instanceof Error) {
        return reason.stack ?? reason.message;
    }
    if (typeof reason === "string") {
        return reason;
    }
    try {
        return JSON.stringify(reason);
    } catch {
        return String(reason);
    }
}

export function registerFrontendLogForwarding() {
    window.addEventListener(
        "error",
        (event) => {
            const source = `${event.filename}:${event.lineno}:${event.colno}`;
            const message = event.error?.stack ?? event.message;
            schedule({ level: "error", message, source });
        },
        true,
    );

    window.addEventListener("unhandledrejection", (event) => {
        schedule({
            level: "error",
            message: `Unhandled promise rejection: ${reasonToText(event.reason)}`,
            source: "unhandledrejection",
        });
    });
}
