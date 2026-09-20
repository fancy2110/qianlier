import { invoke, isTauri } from "@tauri-apps/api/core";

/**
 * Save captured text to a user-chosen location. Browser preview triggers a
 * normal download; the Tauri build opens the native save dialog via IPC.
 */
export async function saveTextFile(
    defaultName: string,
    text: string,
): Promise<void> {
    if (isTauri()) {
        await invoke("save_text_file", { defaultName, text });
        return;
    }
    const blob = new Blob([text], { type: "application/octet-stream" });
    const url = URL.createObjectURL(blob);
    const anchor = document.createElement("a");
    anchor.href = url;
    anchor.download = defaultName;
    document.body.appendChild(anchor);
    anchor.click();
    anchor.remove();
    setTimeout(() => URL.revokeObjectURL(url), 4000);
}
