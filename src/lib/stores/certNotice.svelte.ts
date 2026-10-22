/**
 * Surfaces MITM certificate-trust problems emitted by the proxy backend.
 *
 * Two sources feed the banner:
 *  - passive: the backend emits a `proxy-notice` event when a client aborts a
 *    TLS handshake because it does not trust Qianlier's root CA;
 *  - proactive: whenever HTTPS inspection is enabled (app start, settings
 *    toggle, proxy start) we call `get_ca_status`, which verifies the root CA
 *    against the OS trust settings. Browsers often fail closed without any
 *    TLS alert, so the proactive check is what reliably guides installation.
 */
import { invoke, isTauri } from "$lib/utils/ipc";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type CertNoticeKind = "handshake" | "untrusted";

export interface CertNotice {
    id: number;
    kind: CertNoticeKind;
    host: string;
    reason: string;
}

interface ProxyNoticePayload {
    kind?: string;
    host?: string;
    client?: string;
    reason?: string;
}

interface CaStatus {
    exists: boolean;
    trusted: boolean;
    platformSupported: boolean;
    path: string;
}

/** Host used for the single proactive (non-host-specific) banner. */
const SYSTEM_HOST = "__ca_system__";

class CertNoticeStore {
    items = $state<CertNotice[]>([]);
    /** Last verified root-CA state; `null` until the first check completes. */
    caStatus = $state<CaStatus | null>(null);
    private nextId = 1;
    private unlisten: UnlistenFn | null = null;

    async startListening(): Promise<void> {
        if (!isTauri() || this.unlisten) return;
        this.unlisten = await listen<ProxyNoticePayload>("proxy-notice", (event) => {
            const payload = event.payload;
            if (payload?.kind !== "client_certificate_untrusted") return;
            this.pushHandshake(payload.host ?? "unknown host", payload.reason ?? "UnknownCA");
        });
    }

    /** Add a handshake-rejection notice, de-duplicated by host. */
    pushHandshake(host: string, reason: string): void {
        if (this.items.some((item) => item.kind === "handshake" && item.host === host)) return;
        this.items.push({ id: this.nextId++, kind: "handshake", host, reason });
    }

    /** Show (or refresh) the proactive "CA is not trusted" banner. */
    pushUntrusted(): void {
        if (!this.items.some((item) => item.kind === "untrusted")) {
            this.items.push({
                id: this.nextId++,
                kind: "untrusted",
                host: SYSTEM_HOST,
                reason: "NotTrusted",
            });
        }
    }

    /** Remove the proactive banner (e.g. right after trust was installed). */
    clearUntrusted(): void {
        this.items = this.items.filter((item) => item.kind !== "untrusted");
    }

    dismiss(id: number): void {
        this.items = this.items.filter((item) => item.id !== id);
    }

    clear(): void {
        this.items = [];
    }

    /**
     * Verify the root CA through the native command. When HTTPS inspection is
     * enabled and the certificate is not trusted yet, surface the install
     * banner immediately; clear it once trust is in place.
     */
    async checkCaTrust(inspectionEnabled: boolean): Promise<boolean> {
        if (!isTauri() || !inspectionEnabled) {
            this.clearUntrusted();
            return true;
        }
        const status = await this.refreshCaStatus();
        if (!status) return true;
        if (status.trusted) {
            this.clearUntrusted();
        } else {
            this.pushUntrusted();
        }
        return status.trusted;
    }

    /**
     * Refresh the cached root-CA state without touching the banner. Settings
     * uses this to report the real trust state instead of assuming it.
     */
    async refreshCaStatus(): Promise<CaStatus | null> {
        if (!isTauri()) return null;
        try {
            const status = await invoke<CaStatus>("get_ca_status");
            this.caStatus = status;
            return status;
        } catch (cause) {
            // Do not nag on transient command failures.
            console.warn("get_ca_status failed", cause);
            return null;
        }
    }

    /** Install + trust the root CA through the macOS keychain command. */
    async install(): Promise<string> {
        return invoke<string>("install_ca_trust");
    }
}

export const certNotice = new CertNoticeStore();
