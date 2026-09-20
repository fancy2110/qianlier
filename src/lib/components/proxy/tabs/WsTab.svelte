<script lang="ts">
    import { detailStore } from "$lib/stores/detailStore.svelte";
    import { i18n } from "$lib/i18n/index.svelte";
    import { copyText } from "$lib/services/clipboard";
    import { saveTextFile } from "$lib/services/saveFile";
    import { toast } from "$lib/stores/toast.svelte";
    import { renderCode } from "$lib/utils/codeHighlight";
    import type { WsFramePayload } from "$lib/types/traffic";

    type Filter = "all" | "down" | "sent";
    let filter = $state<Filter>("all");
    let selectedSeq = $state<number | null>(null);

    const record = $derived(detailStore.record);
    const frames = $derived<WsFramePayload[]>(
        record?.ws_frames?.length
            ? record.ws_frames
            : record?.ws_frame
              ? [record.ws_frame]
              : [],
    );

    interface Row extends WsFramePayload {
        summary: string;
    }
    const frameLen = (f: WsFramePayload): number =>
        f.declared_len ?? f.payload_bytes.length;
    const rows = $derived.by<Row[]>(() =>
        frames
            .filter((f) =>
                filter === "all"
                    ? true
                    : filter === "sent"
                      ? f.from_client
                      : !f.from_client,
            )
            .map((f) => ({
                ...f,
                summary:
                    f.opcode === 2
                        ? i18n.t("wb.wsBinary", { n: frameLen(f) })
                        : f.payload_preview,
            })),
    );

    // The drawer hides when the picked frame is filtered out (prototype
    // renderDetail: sf = null unless it matches the active chip).
    const active = $derived(
        rows.find((f) => f.sequence === selectedSeq)
            ? (frames.find((f) => f.sequence === selectedSeq) ?? null)
            : null,
    );

    function select(frame: WsFramePayload) {
        selectedSeq = frame.sequence;
    }

    // Deterministic binary entropy mirrors the design fixture projection.
    function binaryBytes(frame: WsFramePayload): number[] {
        return frame.payload_bytes;
    }

    interface HexRow {
        offset: string;
        hex: string;
        ascii: string;
    }
    function hexDump(frame: WsFramePayload): HexRow[] {
        const bytes = binaryBytes(frame);
        const out: HexRow[] = [];
        for (let i = 0; i < bytes.length; i += 16) {
            const chunk = bytes.slice(i, i + 16);
            out.push({
                offset: String(i).padStart(4, "0"),
                hex: chunk
                    .map((b) => b.toString(16).padStart(2, "0"))
                    .join(" "),
                ascii: chunk
                    .map((b) => (b >= 32 && b < 127 ? String.fromCharCode(b) : "."))
                    .join(""),
            });
        }
        return out;
    }

    const isBinary = $derived(active?.opcode === 2);
    const bodyHtml = $derived.by(() => {
        if (!active) return "";
        if (isBinary) {
            return hexDump(active)
                .map(
                    (r) =>
                        `<span class="hex-off">${r.offset}</span>  <span class="hex-bytes">${r.hex}</span>  <span class="hex-ascii">${r.ascii}</span>`,
                )
                .join("\n");
        }
        const text = active.payload_preview;
        const looksJson = /^\s*[{[]/.test(text);
        return looksJson ? renderCode(text, "json") : renderCode(text, "text");
    });

    const drawerTitle = $derived(
        active
            ? `${active.from_client ? "↑" : "↓"} ${active.opcode_label} · #${active.sequence}`
            : "",
    );
    const drawerFormat = $derived(isBinary ? i18n.t("wb.wsBinaryFmt") : "UTF-8");

    async function copyFrame() {
        if (!active) return;
        try {
            await copyText(
                isBinary
                    ? hexDump(active)
                          .map((r) => `${r.offset}  ${r.hex}  ${r.ascii}`)
                          .join("\n")
                    : active.payload_preview,
            );
            toast(i18n.t("wb.copyBodyDone"));
        } catch (error) {
            toast(String(error));
        }
    }

    async function saveFrame() {
        if (!active) return;
        try {
            await saveTextFile(
                `ws-frame-${active.sequence}.txt`,
                isBinary
                    ? hexDump(active)
                          .map((r) => `${r.offset}  ${r.hex}  ${r.ascii}`)
                          .join("\n")
                    : active.payload_preview,
            );
            toast(i18n.t("cv.savedFile"));
        } catch (error) {
            toast(String(error));
        }
    }
</script>

<div class="ws-wrap">
    <div class="ws-toolbar">
        <div class="chips">
            <button type="button" class="chip" class:active={filter === "all"} onclick={() => (filter = "all")}>
                {i18n.t("wb.framesAll")}
            </button>
            <button type="button" class="chip" class:active={filter === "down"} onclick={() => (filter = "down")}>
                {i18n.t("wb.framesRecv")}
            </button>
            <button type="button" class="chip" class:active={filter === "sent"} onclick={() => (filter = "sent")}>
                {i18n.t("wb.framesSent")}
            </button>
        </div>
    </div>

    <div class="ws-list">
        <table class="ws-table">
            <thead>
                <tr>
                    <th style="width:56px">{i18n.t("wb.col.dir")}</th>
                    <th style="width:78px">{i18n.t("wb.col.type")}</th>
                    <th style="width:88px">{i18n.t("wb.col.time")}</th>
                    <th style="width:72px">{i18n.t("wb.col.len")}</th>
                    <th>{i18n.t("wb.col.payload")}</th>
                </tr>
            </thead>
            <tbody>
                {#each rows as frame (frame.sequence)}
                    <tr
                        class:selected={frame.sequence === selectedSeq}
                        onclick={() => select(frame)}
                    >
                        <td class="dir-arrow {frame.from_client ? "dir-up" : "dir-down"}">
                            {frame.from_client ? "↑ OUT" : "↓ IN"}
                        </td>
                        <td>{frame.opcode_label}</td>
                        <td>{frame.time ?? "—"}</td>
                        <td>{frameLen(frame)} B</td>
                        <td>
                            <span class="ws-cell">
                                <span class="ptext" title={frame.summary}>{frame.summary}</span>
                                <button
                                    type="button"
                                    class="copy-mini hbtn"
                                    title={i18n.t("cv.copy")}
                                    aria-label={i18n.t("cv.copy")}
                                    onclick={(e) => {
                                        e.stopPropagation();
                                        select(frame);
                                        copyFrame();
                                    }}
                                >
                                    <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
                                        <rect x="9" y="9" width="11" height="11" rx="2" />
                                        <path d="M5 15V5a2 2 0 0 1 2-2h10" />
                                    </svg>
                                </button>
                            </span>
                        </td>
                    </tr>
                {/each}
            </tbody>
        </table>
    </div>

    <div class="ws-drawer">
        {#if active}
            <div class="ws-drawer-head">
                <span class="fd-title">{drawerTitle}</span>
                <span class="fd-sub">
                    <span>{active.time ?? "—"}</span><span class="dot"></span>
                    <span>{frameLen(active)} B</span><span class="dot"></span>
                    <span>{drawerFormat}</span>
                </span>
                <span class="file-acts">
                    <button type="button" class="text-btn" onclick={copyFrame}>
                        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
                            <rect x="9" y="9" width="11" height="11" rx="2" />
                            <path d="M5 15V5a2 2 0 0 1 2-2h10" />
                        </svg>
                        {i18n.t("cv.copyAll")}
                    </button>
                    <button type="button" class="text-btn" onclick={saveFrame}>
                        <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8">
                            <path d="M12 3v12m0 0 4-4m-4 4-4-4M4 17v2a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2v-2" />
                        </svg>
                        {i18n.t("cv.saveAs")}
                    </button>
                </span>
            </div>
            <div class="ws-frame-body">
                {#if isBinary}
                    <pre class="code fill-code code-src ws-frame-code hex-dump">{@html bodyHtml}</pre>
                {:else}
                    <pre class="code fill-code code-src ws-frame-code">{@html bodyHtml}</pre>
                {/if}
            </div>
        {:else}
            <div class="ws-frame-body">
                <div class="ws-empty">{i18n.t("wb.wsPickHint")}</div>
            </div>
        {/if}
    </div>
</div>
