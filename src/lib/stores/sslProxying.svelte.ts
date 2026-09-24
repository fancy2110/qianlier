/**
 * Per-host HTTPS decryption state.
 *
 * Mirrors the backend allow-list (`ssl_proxying_hosts`) and tracks which
 * hosts are currently decrypted without requiring a proxy restart. The master
 * `ssl_proxying_enabled` switch (global intercept) is read from the settings
 * store.
 */
import { invoke, isTauri } from "@tauri-apps/api/core";
import { settingsStore } from "./settingsStore";

/** Trim, drop a port/IPv6 brackets, lowercase (mirror of the backend rule). */
export function normalizeHost(raw: string): string {
    const trimmed = raw.trim();
    const value = trimmed.startsWith("[")
        ? (trimmed.slice(1).split("]")[0] ?? trimmed)
        : trimmed;
    const host =
        value.indexOf(":") >= 0 && value.match(/:/g)?.length === 1
            ? value.slice(0, value.lastIndexOf(":"))
            : value;
    return host.toLowerCase();
}

class SslProxyingStore {
    /** Hosts explicitly selected for MITM (persisted on the backend). */
    hosts = $state<Set<string>>(new Set());
    busy = $state<Set<string>>(new Set());

    /** Seed the host set from loaded settings (called once after load). */
    seed(hostList: string[]): void {
        this.hosts = new Set(hostList.map((host) => normalizeHost(host)));
    }

    /** True when global interception is on. */
    get globalEnabled(): boolean {
        return settingsStore.getState().settings.ssl_proxying_enabled;
    }

    /** Whether a host is currently decrypted (global switch or allow-list). */
    isDecrypted(rawHost: string): boolean {
        const host = normalizeHost(rawHost);
        return this.globalEnabled || this.hosts.has(host);
    }

    /**
     * Toggle MITM for a host. Persists via the backend command and hot-updates
     * a running proxy. Returns the new decryption state.
     */
    async toggleHost(rawHost: string): Promise<boolean> {
        const host = normalizeHost(rawHost);
        if (!host || this.busy.has(host)) return this.isDecrypted(host);

        const next = !this.isDecrypted(host);
        this.busy.add(host);
        try {
            if (isTauri()) {
                const decrypting = await invoke<boolean>(
                    "set_ssl_proxying_for_host",
                    { host, enabled: next },
                );
                if (decrypting) this.hosts.add(host);
                else this.hosts.delete(host);
                return decrypting;
            }
            // Browser preview: local-only state.
            if (next) this.hosts.add(host);
            else this.hosts.delete(host);
            return next;
        } catch (cause) {
            console.warn("set_ssl_proxying_for_host failed", cause);
            return this.isDecrypted(host);
        } finally {
            this.busy.delete(host);
        }
    }
}

export const sslProxying = new SslProxyingStore();
