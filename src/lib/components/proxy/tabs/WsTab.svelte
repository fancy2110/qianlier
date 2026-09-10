<script lang="ts">
    import type { WsFramePayload } from "$lib/types/traffic";

    let {
        ws_frame,
        ws_frames,
    }: { ws_frame: WsFramePayload; ws_frames?: WsFramePayload[] } =
        $props();

    // Connection-level frame stream when present; otherwise single frame.
    let frames = $derived(
        ws_frames && ws_frames.length > 0 ? ws_frames : [ws_frame],
    );
    let selectedSeq = $state<number | null>(null);
    let active = $derived(
        frames.find((f) => f.sequence === selectedSeq) ??
            frames[frames.length - 1] ??
            ws_frame,
    );

    function selectFrame(frame: WsFramePayload) {
        selectedSeq = frame.sequence;
    }

    let direction = $derived(active.from_client ? "→ sent" : "← received");
    let directionClass = $derived(
        active.from_client ? "dir-sent" : "dir-recv",
    );

    /**
     * Build hex dump rows from payload bytes.
     * Each row: offset (8 hex digits), 16 hex bytes, 16 ASCII chars.
     */
    let hexRows = $derived(() => {
        const bytes = active.payload_bytes;
        if (!bytes || bytes.length === 0) return [];
        const rows: { offset: string; hex: string; ascii: string }[] = [];
        const max = Math.min(bytes.length, 512);
        for (let i = 0; i < max; i += 16) {
            const chunk = bytes.slice(i, i + 16);
            const offset = i.toString(16).padStart(8, "0");
            const hex = chunk
                .map((b) => b.toString(16).padStart(2, "0"))
                .join(" ");
            const ascii = chunk
                .map((b) =>
                    b >= 0x20 && b <= 0x7e ? String.fromCharCode(b) : ".",
                )
                .join("");
            rows.push({ offset, hex, ascii });
        }
        return rows;
    });

    function opcodeColor(opcode: number): string {
        switch (opcode) {
            case 1:
                return "var(--green)";
            case 2:
                return "var(--blue)";
            case 8:
                return "var(--amber)";
            case 9:
                return "var(--violet)";
            case 10:
                return "var(--cyan)";
            default:
                return "var(--text-muted)";
        }
    }
</script>

