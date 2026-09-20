/**
 * Design-baseline app/device catalog for the capture-scope toolbar
 * (browser preview only). Verbatim projection of APP_CATALOG and
 * DEVICE_CATALOG in the prototype's assets/app.js.
 */

export type AppGroup = "local" | "tunnel";

export interface DesignApp {
    group: AppGroup;
    id: string;
    name: string;
    /** Short row tag; bilingual for the demo store. */
    short: string | { "zh-CN": string; en: string };
    sub: string;
    icon: string;
}

export const DESIGN_APPS: DesignApp[] = [
    { group: "local", id: "com.google.Chrome", name: "Google Chrome", short: "Chrome", sub: "com.google.Chrome · PID 4821", icon: "C" },
    { group: "local", id: "com.tinyspeck.slackmacgap", name: "Slack", short: "Slack", sub: "com.tinyspeck.slackmacgap", icon: "S" },
    { group: "local", id: "com.github.desktop", name: "GitHub Desktop", short: "GitHub", sub: "com.github.desktop", icon: "G" },
    { group: "local", id: "company.terminus", name: "Terminus", short: "Terminus", sub: "company.terminus · PID 9310", icon: "T" },
    { group: "tunnel", id: "app.pixel8/com.instagram.android", name: "Instagram · Pixel 8", short: "Instagram", sub: "com.instagram.android · Android 14", icon: "I" },
    { group: "tunnel", id: "app.pixel8/com.coolkoi.demo", name: "Demo 商城 · Pixel 8", short: { "zh-CN": "商城", en: "Demo" }, sub: "com.coolkoi.demo · Android 14", icon: "D" },
    { group: "tunnel", id: "app.iphone15pro/cn.com.thingapp", name: "ThingApp · iPhone 15 Pro", short: "ThingApp", sub: "cn.com.thingapp · iOS 18", icon: "T" },
];

export interface DesignDevice {
    id: string;
    /** APP_CATALOG tunnel-id prefix owned by this device. */
    key: string;
    name: string;
    sub: string;
    kind: "android" | "ios";
    connected: boolean;
}

export const DESIGN_DEVICES: DesignDevice[] = [
    { id: "pixel8", key: "app.pixel8", name: "Pixel 8", sub: "Android 15 · 192.168.1.41", kind: "android", connected: true },
    { id: "iphone15", key: "app.iphone15pro", name: "iPhone 15 Pro", sub: "iOS 18.4 · 192.168.1.67", kind: "ios", connected: true },
    { id: "emu", key: "app.emu", name: "Medium Phone (emulator)", sub: "Android API 36 · 10.0.2.2", kind: "android", connected: false },
];

/** Saved quick-filter seed (FILTER_SEED). */
export interface DesignScopeFilter {
    id: string;
    name: { "zh-CN": string; en: string };
    apps: string[];
}

export const DESIGN_SCOPE_FILTERS: DesignScopeFilter[] = [
    { id: "f-mobile", name: { "zh-CN": "移动联调", en: "Mobile debugging" }, apps: ["app.pixel8/com.instagram.android", "app.pixel8/com.coolkoi.demo", "app.iphone15pro/cn.com.thingapp"] },
    { id: "f-browser", name: { "zh-CN": "浏览器", en: "Browser only" }, apps: ["com.google.Chrome"] },
];
