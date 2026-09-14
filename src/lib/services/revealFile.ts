import { isTauri } from "@tauri-apps/api/core";
import { revealItemInDir } from "@tauri-apps/plugin-opener";

/**
 * Reveal a captured body file in Finder. Browser preview only reports the
 * action (the design corpus paths are placeholders); the Tauri build asks the
 * opener plugin to reveal the real temp file.
 */
export async function revealFile(path: string): Promise<void> {
    if (!isTauri()) return;
    const expanded = path.startsWith("~")
        ? path.replace(/^~/, await import("@tauri-apps/api/path").then((m) => m.homeDir()))
        : path;
    await revealItemInDir(expanded);
}
