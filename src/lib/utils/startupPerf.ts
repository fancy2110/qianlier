import { invoke, isTauri } from "@tauri-apps/api/core";

/**
 * Startup marks are emitted both to the console (`startup.ui.*`) and, inside
 * Tauri, relayed to the native process-wide timeline via the `startup_stage`
 * command, so backend/webview stages share one `since_process_ms` axis.
 *
 * The native timeline aligns `performance.now()` (whose origin is
 * `performance.timeOrigin` ≈ navigation start) to its own process clock on the
 * first relayed mark. Relay is fire-and-forget: instrumentation must never
 * block startup or change behavior when the backend is unavailable
 * (browser preview).
 */
const appStart = performance.now();

function relayToBackend(stage: string, perfNowMs: number): void {
    if (!isTauri()) return;
    const invokeWallMs = Date.now();
    void invoke("startup_stage", {
        stage,
        uiElapsedMs: perfNowMs,
        markWallMs: Date.now(),
        invokeWallMs,
    }).catch(() => {
        /* backend may not exist yet for very early marks; ignore */
    });
}

export function startupMark(stage: string, startedAt: number = appStart, meta = "") {
    const now = performance.now();
    const elapsedMs = Math.round(now - startedAt);
    const totalMs = Math.round(now - appStart);
    const suffix = meta ? ` ${meta}` : "";
    console.info(
        `startup.ui.${stage} elapsed_ms=${elapsedMs} total_ms=${totalMs}${suffix}`,
    );
    relayToBackend(stage, now);
}

export function startupNow(): number {
    return performance.now();
}

/**
 * Emit browser navigation/paint milestones (responseEnd, domInteractive,
 * domComplete, first-paint, FCP) onto the startup timeline. Safe to call once
 * after mount.
 */
export function startupMarkNavigationTimeline(): void {
    try {
        const nav = performance.getEntriesByType(
            "navigation",
        )[0] as PerformanceNavigationTiming | undefined;
        if (nav) {
            const send = (stage: string, value: number) => {
                if (!Number.isFinite(value) || value <= 0) return;
                console.info(
                    `startup.ui.${stage} since_nav_start_ms=${Math.round(value)}`,
                );
                // `value` is already on the performance.now() axis.
                relayToBackend(stage, value);
            };
            send("nav_response_end", nav.responseEnd);
            send("nav_dom_interactive", nav.domInteractive);
            send("nav_dom_complete", nav.domComplete);
            send("nav_load_event_end", nav.loadEventEnd);
        }
        for (const paint of performance.getEntriesByType("paint")) {
            const stage =
                paint.name === "first-contentful-paint"
                    ? "paint_fcp"
                    : "paint_first_paint";
            console.info(
                `startup.ui.${stage} since_nav_start_ms=${Math.round(paint.startTime)}`,
            );
            relayToBackend(stage, paint.startTime);
        }
    } catch {
        /* performance timeline unavailable */
    }
}
