/**
 * Schedule non-critical work so it never competes with first paint or the
 * startup critical path. The callback runs on the next idle period (always
 * after at least one frame has been painted), or after `timeout` so it still
 * happens promptly on busy machines.
 *
 * Use for deferred data loads that are not needed to render the initial shell
 * (e.g. system-proxy status, certificate notices, secondary settings).
 */

const FALLBACK_TIMEOUT_MS = 1500;

export function whenIdle(
    callback: () => void,
    options: { timeout?: number } = {},
): void {
    const timeout = options.timeout ?? FALLBACK_TIMEOUT_MS;

    // Always defer past the current frame so first paint is not delayed.
    const runAfterFrame = () => {
        const ric = (globalThis as {
            requestIdleCallback?: (cb: () => void, opts: { timeout: number }) => number;
        }).requestIdleCallback;

        if (ric) {
            ric(callback, { timeout });
        } else {
            setTimeout(callback, 1);
        }
    };

    if (typeof requestAnimationFrame === "function") {
        requestAnimationFrame(() => runAfterFrame());
    } else {
        setTimeout(runAfterFrame, 16);
    }
}
