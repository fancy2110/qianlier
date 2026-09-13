import { STRINGS, type Lang } from "./strings";

const LANG_KEY = "ql-lang";

export type { Lang };

function safeStorageGet(key: string): string | null {
    try {
        return window.localStorage.getItem(key);
    } catch {
        return null;
    }
}

function safeStorageSet(key: string, value: string): void {
    try {
        window.localStorage.setItem(key, value);
    } catch {
        /* embedded webview may disallow storage */
    }
}

function initialLang(): Lang {
    const saved = safeStorageGet(LANG_KEY);
    return saved === "en" || saved === "zh-CN" ? saved : "zh-CN";
}

class I18nStore {
    lang = $state<Lang>(initialLang());

    setLang(lang: Lang): void {
        this.lang = lang;
        safeStorageSet(LANG_KEY, lang);
        this.reflectDocument();
    }

    toggleLang(): void {
        this.setLang(this.lang === "en" ? "zh-CN" : "en");
    }

    /** Translate a key with optional {placeholder} interpolation. */
    t(key: string, vars?: Record<string, string | number>): string {
        const table = STRINGS[this.lang] ?? STRINGS["zh-CN"];
        let value = table[key];
        if (value == null) value = STRINGS["zh-CN"][key] ?? key;
        if (vars) {
            for (const [k, v] of Object.entries(vars)) {
                value = value.replaceAll(`{${k}}`, String(v));
            }
        }
        return value;
    }

    get isEn(): boolean {
        return this.lang === "en";
    }

    /** Keep <html lang> in sync for a11y / hyphenation. */
    reflectDocument(): void {
        if (typeof document !== "undefined") {
            document.documentElement.lang = this.lang === "en" ? "en" : "zh-CN";
        }
    }
}

export const i18n = new I18nStore();
