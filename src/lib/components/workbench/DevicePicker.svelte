<script lang="ts">
    import { onDestroy } from "svelte";
    import { i18n } from "$lib/i18n/index.svelte";
    import { toast } from "$lib/stores/toast.svelte";
    import { captureScope } from "$lib/stores/captureScope.svelte";

    let open = $state(false);
    let buttonEl = $state<HTMLButtonElement | null>(null);
    let popEl = $state<HTMLDivElement | null>(null);
    let popStyle = $state("");

    const label = $derived(
        captureScope.deviceCount === 0
            ? i18n.t("device.all")
            : i18n.t("device.multi", { n: captureScope.deviceCount }),
    );

    function toggle() {
        open = !open;
        if (open) {
            void captureScope.refreshLiveDevices();
            requestAnimationFrame(place);
        }
    }

    function place() {
        if (!buttonEl || !popEl) return;
        const rect = buttonEl.getBoundingClientRect();
        const width = 300;
        const left = Math.max(10, Math.min(rect.left, window.innerWidth - width - 10));
        const top = Math.min(rect.bottom + 6, window.innerHeight - popEl.offsetHeight - 10);
        popStyle = `left:${left}px;top:${top}px;width:${width}px`;
    }

    function onDocClick(event: MouseEvent) {
        if (!open) return;
        if (popEl?.contains(event.target as Node) || buttonEl?.contains(event.target as Node)) return;
        open = false;
    }
    function onKey(event: KeyboardEvent) {
        if (event.key === "Escape") open = false;
    }

    $effect(() => {
        if (open) {
            document.addEventListener("click", onDocClick, true);
            document.addEventListener("keydown", onKey);
            window.addEventListener("resize", place);
            return () => {
                document.removeEventListener("click", onDocClick, true);
                document.removeEventListener("keydown", onKey);
                window.removeEventListener("resize", place);
            };
        }
    });
    onDestroy(() => (open = false));

    function pick(id: string, name: string) {
        const ok = captureScope.toggleDevice(id);
        if (!ok) toast(i18n.t("device.offToast", { name }));
    }
</script>

<button
    bind:this={buttonEl}
    type="button"
    class="scope-btn"
    aria-haspopup="true"
    aria-expanded={open}
    title={i18n.t("device.title")}
    onclick={toggle}
>
    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
        <rect x="7" y="2.5" width="10" height="19" rx="2.2" />
        <path d="M11 18.5h2" />
    </svg>
    <b>{label}</b>
    <svg class="caret" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2">
        <path d="m6 9 6 6 6-6" />
    </svg>
</button>

{#if open}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions, a11y_click_events_have_key_events -->
    <div bind:this={popEl} class="scope-pop dev-pop" role="dialog" tabindex="-1" aria-label={i18n.t("device.title")} style={popStyle} onclick={(e) => e.stopPropagation()}>
        <div class="sp-title">
            <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="1.7">
                <rect x="7" y="2.5" width="10" height="19" rx="2.2" />
                <path d="M11 18.5h2" />
            </svg>
            {i18n.t("device.title")}
            <span class="count-pill">{captureScope.deviceCount}</span>
        </div>
        <div class="scope-list">
            {#each captureScope.deviceList as device (device.id)}
                <!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events -->
                <label
                    class="sp-app dev-row"
                    class:offline={!device.connected}
                    class:checked={captureScope.isDeviceOn(device.id)}
                >
                    <span class="sp-ico">
                        {#if device.kind === "ios"}
                            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                                <rect x="8" y="2.5" width="8" height="19" rx="2.2" />
                                <path d="M11.5 18.5h1" />
                            </svg>
                        {:else}
                            <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.7">
                                <path d="M7.5 9.5v6a2 2 0 0 0 2 2h5a2 2 0 0 0 2-2v-6" />
                                <path d="M7.5 9.5a4.5 4.5 0 0 1 9 0" />
                                <path d="M9 7l-1-2M15 7l1-2M8 12.2h.01M16 12.2h.01" />
                            </svg>
                        {/if}
                    </span>
                    <span class="sp-meta">
                        <span class="sp-name">
                            {device.name}
                            <span class="dev-conn" class:on={device.connected}>
                                {device.connected ? i18n.t("device.connected") : i18n.t("device.disconnected")}
                            </span>
                        </span>
                        <span class="sp-id">{device.sub}</span>
                    </span>
                    <input
                        type="checkbox"
                        checked={captureScope.isDeviceOn(device.id)}
                        aria-label={device.name}
                        onchange={() => pick(device.id, device.name)}
                    />
                </label>
            {/each}
        </div>
        <div class="sp-hint">{i18n.t("device.hint")}</div>
    </div>
{/if}
