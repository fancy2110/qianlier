import { isTauri } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export type AppCommand =
  | "focus-search"
  | "clear-search"
  | "replay-selected"
  | "focus-notes"
  | "clear-sessions"
  | "export-har"
  | "toggle-tree"
  | "mode-proxy"
  | "mode-capture"
  | "toggle-capture"
  | "cert-guide"
  | "toggle-theme"
  | "tray-action-start"
  | "tray-action-stop"
  | "escape";

const listeners = new Map<AppCommand, Set<() => void>>();

export function onAppCommand(
  command: AppCommand,
  listener: () => void,
): () => void {
  const commandListeners = listeners.get(command) ?? new Set();
  commandListeners.add(listener);
  listeners.set(command, commandListeners);
  return () => commandListeners.delete(listener);
}

export function isEditableTarget(target: EventTarget | null): boolean {
  return (
    target instanceof HTMLElement &&
    (target.isContentEditable ||
      ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName))
  );
}

export function dispatchAppCommand(
  command: AppCommand,
  target: EventTarget | null = null,
) {
  if (
    isEditableTarget(target) &&
    [
      "replay-selected",
      "clear-sessions",
      "export-har",
      "toggle-tree",
      "toggle-capture",
    ].includes(command)
  )
    return;
  listeners.get(command)?.forEach((listener) => listener());
}

export async function startAppCommandBridge(): Promise<() => void> {
  const keydown = (event: KeyboardEvent) => {
    const commandModifier = event.metaKey || event.ctrlKey;
    const key = event.key.toLowerCase();
    if (commandModifier && event.shiftKey && key === "l") {
      event.preventDefault();
      dispatchAppCommand("toggle-theme");
    } else if (commandModifier && key === "f") {
      event.preventDefault();
      dispatchAppCommand("focus-search");
    } else if (commandModifier && key === "l") {
      event.preventDefault();
      dispatchAppCommand("clear-sessions", event.target);
    } else if (commandModifier && key === "s") {
      event.preventDefault();
      dispatchAppCommand("export-har", event.target);
    } else if (commandModifier && key === "e") {
      event.preventDefault();
      dispatchAppCommand("toggle-capture", event.target);
    } else if (commandModifier && key === "r") {
      event.preventDefault();
      dispatchAppCommand("replay-selected", event.target);
    } else if (commandModifier && key === "k") {
      event.preventDefault();
      dispatchAppCommand("clear-search");
    } else if (commandModifier && key === "t") {
      event.preventDefault();
      dispatchAppCommand("toggle-tree", event.target);
    } else if (commandModifier && key === "n") {
      event.preventDefault();
      dispatchAppCommand("focus-notes", event.target);
    } else if (commandModifier && ["1", "2"].includes(key)) {
      event.preventDefault();
      dispatchAppCommand(key === "1" ? "mode-proxy" : "mode-capture");
    } else if (event.key === "Escape") {
      dispatchAppCommand("escape", event.target);
    }
  };
  window.addEventListener("keydown", keydown);
  let unlisten: UnlistenFn | undefined;
  if (isTauri()) {
    unlisten = await listen<AppCommand>("app-command", (event) =>
      dispatchAppCommand(event.payload, document.activeElement),
    );
  }
  return () => {
    window.removeEventListener("keydown", keydown);
    unlisten?.();
  };
}
