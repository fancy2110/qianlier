/**
 * Design-baseline paired-device corpus (browser preview only).
 *
 * Verbatim projection of devices.html: three paired devices with their
 * proxy/VPN endpoints, CA trust state, and today's usage figures. The Tauri
 * build reads live `TunnelDeviceDto` state from the tunnel gateway instead.
 */
export interface DesignDevice {
    id: string;
    name: string;
    /** Platform subtitle, e.g. "Android 15 · 192.168.1.41". */
    sub: string;
    kind: "android" | "ios" | "emulator";
    connected: boolean;
    caTrusted: boolean;
    /** Proxy endpoint label (HTTP proxy or VPN gateway). */
    proxy: string;
    traffic: string;
    requests: string;
}

/** Fixed preview LAN host used for the QR / cert URL. */
export const designLanHost = "192.168.1.24";
export const designHttpPort = 8080;
export const designGatewayPort = 9843;

export const designDevices: DesignDevice[] = [
    {
        id: "pixel-8",
        name: "Pixel 8",
        sub: "Android 15 · 192.168.1.41",
        kind: "android",
        connected: true,
        caTrusted: true,
        proxy: "192.168.1.24:8080",
        traffic: "8.2 MB",
        requests: "1,204",
    },
    {
        id: "iphone-15-pro",
        name: "iPhone 15 Pro",
        sub: "iOS 18.4 · 192.168.1.67",
        kind: "ios",
        connected: true,
        caTrusted: true,
        proxy: "VPN · :9843",
        traffic: "3.6 MB",
        requests: "612",
    },
    {
        id: "medium-phone",
        name: "Medium Phone (emulator)",
        sub: "Android API 36 · 10.0.2.2",
        kind: "emulator",
        connected: false,
        caTrusted: false,
        proxy: "10.0.2.2:8080",
        traffic: "—",
        requests: "0",
    },
];
