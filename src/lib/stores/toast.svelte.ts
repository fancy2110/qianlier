/** Imperative toast queue matching the design-system `.toast` affordance. */
export interface ToastItem {
    id: number;
    message: string;
}

class ToastStore {
    items = $state<ToastItem[]>([]);
    private nextId = 1;

    show(message: string, durationMs = 2200): void {
        const id = this.nextId++;
        this.items.push({ id, message });
        setTimeout(() => this.dismiss(id), durationMs);
    }

    dismiss(id: number): void {
        const idx = this.items.findIndex((it) => it.id === id);
        if (idx >= 0) this.items.splice(idx, 1);
    }
}

export const toastStore = new ToastStore();

export function toast(message: string): void {
    toastStore.show(message);
}
