# Android Tunnel Validation

The lightweight validator proves the Android-to-desktop transport without starting the Tauri desktop application, proxy service, traffic store, or Svelte UI. It is a development gateway, not a VPN server and not a production trust path.

## Fast Path

Build and install the Android debug APK, then run:

```bash
./scripts/verify_android_tunnel.sh
```

In the Android app, start capture and authorize the VPN prompt. Open another app that creates network traffic. A successful run prints these stages and exits:

```text
LISTENING bind=127.0.0.1:9843 tls=self-signed expected_device=android-dev
TCP_ACCEPT peer=...
TLS_OK peer=...
DEVICE_CLAIM device=android-dev
STREAM_OPEN device=android-dev stream=... kind=... target=...:...
PASS android_to_desktop=true
```

The script keeps `adb reverse` configured for compatibility with clients that explicitly use `127.0.0.1:9843`. The app demo's automatic Android gateway host resolves to `10.0.2.2` on emulators, which reaches the desktop loopback listener without requiring the app itself to manage `adb reverse`. The Android bootstrap socket treats loopback, emulator host aliases, and same-subnet desktop gateway addresses as local control channels. A physical-device pairing flow must instead provide a reachable LAN or relay endpoint.

## Failure Boundary

| Last output | Failing boundary |
|---|---|
| `LISTENING` | Android did not reach the desktop TCP listener |
| `TCP_ACCEPT` | TLS negotiation failed or timed out |
| `TLS_OK` | Device claim was absent or malformed |
| `DEVICE_CLAIM` | VPN/TUN parsing did not emit a stream-open frame |
| `STREAM_OPEN` | Android-to-desktop validation passed |

If Android logs `ECONNREFUSED` for `10.0.2.2:9843`, the emulator reached the host loopback alias but no desktop gateway was listening on port 9843. Start the Devices tunnel gateway or run this validator script, then confirm with `lsof -nP -iTCP:9843`. If the app uses the explicit `127.0.0.1` path, confirm `adb reverse --list` contains `tcp:9843 tcp:9843`.

The Android initial connection has bounded TCP and TLS timeouts. It must leave `Starting` with either `Capturing` or a concrete error instead of running the long reconnect loop on the service main thread.
