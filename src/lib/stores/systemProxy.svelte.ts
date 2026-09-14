/**
 * System proxy state shared by the capture toolbar mini-switch and the
 * settings page, so both surfaces always reflect the real macOS network
 * service state (and each other's toggles).
 *
 * Browser preview flips a local mock (gated by !isTauri); the Tauri build
 * reads/writes through the `system_proxy` IPC commands backed by
 * /usr/sbin/networksetup, and refreshes whenever the proxy service starts
 * or stops (start_proxy may auto-enable, stop_proxy always restores).
 */
import { invoke, isTauri } from "@tauri-apps/api/core";
import type { SystemProxyStatus } from "$lib/types/settings";
import { serviceStore } from "$lib/stores/serviceStore";
import { settingsStore } from "$lib/stores/settingsStore";

class SystemProxyStore {
    status = $state<SystemProxyStatus | null>(null);
    busy = $state(false);
    /** Preview-only switch state; never consulted in the Tauri build. The
     *  prototype defaults to on (store flag "ql-sysproxy" !== "0"). */
    previewOn = $state(true);
    private lastRunning: boolean | null = null;

    constructor() {
        if (isTauri()) {
            void this.refresh();
            serviceStore.subscribe(({ isRunning }) => {
                if (this.lastRunning !== null && this.lastRunning !== isRunning) {
                    void this.refresh();
                }
                this.lastRunning = isRunning;
            });
        }
    }

    get managed(): boolean {
        if (!isTauri()) return this.previewOn;
        return !!this.status?.managed;
    }

    /** Network service the switch would manage ("Wi-Fi" by default). */
    get service(): string {
        const managed = this.status?.managed?.service;
        if (managed) return managed;
        const services = this.status?.services ?? [];
        const preferred = ["Wi-Fi", "Wi Fi", "WLAN", "Ethernet"];
        for (const wanted of preferred) {
            const found = services.find((s) =>
                s.toLowerCase() === wanted.toLowerCase(),
            );
            if (found) return found;
        }
        return services[0] ?? "Wi-Fi";
    }

    get available(): boolean {
        return isTauri() ? this.status !== null : true;
    }

    get endpoint(): string {
        const port = settingsStore.getState().settings.http_port ?? 8080;
        return `127.0.0.1:${port}`;
    }

    async refresh(): Promise<void> {
        if (!isTauri()) return;
        try {
            this.status = await invoke<SystemProxyStatus>(
                "get_system_proxy_status",
            );
        } catch {
            this.status = null;
        }
    }

    async setManaged(next: boolean): Promise<void> {
        if (this.busy) return;
        if (!isTauri()) {
            this.previewOn = next;
            return;
        }
        this.busy = true;
        try {
            if (next) {
                if (isTauri() && !serviceStore.getState().isRunning) {
                    // Never point macOS at a port nobody listens on: bring the
                    // capture service up first, then bind the system proxy.
                    await serviceStore.getState().start();
                    if (!serviceStore.getState().isRunning) {
                        throw new Error(
                            serviceStore.getState().lastError
                                ?? "Proxy service failed to start",
                        );
                    }
                }
                this.status = await invoke<SystemProxyStatus>(
                    "enable_system_proxy",
                    { service: this.service },
                );
            } else {
                await invoke("disable_system_proxy");
                await this.refresh();
            }
        } finally {
            this.busy = false;
        }
    }
}

export const systemProxy = new SystemProxyStore();
