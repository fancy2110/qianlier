<script lang="ts">
    import { invoke, isTauri } from "@tauri-apps/api/core";
    import { listen, type UnlistenFn } from "@tauri-apps/api/event";
    import { onDestroy, onMount } from "svelte";
    import { serviceStore } from "$lib/stores/serviceStore";
    import type {
        BreakpointDecision,
        BreakpointHit,
        BreakpointMessage,
    } from "$lib/types/traffic";

    let queue = $state<BreakpointHit[]>([]);
    let method = $state("");
    let url = $state("");
    let status = $state<number | undefined>();
    let headers = $state("{}");
    let body = $state("");
    let error = $state("");
    let unlisten: UnlistenFn | undefined;
    let active = $derived(queue[0]);

    function load(hit: BreakpointHit) {
        method = hit.message.method;
        url = hit.message.url;
        status = hit.message.status;
        headers = JSON.stringify(hit.message.headers, null, 2);
        body = hit.message.body ?? "";
        error = "";
    }

    async function respond(decision: BreakpointDecision) {
        if (!active) return;
        try {
            await invoke("breakpoint_respond", { id: active.id, decision });
            queue = queue.slice(1);
            if (queue[0]) load(queue[0]);
        } catch (cause) {
            error = String(cause);
        }
    }

    function editedMessage(): BreakpointMessage | null {
        try {
            const parsed = JSON.parse(headers) as Record<string, string[]>;
            error = "";
            return { method, url, status, headers: parsed, body };
        } catch {
            error =
                "Headers must be a JSON object whose values are string arrays.";
            return null;
        }
    }

    function editAndForward() {
        const message = editedMessage();
        if (message) respond({ action: "replace_and_forward", message });
    }

    const unsubscribeService = serviceStore.subscribe((state) => {
        if (state.status === "Idle" || state.status === "Failed") queue = [];
    });

    onMount(async () => {
        if (!isTauri()) return;
        unlisten = await listen<BreakpointHit>("breakpoint-hit", (event) => {
            const wasEmpty = queue.length === 0;
            queue = [...queue, event.payload];
            if (wasEmpty) load(event.payload);
        });
    });

    onDestroy(() => {
        unlisten?.();
        unsubscribeService();
    });
</script>

{#if active}
    <div class="breakpoint-backdrop">
        <dialog class="breakpoint-dialog" open aria-label="Breakpoint editor">
            <header>
                <strong
                    >{active.phase === "request" ? "Request" : "Response"} Breakpoint</strong
                ><span>{queue.length} pending</span>
            </header>
            <div class="breakpoint-fields">
                <input class="field" aria-label="Method" bind:value={method} />
                <input class="field" aria-label="URL" bind:value={url} />
                {#if active.phase === "response"}<input
                        class="field"
                        type="number"
                        min="100"
                        max="599"
                        aria-label="Status"
                        bind:value={status}
                    />{/if}
                <textarea
                    class="field headers"
                    aria-label="Headers"
                    bind:value={headers}></textarea>
                <textarea class="field body" aria-label="Body" bind:value={body}
                ></textarea>
            </div>
            {#if error}<div class="settings-notice error" role="alert">
                    {error}
                </div>{/if}
            <footer>
                <button
                    class="btn btn-sm danger"
                    onclick={() => respond({ action: "abort" })}>Abort</button
                >
                <span></span>
                <button
                    class="btn btn-sm"
                    onclick={() => respond({ action: "forward" })}
                    >Forward</button
                >
                <button class="btn btn-sm primary" onclick={editAndForward}
                    >Edit &amp; Forward</button
                >
            </footer>
        </dialog>
    </div>
{/if}
