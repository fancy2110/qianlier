/**
 * System proxy state shared by the capture toolbar mini-switch and the
 * settings page, so both surfaces always reflect the real macOS network
 * service state (and each other's toggles).
 *
 * Browser preview flips a local mock (gated by !isTauri); the Tauri build
 * reads/writes through the `system_proxy` IPC commands backed by
 * /usr/sbin/networksetup. The switch is independent of proxy start/stop:
 * enabling never starts the proxy, and stopping the proxy never restores
 * macOS settings; the status refreshes alongside service state changes.
 */
import { invoke, isTauri } from "$lib/utils/ipc";
import { whenIdle } from "$lib/utils/idle";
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
            // Initial status shells out to networksetup (~hundreds of ms); it is
            // not needed for first paint, so defer it to an idle period.
            whenIdle(() => void this.refresh());
            serviceStore.subscribe(({ isRunning }) => {
                if (this.lastRunning !== null && this.lastRunning !== isRunning) {
                    void this.refresh();
                }
                this.lastRunning = isRunning;
            });
            settingsStore.subscribe(() => {
                void this.refresh();
            });
        }
    }

    get managed(): boolean {
        if (!isTauri()) return this.previewOn;
        return !!this.status?.managed;
    }

    get endpointReady(): boolean {
        if (!isTauri()) return true;
        return this.status?.diagnostics.endpoint_ready ?? false;
    }

    get hasConflict(): boolean {
        const diagnostics = this.status?.diagnostics;
        return !!diagnostics && (
            diagnostics.competing_proxy
            || diagnostics.external_conflict
            || diagnostics.recovery_stale
        );
    }

    get statusDetail(): string | null {
        const diagnostics = this.status?.diagnostics;
        if (!diagnostics || !isTauri()) return null;
        if (diagnostics.recovery_stale) return "recovery_stale";
        if (this.managed && !diagnostics.endpoint_ready) return "endpoint_unreachable";
        if (diagnostics.competing_proxy) return "competing_proxy";
        if (diagnostics.external_conflict) return "external_conflict";
        if (this.managed && diagnostics.endpoint_ready) return "managed_ready";
        return null;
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
                // Independent switch: do not start the proxy implicitly. The
                // backend validates that 127.0.0.1:http(s)_port is reachable
                // and returns a clear error when the proxy is not running.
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