<div class="ws-tab">
    {#if frames.length > 1}
        <!-- Connection-level frame timeline -->
        <section class="card">
            <h3 class="card-title">
                Frames
                <span class="text-dim">({frames.length} on this connection)</span>
            </h3>
            <div class="ws-frame-list">
                {#each frames as frame (frame.sequence)}
                    <button
                        class="ws-frame-row {frame.from_client
                            ? "dir-sent"
                            : "dir-recv"}"
                        class:active={frame.sequence === active.sequence}
                        onclick={() => selectFrame(frame)}
                    >
                        <span class="ws-frame-seq">#{frame.sequence}</span>
                        <span
                            class="ws-frame-op"
                            style="color:{opcodeColor(frame.opcode)}"
                            >{frame.opcode_label}</span
                        >
                        <span class="ws-frame-dir">
                            {frame.from_client ? "→" : "←"}
                        </span>
                        <span class="ws-frame-size">
                            {frame.payload_bytes.length} B
                        </span>
                    </button>
                {/each}
            </div>
        </section>
    {/if}

    <!-- Frame info card -->
    <section class="card">
        <h3 class="card-title">Frame #{active.sequence}</h3>
        <div class="kv-row">
            <span class="kv-key">Opcode</span>
            <span class="kv-val" style="color:{opcodeColor(active.opcode)}"
                >{active.opcode_label} (0x{active.opcode
                    .toString(16)
                    .padStart(2, "0")})</span
            >
        </div>
        <div class="kv-row">
            <span class="kv-key">Direction</span>
            <span class="kv-val {directionClass}">{direction}</span>
        </div>
        <div class="kv-row">
            <span class="kv-key">FIN</span>
            <span class="kv-val"
                >{active.is_final ? "✓ Final" : "✗ Fragment"}</span
            >
        </div>
        <div class="kv-row">
            <span class="kv-key">Masked</span>
            <span class="kv-val">{active.is_masked ? "✓ Yes" : "✗ No"}</span>
        </div>
    </section>

    <!-- Payload preview -->
    <section class="card">
        <h3 class="card-title">
            Payload
            <span class="text-dim">({active.payload_bytes.length} bytes)</span>
        </h3>
        {#if hexRows().length > 0}
            <div class="hex-dump">
                {#each hexRows() as row}
                    <div class="hex-line">
                        <span class="hex-offset">{row.offset}</span>
                        <code class="hex-bytes">{row.hex}</code>
                        <span class="hex-ascii">{row.ascii}</span>
                    </div>
                {/each}
                {#if active.payload_bytes.length > 512}
                    <div class="hex-truncated">
                        … truncated (showing first 512 of {active
                            .payload_bytes.length} bytes)
                    </div>
                {/if}
            </div>
        {:else}
            <div class="empty text-sm">No payload data</div>
        {/if}
    </section>

    <!-- Text preview for text frames -->
    {#if active.opcode === 1}
        <section class="card">
            <h3 class="card-title">Text Preview</h3>
            <pre class="body-content"><code>{active.payload_preview}</code
                ></pre>
        </section>
    {/if}
</div>

<style>
    .ws-tab {
        display: flex;
        flex-direction: column;
        gap: 12px;
    }

    .dir-sent {
        color: var(--blue);
    }
    .dir-recv {
        color: var(--green);
    }

    .text-dim {
        color: var(--text-dim);
        font-weight: 400;
        text-transform: none;
    }
    .text-sm {
        font-size: 11px;
    }

    .ws-frame-list {
        display: flex;
        flex-direction: column;
        gap: 2px;
        max-height: 260px;
        overflow: auto;
    }
    .ws-frame-row {
        display: grid;
        grid-template-columns: 56px minmax(0, 1fr) 24px 64px;
        align-items: center;
        gap: 8px;
        padding: 4px 8px;
        border: 1px solid transparent;
        border-radius: var(--radius-sm);
        background: var(--panel-soft);
        font-family: var(--mono);
        font-size: 11px;
        text-align: left;
        cursor: pointer;
    }
    .ws-frame-row:hover {
        border-color: var(--border);
    }
    .ws-frame-row.active {
        border-color: var(--blue);
        background: var(--panel-raised);
    }
    .ws-frame-seq {
        color: var(--text-dim);
    }
    .ws-frame-dir {
        text-align: center;
        font-weight: 700;
    }
    .ws-frame-size {
        text-align: right;
        color: var(--text-dim);
    }

    .hex-dump {
        background: var(--panel-soft);
        border-radius: var(--radius-sm);
        padding: 10px;
        max-height: 400px;
        overflow: auto;
        font-family: var(--mono);
        font-size: 11px;
        line-height: 1.5;
    }
    .hex-line {
        display: grid;
        grid-template-columns: 68px minmax(0, 1fr) 110px;
        gap: 10px;
        padding: 1px 0;
    }
    .hex-offset {
        color: var(--text-dim);
        text-align: right;
    }
    .hex-bytes {
        color: var(--text);
        font-family: var(--mono);
    }
    .hex-ascii {
        color: var(--green);
    }
    .hex-truncated {
        color: var(--text-dim);
        font-size: 10px;
        margin-top: 6px;
        font-style: italic;
    }

    .body-content {
        background: var(--panel-soft);
        border-radius: var(--radius-sm);
        padding: 10px;
        max-height: 400px;
        overflow: auto;
        font-family: var(--mono);
        font-size: 11px;
        line-height: 1.5;
        white-space: pre-wrap;
        word-break: break-all;
        color: var(--text);
        margin: 0;
    }
    .body-content code {
        font-family: inherit;
        white-space: inherit;
    }
</style>
