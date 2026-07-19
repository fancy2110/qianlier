<script lang="ts">
    import { onMount } from "svelte";

    let { onsettings }: { onsettings?: () => void } = $props();

    let theme = $state<"light" | "dark">("dark");

    function applyTheme(t: "light" | "dark") {
        theme = t;
        if (typeof document !== "undefined") {
            if (t === "light") {
                document.documentElement.setAttribute("data-theme", "light");
            } else {
                document.documentElement.removeAttribute("data-theme");
            }
        }
        try {
            localStorage.setItem("qianlier-theme", t);
        } catch {
            /* storage unavailable */
        }
    }

    function toggleTheme() {
        applyTheme(theme === "dark" ? "light" : "dark");
    }

    onMount(() => {
        try {
            const saved = localStorage.getItem("qianlier-theme");
            if (saved === "light" || saved === "dark") {
                applyTheme(saved);
            }
        } catch {
            /* ignore */
        }
    });
</script>

<div class="titlebar" data-tauri-drag-region>
    <div class="titlebar-title" data-tauri-drag-region>
        Qianlier Traffic Inspector
    </div>
    <div class="title-actions" data-tauri-drag-region="false">
        <button
            class="icon-button"
            aria-label="Toggle theme"
            onclick={toggleTheme}
        >
            ◐
        </button>
        <button class="icon-button" aria-label="Settings" onclick={onsettings}>
            ⚙
        </button>
    </div>
</div>
