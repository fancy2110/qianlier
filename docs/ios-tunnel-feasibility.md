# iOS Tunnel Feasibility (C3 Research)

Status: **research only, no implementation**. This document assesses whether
the Android remote-capture model can be ported to iOS and what it would cost.

## TL;DR

iOS can do remote traffic capture, but **not through the same low-friction path
as Android**:

- There is no `VpnService`-equivalent that a normal App Store app can start on
  demand. All device-wide capture requires a **Network Extension** with special
  Apple entitlements.
- Network Extensions need a **paid Apple Developer Program membership** (USD 99/
  year) **plus** entitlement grants Apple approves case by case
  (`com.apple.developer.networking.networkextension`).
- The recommended Qianlier architecture on iOS is therefore **per-app HTTPS
  proxying via manual proxy + CA trust**, optionally enhanced later with a
  `NEPacketTunnelProvider` once entitlements are granted.

This keeps the desktop MITM/tunnel design intact while matching what iOS
actually permits.

## What iOS permits

| Mechanism | Scope | Requires special entitlement | Re-sign / sideload |
|---|---|---|---|
| Manual Wi-Fi HTTP/HTTPS proxy | Apps that honor system proxy | No | No |
| `NEAppProxyProvider` | Per-app / managed traffic, supervised or MDM | Yes (`app-proxy-provider`) | Yes |
| `NEPacketTunnelProvider` | Full-device IP/VPN tunnel | Yes (`packet-tunnel-provider`) | Yes |
| `NEFilterDataProvider` | Content filter, supervised/MDM only | Yes (`filter-data-provider`) | Yes |
| `NSURLSession` / `URLProtocol` | Own app only | No | No |

Key constraints:

- A `NEPacketTunnelProvider` creates a TUN and can capture routed IP packets,
  like Android `VpnService`, but the extension runs under strict memory (~50 MB
  budget in practice), CPU, and keep-alive limits; long-lived user-space TCP
  relays must be economical.
- Content filters are effectively restricted to supervised devices / MDM and
  are not a realistic general App Store capture path.
- `NEAppProxyProvider` is the closest semantic match to a proxy, but is gated
  and typically deployed through MDM.
- Even with a tunnel, TLS interception requires the user to install **and
  explicitly enable** the CA in Settings &rarr; General &rarr; About &rarr;
  Certificate Trust Settings. iOS never trusts a profile-installed root by
  default.
- iOS 10.3+ requires the extra trust toggle; iOS 15+ also surfaces VPN/proxy
  indicators. There is no silent enterprise-wide trust on unmanaged devices.

## Mapping Qianlier components to iOS

| Existing (Android/desktop) | iOS counterpart | Notes |
|---|---|---|
| Android `VpnService` TUN capture | `NEPacketTunnelProvider` | Needs entitlement; memory/CPU tight |
| Noise + frame tunnel to desktop | Same protocol inside extension | Reuse `tunnel-core` wire logic; replace sockets/runtime as needed |
| Desktop gateway (`tunnel-gateway`) | Unchanged | iOS is just another tunnel client |
| Pairing + CA distribution | QR pairing already added; CA via profile `.mobileconfig` or hosted cert | User must flip the trust toggle manually |
| `adb reverse` convenience | None | Must use LAN/relay endpoint (QR already encodes host+port) |
| Emulator loopback shortcut | Simulator uses host network, but Network Extensions do **not** work in Simulator | Real device required for all NE testing |

The Noise handshake, frame codec, half-close handling, and protocol detection
in `crates/tunnel-core` are platform-agnostic Rust and should be reusable from
the extension either by cross-compiling to iOS (`aarch64-apple-ios` /
`-ios-sim`) or by porting the thin frame layer to Swift. Cross-compiling Rust
into an app extension is supported but complicates the Xcode build and signing.

## Recommended phased approach

1. **Phase 0 — Manual proxy (no entitlement).** Guide users to set the desktop
   as Wi-Fi HTTP/HTTPS proxy and trust the MITM CA. This already captures most
   App Store apps that honor the system proxy, with zero special entitlement.
   Ship an in-app CA install guide + the trust-settings instructions.
2. **Phase 1 — Entitlement request.** Apply to Apple for Network Extension
   entitlements describing a debugging/diagnostic tool; approval is not
   guaranteed and can take weeks.
3. **Phase 2 — `NEPacketTunnelProvider`.** Once granted, build a Swift extension
   that opens the TUN and forwards frames over the existing tunnel protocol to
   the desktop gateway. Reuse `tunnel-core` where practical.
4. **Phase 3 (optional) — MDM/App Proxy.** Only if targeting enterprise or
   supervised fleets, evaluate `NEAppProxyProvider` / `NEFilterDataProvider`.

Do **not** start Phase 2 until Phase 1 is granted, because the code cannot even
be provisioned to a device without the entitlement.

## Effort estimate

| Item | Estimate | Blocker |
|---|---|---|
| Phase 0 proxy + CA onboarding guide | 1–2 days | None |
| Apple Developer account + NE entitlement request | Variable (days–weeks) | Apple approval |
| PacketTunnelProvider extension (Swift + reuse tunnel-core) | 5–10 days | Entitlement granted |
| CA install + trust UX on device | 2 days | None |
| Real-device end-to-end verification | 2–3 days | Physical iOS device (no Simulator NE) |

## Verdict for the roadmap

- **Now:** implement only Phase 0 (documentation + CA trust guide). It needs no
  account/entitlement and reuses the entire desktop MITM stack.
- **Defer the iOS tunnel extension** until a paid developer account exists and
  the Network Extension entitlement is approved. Track Phase 2 as a separate,
  explicitly gated initiative — it is not a small port of the Android app.
- The desktop side (gateway, pairing, attribution, HAR, MITM) needs no iOS-
  specific changes; QR pairing already supplies the LAN endpoint and code.

## References (public Apple documentation)

- `NEPacketTunnelProvider`, `NEAppProxyProvider`, `NEFilterDataProvider`
  (Network Extension framework / Apple Developer documentation).
- Network Extension entitlement keys
  (`com.apple.developer.networking.networkextension`).
- Certificate trust settings (iOS: Settings &rarr; General &rarr; About &rarr;
  Certificate Trust Settings).
