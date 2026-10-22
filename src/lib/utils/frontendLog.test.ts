import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

const invokeMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
    invoke: (...args: unknown[]) => invokeMock(...args),
}));

type ErrorListener = (event: {
    filename?: string;
    lineno?: number;
    colno?: number;
    message: string;
    error?: { stack?: string };
}) => void;
type RejectionListener = (event: { reason: unknown }) => void;

function installFakeWindow() {
    const errorListeners: ErrorListener[] = [];
    const rejectionListeners: RejectionListener[] = [];
    const fakeWindow = {
        addEventListener: (type: string, listener: unknown) => {
            if (type === "error") errorListeners.push(listener as ErrorListener);
            if (type === "unhandledrejection") {
                rejectionListeners.push(listener as RejectionListener);
            }
        },
    };
    // The module reads `window` at registration time.
    (globalThis as Record<string, unknown>).window = fakeWindow;
    return {
        emitError(event: Parameters<ErrorListener>[0]) {
            errorListeners.forEach((listener) => listener(event));
        },
        emitRejection(reason: unknown) {
            rejectionListeners.forEach((listener) => listener({ reason }));
        },
    };
}

async function registerFresh() {
    vi.resetModules();
    invokeMock.mockReset();
    invokeMock.mockResolvedValue(undefined);
    const target = installFakeWindow();
    const mod = await import("./frontendLog");
    mod.registerFrontendLogForwarding();
    return target;
}

describe("registerFrontendLogForwarding", () => {
    beforeEach(() => {
        vi.useFakeTimers();
    });

    afterEach(() => {
        vi.useRealTimers();
        delete (globalThis as Record<string, unknown>).window;
    });

    it("forwards an uncaught error immediately", async () => {
        const target = await registerFresh();
        target.emitError({
            filename: "https://example/app.js",
            lineno: 12,
            colno: 3,
            message: "boom",
        });

        expect(invokeMock).toHaveBeenCalledTimes(1);
        expect(invokeMock).toHaveBeenCalledWith("write_frontend_log", {
            level: "error",
            message: "boom",
            source: "https://example/app.js:12:3",
        });
    });

    it("prefers the error stack and formats promise rejections", async () => {
        const target = await registerFresh();
        target.emitError({ message: "ignored", error: { stack: "stack-trace" } });
        target.emitRejection("rejected reason");
        await vi.advanceTimersByTimeAsync(1001);

        expect(invokeMock).toHaveBeenNthCalledWith(1, "write_frontend_log", {
            level: "error",
            message: "stack-trace",
            source: "undefined:undefined:undefined",
        });
        expect(invokeMock).toHaveBeenNthCalledWith(2, "write_frontend_log", {
            level: "error",
            message: "Unhandled promise rejection: rejected reason",
            source: "unhandledrejection",
        });
    });

    it("coalesces a burst and flushes only the latest queued item", async () => {
        const target = await registerFresh();
        target.emitError({ message: "first" });
        target.emitError({ message: "second" });
        target.emitError({ message: "third" });

        // The burst only forwards immediately once; nothing more before 1s.
        expect(invokeMock).toHaveBeenCalledTimes(1);
        await vi.advanceTimersByTimeAsync(999);
        expect(invokeMock).toHaveBeenCalledTimes(1);

        await vi.advanceTimersByTimeAsync(2);
        expect(invokeMock).toHaveBeenCalledTimes(2);
        expect(invokeMock.mock.calls[1][1]).toMatchObject({ message: "third" });
    });

    it("stops forwarding after the per-session cap", async () => {
        const target = await registerFresh();
        for (let i = 0; i < 60; i += 1) {
            target.emitError({ message: `error-${i}` });
            await vi.advanceTimersByTimeAsync(1001);
        }
        expect(invokeMock).toHaveBeenCalledTimes(50);
    });
});
