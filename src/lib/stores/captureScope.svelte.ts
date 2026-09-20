/**
 * Capture-scope state shared by the toolbar device/scope pickers and the
 * session-list filter (prototype `QL.state.devices` / `scopeApps`).
 *
 * Browser preview is seeded from the design catalog; the Tauri build reads
 * connected devices from the tunnel gateway status. Scope selection itself
 * is a UI-only capture filter (the engine keeps the full record set).
 */
import { isTauri } from "@tauri-apps/api/core";
import {
    DESIGN_APPS,
    DESIGN_DEVICES,
    DESIGN_SCOPE_FILTERS,
    type DesignApp,
} from "$lib/fixtures/design/apps";
import { getTunnelGatewayStatus } from "$lib/services/deviceGateway";

export interface ScopeApp {
    id: string;
    name: string;
    sub: string;
    group: "local" | "tunnel";
    icon: string;
    short: string | { "zh-CN": string; en: string };
}

export interface ScopeDevice {
    id: string;
    key: string;
    name: string;
    sub: string;
    kind: "android" | "ios";
    connected: boolean;
}

export interface ScopeFilter {
    id: string;
    name: { "zh-CN": string; en: string };
    apps: string[];
}

class CaptureScopeStore {
    /** Selected tunnel device ids. */
    devices = $state<Set<string>>(
        new Set(DESIGN_DEVICES.filter((d) => d.connected).map((d) => d.id)),
    );
    /** Bound app ids; empty means capture everything. */
    apps = $state<Set<string>>(new Set());
    filters = $state<ScopeFilter[]>(DESIGN_SCOPE_FILTERS);
    liveDevices = $state<ScopeDevice[] | null>(null);

    get isTauri(): boolean {
        return isTauri();
    }

    get deviceList(): ScopeDevice[] {
        return (
            this.liveDevices ??
            DESIGN_DEVICES.map((d) => ({ ...d }))
        );
    }

    get catalogApps(): ScopeApp[] {
        const prefixes = new Set(
            this.deviceList
                .filter((d) => this.devices.has(d.id))
                .map((d) => d.key),
        );
        // Tunnelled apps only show for selected devices (visibleTunnelApps).
        return DESIGN_APPS.filter(
            (a) => a.group === "local" || prefixes.has(a.id.split("/")[0]),
        ).map(toScopeApp);
    }

    get deviceCount(): number {
        return this.devices.size;
    }

    hasApp(id: string): boolean {
        return this.apps.has(id);
    }

    toggleApp(id: string): void {
        const next = new Set(this.apps);
        if (next.has(id)) next.delete(id);
        else next.add(id);
        this.apps = next;
    }

    clearApps(): void {
        this.apps = new Set();
    }

    /** True when an app record passes the active scope (empty set = all). */
    allows(appId: string | undefined): boolean {
        if (this.apps.size === 0) return true;
        return !!appId && this.apps.has(appId);
    }

    groupSelected(group: "local" | "tunnel"): "all" | "some" | "none" {
        const items = this.catalogApps.filter((a) => a.group === group);
        const picked = items.filter((a) => this.apps.has(a.id)).length;
        if (picked === 0) return "none";
        return picked === items.length ? "all" : "some";
    }

    toggleGroup(group: "local" | "tunnel"): void {
        const items = this.catalogApps.filter((a) => a.group === group);
        const next = new Set(this.apps);
        const allOn = this.groupSelected(group) === "all";
        for (const item of items) {
            if (allOn) next.delete(item.id);
            else next.add(item.id);
        }
        this.apps = next;
    }

    isDeviceOn(id: string): boolean {
        return this.devices.has(id);
    }

    toggleDevice(id: string): boolean {
        const device = this.deviceList.find((d) => d.id === id);
        if (!device) return false;
        if (!this.devices.has(id) && !device.connected) return false;
        const next = new Set(this.devices);
        if (next.has(id)) {
            next.delete(id);
            this.pruneDeviceApps(id);
        } else {
            next.add(id);
        }
        this.devices = next;
        return true;
    }

    private pruneDeviceApps(deviceId: string): void {
        const device = this.deviceList.find((d) => d.id === deviceId);
        if (!device) return;
        const next = new Set(this.apps);
        let changed = false;
        for (const app of DESIGN_APPS) {
            if (
                app.group === "tunnel" &&
                app.id.startsWith(`${device.key}/`) &&
                next.has(app.id)
            ) {
                next.delete(app.id);
                changed = true;
            }
        }
        if (changed) this.apps = next;
    }

    filterActive(filter: ScopeFilter): boolean {
        return (
            filter.apps.length === this.apps.size &&
            filter.apps.every((id) => this.apps.has(id))
        );
    }

    applyFilter(filter: ScopeFilter): void {
        // Selecting a saved filter may enable devices its tunnel apps live on.
        for (const id of filter.apps) {
            const device = this.deviceList.find((d) =>
                id.startsWith(`${d.key}/`),
            );
            if (device) this.devices = new Set(this.devices).add(device.id);
        }
        this.apps = new Set(filter.apps);
    }

    saveCurrentFilter(name: string): void {
        if (!this.apps.size) return;
        const apps = [...this.apps];
        const idx = this.filters.findIndex((f) => f.name.en === name);
        if (idx >= 0) this.filters[idx] = { ...this.filters[idx], apps };
        else
            this.filters = [
                ...this.filters,
                {
                    id: `f-${Date.now().toString(36)}`,
                    name: { "zh-CN": name, en: name },
                    apps,
                },
            ];
    }

    deleteFilter(id: string): void {
        this.filters = this.filters.filter((f) => f.id !== id);
    }

    /** Tauri: refresh connected devices from the live tunnel gateway. */
    async refreshLiveDevices(): Promise<void> {
        if (!isTauri()) return;
        try {
            const status = await getTunnelGatewayStatus();
            this.liveDevices = status.devices.map((d, index) => ({
                id: d.deviceId,
                key: `app.${d.deviceId.replace(/[^a-z0-9]+/gi, "").toLowerCase()}`,
                name: d.deviceName,
                sub: d.connected ? `active streams ${d.activeStreams}` : "offline",
                kind: index === 0 ? "android" : "ios",
                connected: d.connected,
            }));
        } catch {
            this.liveDevices = null;
        }
    }
}

function toScopeApp(app: DesignApp): ScopeApp {
    return {
        id: app.id,
        name: app.name,
        sub: app.sub,
        group: app.group,
        icon: app.icon,
        short: app.short,
    };
}

export const captureScope = new CaptureScopeStore();
