<script lang="ts">
    import { confirmStore } from "$lib/stores/confirm.svelte";
    import { i18n } from "$lib/i18n/index.svelte";

    function onKeydown(e: KeyboardEvent): void {
        if (e.key === "Escape") confirmStore.settle(false);
        if (e.key === "Enter") confirmStore.settle(true);
    }
</script>

<svelte:window onkeydown={onKeydown} />

{#if confirmStore.active}
    <div
        class="backdrop"
        role="presentation"
        onmousedown={(e) => {
            if (e.target === e.currentTarget) confirmStore.settle(false);
        }}
    >
        <div
            class="modal confirm-dialog"
            role="dialog"
            aria-modal="true"
            aria-label={confirmStore.active.title}
        >
            <div class="confirm-body">
                <span class="confirm-ico" aria-hidden="true">
                    <svg
                        viewBox="0 0 24 24"
                        fill="none"
                        stroke="currentColor"
                        stroke-width="1.8"
                    >
                        <path d="M12 8.2v5" />
                        <circle cx="12" cy="16.6" r="0.6" fill="currentColor" />
                        <path
                            d="M10.3 3.9 2.6 17.5A2 2 0 0 0 4.3 20.5h15.4a2 2 0 0 0 1.7-3L13.7 3.9a2 2 0 0 0-3.4 0z"
                        />
                    </svg>
                </span>
                <div class="confirm-txt">
                    <h3>{confirmStore.active.title}</h3>
                    <p>{confirmStore.active.message}</p>
                </div>
            </div>
            <div class="modal-foot">
                <button class="tbtn" onclick={() => confirmStore.settle(false)}>
                    {confirmStore.active.cancelText ?? i18n.t("common.cancel")}
                </button>
                <button
                    class="tbtn primary"
                    onclick={() => confirmStore.settle(true)}
                >
                    {confirmStore.active.confirmText ??
                    i18n.t("common.confirm")}
                </button>
            </div>
        </div>
    </div>
{/if}
