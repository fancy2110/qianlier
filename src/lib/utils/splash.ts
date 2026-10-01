import { startupMark } from "./startupPerf";

/**
 * Controls the inline splash element declared in `index.html`. The splash is
 * pure HTML/CSS (rendered before any JS executes), so dismissal is the only JS
 * responsibility: wait until the shell mounted and the first traffic-list load
 * settled (success or fallback), then fade it out and remove it from the DOM.
 */

const SPLASH_ID = "app-splash";
/** Safety net: never trap the user behind the splash if readiness stalls. */
const FALLBACK_TIMEOUT_MS = 8000;
// Keep in sync with the `#app-splash` opacity transition in index.html.
const FADE_OUT_MS = 140;

let shellReady = false;
let recordsReady = false;
let dismissed = false;
let fallbackTimer: ReturnType<typeof setTimeout> | undefined;

const STAGE_SELECTOR = ".splash-stage";
const PERCENT_SELECTOR = ".splash-percent";

/** Clamp a raw progress fraction onto [0, 1]. */
export function clampProgress(frac: number): number {
    if (!Number.isFinite(frac)) return 0;
    return Math.max(0, Math.min(1, frac));
}

/** Format a progress fraction as an integer percentage label ("72%"). */
export function formatProgressPercent(frac: number): string {
    return `${Math.round(clampProgress(frac) * 100)}%`;
}

/**
 * Advance the splash progress ring and stage label. `frac` is clamped to
 * [0, 1]; the first non-zero call switches the ring from the indeterminate
 * rotating arc to the determinate gradient ring.
 */
export function setSplashProgress(frac: number, stage?: string): void {
    const el = document.getElementById(SPLASH_ID);
    if (!el || dismissed) return;
    const clamped = clampProgress(frac);
    el.classList.add("determinate");
    el.style.setProperty("--progress", String(clamped));
    const percent = el.querySelector(PERCENT_SELECTOR);
    if (percent) percent.textContent = formatProgressPercent(clamped);
    if (stage) {
        const label = el.querySelector(STAGE_SELECTOR);
        if (label) label.textContent = stage;
    }
}

export function markShellReady(): void {
    shellReady = true;
    startupMark("splash_shell_ready");
    setSplashProgress(0.72, "正在加载会话");
    maybeDismiss();
}

export function markRecordsReady(): void {
    if (recordsReady) return;
    recordsReady = true;
    startupMark("splash_records_ready");
    setSplashProgress(1, "启动完成");
    maybeDismiss();
}

function maybeDismiss(): void {
    if (dismissed || !shellReady || !recordsReady) return;
    dismiss("ready");
}

function dismiss(reason: string): void {
    if (dismissed) return;
    dismissed = true;
    if (fallbackTimer) clearTimeout(fallbackTimer);

    const el = document.getElementById(SPLASH_ID);
    if (!el) {
        startupMark("splash_dismissed", undefined, `reason=${reason}_missing`);
        return;
    }
    el.classList.add("removing");
    startupMark("splash_fade_start", undefined, `reason=${reason}`);
    setTimeout(() => {
        el.remove();
        startupMark("splash_removed", undefined, `reason=${reason}`);
    }, FADE_OUT_MS);
}

/** Arm the fallback timer once during app bootstrap. */
export function armSplashFallback(): void {
    fallbackTimer = setTimeout(() => dismiss("timeout"), FALLBACK_TIMEOUT_MS);
}
