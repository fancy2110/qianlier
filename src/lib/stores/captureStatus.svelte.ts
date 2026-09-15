/**
 * Capture-route footer status shared between CaptureRoute and AppStatusBar.
 *
 * Browser preview pins the design values (en0 / no filter / #1842); the
 * Tauri build reflects the real selected interface, BPF filter, running
 * state and selected packet number.
 */
class CaptureStatusStore {
    running = $state(false);
    iface = $state("");
    filter = $state("");
    selectedNo = $state<number | null>(null);

    setStatus(next: Partial<{
        running: boolean;
        iface: string;
        filter: string;
        selectedNo: number | null;
    }>): void {
        if (next.running !== undefined) this.running = next.running;
        if (next.iface !== undefined) this.iface = next.iface;
        if (next.filter !== undefined) this.filter = next.filter;
        if (next.selectedNo !== undefined) this.selectedNo = next.selectedNo;
    }
}

export const captureStatus = new CaptureStatusStore();