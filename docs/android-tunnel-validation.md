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

The script uses `adb reverse`, so the debug client connects to `127.0.0.1:9843`. This avoids emulator NAT and host firewall differences. A physical-device pairing flow must instead provide a reachable LAN or relay endpoint.

## Failure Boundary

| Last output | Failing boundary |
|---|---|
| `LISTENING` | Android did not reach the desktop TCP listener |
| `TCP_ACCEPT` | TLS negotiation failed or timed out |
| `TLS_OK` | Device claim was absent or malformed |
| `DEVICE_CLAIM` | VPN/TUN parsing did not emit a stream-open frame |
| `STREAM_OPEN` | Android-to-desktop validation passed |

The Android initial connection has bounded TCP and TLS timeouts. It must leave `Starting` with either `Capturing` or a concrete error instead of running the long reconnect loop on the service main thread.
