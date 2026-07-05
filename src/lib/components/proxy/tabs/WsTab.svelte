<script lang="ts">
    import type { WsFramePayload } from "$lib/types/traffic";

    let { ws_frame }: { ws_frame: WsFramePayload } = $props();

    let direction = $derived(ws_frame.from_client ? "→ sent" : "← received");
    let directionClass = $derived(
        ws_frame.from_client ? "dir-sent" : "dir-recv",
    );

    /**
     * Build hex dump rows from payload bytes.
     * Each row: offset (8 hex digits), 16 hex bytes, 16 ASCII chars.
     */
    let hexRows = $derived(() => {
        const bytes = ws_frame.payload_bytes;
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

    let opcodeColor = $derived(() => {
        switch (ws_frame.opcode) {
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
    });
</script>

<div class="ws-tab">
    <!-- Frame info card -->
    <section class="card">
        <h3 class="card-title">Frame #{ws_frame.sequence}</h3>
        <div class="kv-row">
            <span class="kv-key">Opcode</span>
            <span class="kv-val" style="color:{opcodeColor}"
                >{ws_frame.opcode_label} (0x{ws_frame.opcode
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
                >{ws_frame.is_final ? "✓ Final" : "✗ Fragment"}</span
            >
        </div>
        <div class="kv-row">
            <span class="kv-key">Masked</span>
            <span class="kv-val">{ws_frame.is_masked ? "✓ Yes" : "✗ No"}</span>
        </div>
    </section>

    <!-- Payload preview -->
    <section class="card">
        <h3 class="card-title">
            Payload
            <span class="text-dim">({ws_frame.payload_bytes.length} bytes)</span
            >
        </h3>
        {#if ws_frame.opcode === 1 || ws_frame.opcode === 2}
            <div class="view-toggles">
                <button class="view-toggle active">Hex</button>
            </div>
        {/if}
        {#if hexRows().length > 0}
            <div class="hex-dump">
                {#each hexRows() as row}
                    <div class="hex-line">
                        <span class="hex-offset">{row.offset}</span>
                        <code class="hex-bytes">{row.hex}</code>
                        <span class="hex-ascii">{row.ascii}</span>
                    </div>
                {/each}
                {#if ws_frame.payload_bytes.length > 512}
                    <div class="hex-truncated">
                        … truncated (showing first 512 of {ws_frame
                            .payload_bytes.length} bytes)
                    </div>
                {/if}
            </div>
        {:else}
            <div class="empty text-sm">No payload data</div>
        {/if}
    </section>

    <!-- Text preview for text frames -->
    {#if ws_frame.opcode === 1}
        <section class="card">
            <h3 class="card-title">Text Preview</h3>
            <pre class="body-content"><code>{ws_frame.payload_preview}</code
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

    .view-toggles {
        display: flex;
        gap: 4px;
        margin-bottom: 8px;
    }
    .view-toggle {
        padding: 2px 10px;
        border: 1px solid var(--border);
        border-radius: var(--radius-sm);
        background: var(--panel-raised);
        color: var(--text-muted);
        font-size: 11px;
        cursor: pointer;
    }
    .view-toggle.active {
        border-color: var(--blue);
        color: var(--blue);
        font-weight: 700;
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
