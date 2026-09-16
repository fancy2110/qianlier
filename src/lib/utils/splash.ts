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
const FADE_OUT_MS = 200;

let shellReady = false;
let recordsReady = false;
let dismissed = false;
let fallbackTimer: ReturnType<typeof setTimeout> | undefined;

export function markShellReady(): void {
    shellReady = true;
    startupMark("splash_shell_ready");
    maybeDismiss();
}

export function markRecordsReady(): void {
    if (recordsReady) return;
    recordsReady = true;
    startupMark("splash_records_ready");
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
