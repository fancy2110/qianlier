# Native candidate builds

The release unit is the locked `qianlier-desktop` executable from `desktop/`.
The old `qianlier` package name now identifies a backend library. Do not use
`tauri-action`, `pnpm tauri build`, or residual `src-tauri` bundles for this product.

## Validation matrix

| Platform | Checks and candidate output | Outstanding distribution evidence |
|---|---|---|
| macOS | macOS 15 runner, full ladder and thin validation app. Manual universal app combines arm64 and x86_64. | Both architectures on supported hardware, minimum OS approval, app/DMG, Developer ID and notarization, NE |
| Linux | Workspace check, strict Clippy and tests. Manual native binary. | Desktop runtime, deb and AppImage |
| Windows | All-target workspace check. Manual binary links the Npcap SDK. | Runtime with Npcap, NSIS and MSI |

`.github/workflows/release.yml` is manual, uses the selected native ref and
read-only repository permissions, and stores validation artifacts only. It has
no tag trigger, signing credentials, GitHub Release or publication step.
The old installer formats remain open requirements. A green check does not
authorize distribution. Keep CI logs and artifact identity separate from local runs.
The macOS CI job checks a thin bundle without uploading it. The manual workflow
uploads a universal macOS app ZIP, a Linux executable and a Windows EXE.
Record the selected commit, run ID, tool versions and artifact digests.
Check the Linux executable bit after download. A workspace check alone cannot
establish that Windows linking or runtime dependencies work.

## macOS build

With Xcode and Rust 1.100.1 installed, choose a fresh destination for each run.

```bash
python3 -B scripts/verify_macos.py target/Qianlier.app
# Universal validation requires both installed Rust targets.
python3 -B scripts/verify_macos.py --universal target/universal/Qianlier.app
```

The builder uses locked release builds and checks the native executable,
bundle identity and Mach-O minimum for every slice against
`LSMinimumSystemVersion=15.0`. It never replaces installed apps or signs,
opens or notarizes a bundle. The proposed target is separate from the legacy
10.15 metadata. Confirm Finder launch, first frame, shutdown and version on
the proposed minimum and current macOS. Verify all desktop evidence against
the same commit before making a distribution decision.

## System capture

The validation app has no System Extension. The historical
`src-tauri/build-macos.sh` still calls Cargo Tauri and can replace an installed
app. Its reuse mode can pick up stale output. Neither path is a native build.
The old extension builder targets arm64. A universal host alone cannot establish
Intel System Capture support.

For an independently provisioned native candidate, embed the packet extension
under `Contents/Library/SystemExtensions/com.fancy2110.qianlier.ProxyProvider.systemextension`.
The container ID is `com.fancy2110.qianlier`. Match both profiles to the
distribution identity, App Group and Team. Sign the extension before the
container. Use a controlled signing environment and keep profiles, keys and
notary credentials outside the repository. Inspect the finished bundle with
`python3 -B scripts/verify_macos.py --check-ne /path/to/Qianlier.app`.
This reads embedded profile presence, verifies signatures and checks signed
identifiers, group and entitlements. Independently verify profile contents,
expiry, architectures, hardened runtime, notarization, stapling and Gatekeeper.
Then exercise denial, activation, filter authorization, packet delivery and
stop on an authorized Mac. See [NE protocol](network-extension.md) for the
packet path. Its historical Tauri build steps apply only to the old host.

## Rollback

Record the SHA and digest of a separately built historical `6c10f6a` package.
Keep an isolated pre-migration backup. Stop the native host and verify listener
release and system proxy recovery before starting the historical host.
Rehearse restore on copies of settings, paired devices and persisted sessions.
Verify those copies with the historical package and record any data loss.
Native compatibility tests cover reading older data in the new host only.
Keep rollback pending until the package and restore have both been verified.
Never run two writers against the same data.
