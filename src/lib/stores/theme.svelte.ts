export type Theme = "dark" | "light";

const THEME_KEY = "ql-theme";

function safeGet(key: string): string | null {
    try {
        return window.localStorage.getItem(key);
    } catch {
        return null;
    }
}

function safeSet(key: string, value: string): void {
    try {
        window.localStorage.setItem(key, value);
    } catch {
        /* ignore */
    }
}

function initialTheme(): Theme {
    const saved = safeGet(THEME_KEY);
    return saved === "light" ? "light" : "dark";
}

class ThemeStore {
    theme = $state<Theme>(initialTheme());

    /** Apply on boot before first paint where possible. */
    init(): void {
        this.apply();
    }

    setTheme(theme: Theme): void {
        this.theme = theme;
        safeSet(THEME_KEY, theme);
        this.apply();
    }

    toggle(): void {
        this.setTheme(this.theme === "dark" ? "light" : "dark");
    }

    private apply(): void {
        if (typeof document === "undefined") return;
        const root = document.documentElement;
        if (this.theme === "light") root.setAttribute("data-theme", "light");
        else root.removeAttribute("data-theme");
        root.style.colorScheme = this.theme;
    }
}

export const themeStore = new ThemeStore();
