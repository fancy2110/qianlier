/**
 * Device-route footer status shared between DevicesRoute and AppStatusBar.
 *
 * Browser preview is seeded with the design corpus (2/3 online); the Tauri
 * build is updated from the live tunnel gateway poll. Values are UI-only and
 * never persisted.
 */
class DeviceStatusStore {
    online = $state(0);
    total = $state(0);
    gatewayPort = $state(9843);
    gatewayHost = $state("0.0.0.0");

    setStatus(online: number, total: number): void {
        this.online = online;
        this.total = total;
    }
}

export const deviceStatus = new DeviceStatusStore();
