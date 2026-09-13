/**
 * Shared confirmation dialog store. Replaces native window.confirm() so the
 * destructive-action affordance matches the design system and persists across
 * theme/language changes.
 */
export interface ConfirmOptions {
    title: string;
    message: string;
    confirmText?: string;
    cancelText?: string;
}

interface ActiveConfirm extends ConfirmOptions {
    resolve: (ok: boolean) => void;
}

class ConfirmStore {
    active = $state<ActiveConfirm | null>(null);

    confirm(options: ConfirmOptions): Promise<boolean> {
        return new Promise((resolve) => {
            this.active = { ...options, resolve };
        });
    }

    settle(ok: boolean): void {
        const active = this.active;
        this.active = null;
        active?.resolve(ok);
    }
}

export const confirmStore = new ConfirmStore();

export function confirmDialog(options: ConfirmOptions): Promise<boolean> {
    return confirmStore.confirm(options);
}
