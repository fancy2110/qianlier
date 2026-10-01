/**
 * Instrumented IPC + method-timing utilities.
 *
 * `invoke` here is a drop-in replacement for `@tauri-apps/api/core`'s `invoke`:
 * every call is timed from dispatch to settlement (the full round trip, which
 * matches the native `perf.method` span on the backend) and recorded in a
 * lightweight in-memory registry plus the console. Route all IPC through this
 * module so each method's duration is visible.
 *
 * For non-IPC work, wrap arbitrary code with {@link measure} or use
 * {@link timeAsync}/{@link timeSync}.
 */
import {
    invoke as tauriInvoke,
    isTauri as tauriIsTauri,
    type InvokeOptions,
} from "@tauri-apps/api/core";

export const isTauri = tauriIsTauri;

// ── Timing registry ─────────────────────────────────────────────────────────

export interface MethodStats {
    /** Method / command name. */
    name: string;
    /** Number of completed invocations. */
    count: number;
    /** Most recent duration in ms. */
    lastMs: number;
    /** Running total in ms. */
    totalMs: number;
    /** Slowest observed duration in ms. */
    maxMs: number;
}

export interface TimedEntry {
    name: string;
    ms: number;
    ok: boolean;
    at: number; // performance.now()
}

const MAX_RECENT = 300;
const recent: TimedEntry[] = [];
const stats = new Map<string, MethodStats>();

function record(name: string, ms: number, ok: boolean): void {
    recent.push({ name, ms, ok, at: performance.now() });
    if (recent.length > MAX_RECENT) recent.shift();

    const entry = stats.get(name);
    if (entry) {
        entry.count += 1;
        entry.lastMs = ms;
        entry.totalMs += ms;
        if (ms > entry.maxMs) entry.maxMs = ms;
    } else {
        stats.set(name, { name, count: 1, lastMs: ms, totalMs: ms, maxMs: ms });
    }

    // Console visibility. Keep on one line so it reads like a trace.
    const tag = ok ? "%c[perf]" : "%c[perf!]";
    const style = ok
        ? "color:#4ade80"
        : "color:#f87171";
    // eslint-disable-next-line no-console
    console.debug(tag, style, `${name}  ${ms.toFixed(3)} ms`);
}

/** Snapshot of aggregate stats, slowest methods first. */
export function getPerfStats(): MethodStats[] {
    return [...stats.values()].sort((a, b) => b.maxMs - a.maxMs);
}

/** Most recent timed calls, oldest first. */
export function getPerfRecent(): TimedEntry[] {
    return [...recent];
}

/** Clear collected stats (e.g. when starting a fresh measurement). */
export function resetPerf(): void {
    stats.clear();
    recent.length = 0;
}

// ── Instrumented invoke ─────────────────────────────────────────────────────

/** Drop-in replacement for tauri's `invoke` with per-call timing. */
export async function invoke<T>(
    cmd: string,
    args?: Record<string, unknown>,
    options?: InvokeOptions,
): Promise<T> {
    const start = performance.now();
    try {
        const value = await tauriInvoke<T>(cmd, args, options);
        record(cmd, performance.now() - start, true);
        return value;
    } catch (error) {
        record(cmd, performance.now() - start, false);
        throw error;
    }
}

// ── Generic method timing ───────────────────────────────────────────────────

/** Time an async function, recording and returning its value. */
export async function timeAsync<T>(name: string, fn: () => Promise<T>): Promise<T> {
    const start = performance.now();
    try {
        const value = await fn();
        record(name, performance.now() - start, true);
        return value;
    } catch (error) {
        record(name, performance.now() - start, false);
        throw error;
    }
}

/** Time a synchronous function, recording and returning its value. */
export function timeSync<T>(name: string, fn: () => T): T {
    const start = performance.now();
    try {
        const value = fn();
        record(name, performance.now() - start, true);
        return value;
    } catch (error) {
        record(name, performance.now() - start, false);
        throw error;
    }
}

/**
 * Decorator-style helper. Usage:
 *   const result = await measure("doThing", () => doThing());
 */
export function measure<T>(name: string, fn: () => T): T {
    return timeSync(name, fn);
}
