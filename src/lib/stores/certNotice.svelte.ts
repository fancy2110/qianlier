/**
 * Surfaces MITM certificate-trust problems emitted by the proxy backend.
 *
 * When a client aborts the TLS handshake because it does not trust Qianlier's
 * root CA, the backend emits a `proxy-notice` event; the UI shows a dismissible
 * banner guiding the user to install the certificate instead of failing
 * HTTPS inspection silently.
 */
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface CertNotice {
    id: number;
    host: string;
    reason: string;
}

interface ProxyNoticePayload {
    kind?: string;
    host?: string;
    client?: string;
    reason?: string;
}

class CertNoticeStore {
    items = $state<CertNotice[]>([]);
    private nextId = 1;
    private unlisten: UnlistenFn | null = null;

    async startListening(): Promise<void> {
        if (!isTauri() || this.unlisten) return;
        this.unlisten = await listen<ProxyNoticePayload>("proxy-notice", (event) => {
            const payload = event.payload;
            if (payload?.kind !== "client_certificate_untrusted") return;
            this.push(payload.host ?? "unknown host", payload.reason ?? "UnknownCA");
        });
    }

    /** Add a notice, de-duplicated by host so a flaky client does not spam. */
    push(host: string, reason: string): void {
        if (this.items.some((item) => item.host === host)) return;
        this.items.push({ id: this.nextId++, host, reason });
    }

    dismiss(id: number): void {
        this.items = this.items.filter((item) => item.id !== id);
    }

    clear(): void {
        this.items = [];
    }

    /** Install + trust the root CA through the macOS keychain command. */
    async install(): Promise<string> {
        return invoke<string>("install_ca_trust");
    }
}

export const certNotice = new CertNoticeStore();
