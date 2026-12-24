# Native candidate builds

The release unit is the locked `qianlier-desktop` executable from `desktop/`.
The old `qianlier` package name now identifies a backend library. Do not use
`tauri-action`, `pnpm tauri build`, or residual `src-tauri` bundles for this product.

## GitHub release assets

The native version comes from Cargo's `workspace.package.version`. The desktop
and backend inherit it. Check the locked metadata and `qianlier-desktop --version`
before packaging. This flag exits before opening user state or the UI. The app,
system extension and installer share the marketing version. MAS increments its
build number separately.

For [0.3.1](release-0.3.1.zh.md) public candidates, run only the manual `unsigned` mode on the reviewed PR
head. Use fresh `validation-<platform>-<head SHA>` outputs from that run.
Verify the run SHA and outer artifact digests before checking the individual
archives. Keep the independent MAS job separate with zero artifacts.
Tagging and publishing require a separate release decision. Verify the merge
tree equals the reviewed tree, preserve the Linux executable mode, combine
the macOS checksums with the final Linux and Windows archive hashes and check
fresh draft downloads before publishing. Recheck public downloads.

## Validation matrix

| Platform | Checks and candidate output | Outstanding distribution evidence |
|---|---|---|
| macOS | macOS 15 runner, full ladder and arm64 ZIP. Manual build also checks the Universal ZIP (arm64 and x86_64). | Intel runtime, minimum OS approval, DMG, Developer ID and notarization, NE |
| Linux | Workspace check, strict Clippy and tests. Manual native binary. | Desktop runtime, deb and AppImage |
| Windows | All-target workspace check. Manual binary links the Npcap SDK. | Runtime with Npcap, NSIS and MSI |

`.github/workflows/release.yml` is manual and uses read-only repository permissions.
The default `unsigned` mode builds the selected native ref without signing credentials.
Neither mode runs on push, PR or tag, creates a release or publishes software.
The old installer formats remain open requirements. A green check does not
authorize distribution. Keep CI logs and artifact identity separate from local runs.
The macOS CI job checks a thin bundle without uploading it. The unsigned mode
uploads two macOS ZIPs and their SHA256SUMS, a Linux executable and a Windows EXE.
Record the selected commit, run ID, tool versions and artifact digests.
Check the Linux executable bit after download. A workspace check alone cannot
establish that Windows linking or runtime dependencies work.

## macOS build

With Xcode and Rust 1.100.1 installed, choose a fresh destination for each run.

```bash
# Apple Silicon host only
python3 -B scripts/package_macos.py --arm64-only target/thin
# Apple Silicon host with both Darwin Rust targets installed
python3 -B scripts/package_macos.py target/public-macos
(cd target/public-macos && shasum -a 256 -c SHA256SUMS)
```

`verify_macos.py` assembles a fresh app from locked builds. The public packager
extracts the arm64 slice from the combined executable before signing each app
with `codesign --sign -`. This seals the plist and executable on both architectures.
It needs no credentials and provides no developer identity or notarization.
Gatekeeper can reject these downloads. Respect system security prompts.

Each ZIP must unpack to a single `Qianlier.app` containing only its plist,
executable and signature seal. The packager checks executable permissions,
exact slice sets, macOS 15.0 deployment metadata, system-only dynamic libraries,
all signatures and `arch -arm64 … --version` against the workspace version.
For each downloaded ZIP repeat the checksum and bundle checks, then use a
fresh test home to confirm a native arm64 window and clean shutdown without
starting capture or managing proxies. Record Gatekeeper assessment separately.
Confirm Finder launch on the minimum and current macOS and test Intel hardware
before claiming that coverage. Never reuse a signed store package for this channel.

## System capture

The default validation app has no System Extension. The historical
`src-tauri/build-macos.sh` still calls Cargo Tauri and can replace an installed
app. Its reuse mode can pick up stale output. Neither path is a native build.
The old extension builder targets arm64. A universal host alone cannot establish
Intel System Capture support.

For an independently provisioned native candidate, embed the packet extension
under `Contents/Library/SystemExtensions/com.fancy2110.qianlier.ProxyProvider.systemextension`.
The container ID is `com.fancy2110.qianlier`. Match both profiles to the
distribution identity, App Group and Team. Sign the extension before the
container. Use a controlled signing environment and keep profiles, keys and
notary credentials outside the repository. For the Developer ID channel only, inspect the finished bundle with
`python3 -B scripts/verify_macos.py --check-ne /path/to/Qianlier.app`.
This reads embedded profile presence, verifies signatures and checks signed
identifiers, group and entitlements. Independently verify profile contents,
expiry, architectures, hardened runtime, notarization, stapling and Gatekeeper.
Then exercise denial, activation, filter authorization, packet delivery and
stop on an authorized Mac. See [NE protocol](network-extension.md) for the
packet path. Its historical Tauri build steps apply only to the old host.

## Mac App Store signing validation

The owner can dispatch `release.yml` on `fancy2110/wt-gpui-mas-sign` with
`mode=mas` and `candidate_sha` equal to the full reviewed branch SHA. The
repository and actor IDs, triggering actor, branch, SHA and debug mode are
checked before checkout. Review the full diff before dispatch, including
workflow and lockfile changes. Restrict repository write access to trusted
maintainers. A workflow cannot protect repository secrets from someone who
can push a different workflow.

The hosted macOS 26 arm64 runner uses preinstalled Rust 1.100.1 and Xcode.
The deployment target for both executables stays at macOS 15.0.
The build runs under a macOS sandbox with an empty initial environment and
a private writable build tree. No runner command files, credentials or shared
build cache are passed in. Only the two binaries and two property lists enter
fresh staging. To check the build locally without credentials use a new path:

```bash
python3 -B scripts/mas_test.py
python3 -B scripts/verify_macos.py --build-mas target/mas/Qianlier.app
```

The signing step alone receives these repository secrets:

| Names | Purpose |
|---|---|
| `QIANLIER_MAC_APP_P12_BASE64`, `QIANLIER_MAC_APP_P12_PASSWORD` | Mac App Distribution or Apple Distribution identity and private key for both code items |
| `QIANLIER_MAC_INSTALLER_P12_BASE64`, `QIANLIER_MAC_INSTALLER_P12_PASSWORD` | Mac Installer Distribution identity and private key for productbuild |
| `QIANLIER_MAC_APP_PROFILE_BASE64`, `QIANLIER_MAC_EXTENSION_PROFILE_BASE64` | Distinct App Store distribution profiles for the host and packet provider |

The verifier checks the CMS signature and evaluates trust with Apple's
[OSXProvisioningProfileSigning policy](https://github.com/apple-oss-distributions/Security/blob/main/OSX/sec/Security/SecPolicy.c)
([policy 40](https://github.com/apple-oss-distributions/Security/blob/main/OSX/sec/Security/SecPolicy.list)).
An unavailable policy fails closed. It then checks dates, platform,
distribution scope, exact identifiers, team and prefix, certificate membership,
App Group and Network Extension grants. Sandbox is an unrestricted macOS
entitlement. An explicit denial fails validation and both signatures must
claim it. The host also claims network client/server and installation rights.
Only the explicit allowlist is signed. Both bundles use the same build number
(workflow run number plus four). The extension is signed first, then the host.
The temporary keychain and staging files are removed even after failure, with
a final cleanup step and hosted runner disposal as backstops.

The job checks the actual arm64 signatures, entitlements, nested profiles,
package signer and chain, installation path and versions, expands the PKG
without installation, compares all files and repeats the signature checks.
A pre-submission installer can have a `(Development)` status in `pkgutil`.
The job requires a successful signature check, a byte-for-byte match between the
signed XAR leaf certificate and the selected identity, and Apple’s MacDistributionInstaller trust policy (105), including the Mac
Installer submission marker and WWDR intermediate. Developer ID and development
identities cannot satisfy this policy. Only sanitized milestones and a package
digest are logged. No signed artifact
is retained. Activation, sandbox access to the existing /tmp socket, capture,
Intel, App Store Connect validation and distribution remain untested.

See Apple’s [TN3134](https://developer.apple.com/documentation/technotes/tn3134-network-extension-provider-deployment),
[Network Extensions entitlement](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.developer.networking.networkextension),
[distribution signing](https://developer.apple.com/documentation/xcode/creating-distribution-signed-code-for-the-mac),
[provisioning profiles](https://developer.apple.com/documentation/technotes/tn3125-inside-code-signing-provisioning-profiles)
and [installer packaging](https://developer.apple.com/documentation/xcode/packaging-mac-software-for-distribution).

## Rollback

Record the SHA and digest of a separately built historical `6c10f6a` package.
Keep an isolated pre-migration backup. Stop the native host and verify listener
release and system proxy recovery before starting the historical host.
Rehearse restore on copies of settings, paired devices and persisted sessions.
Verify those copies with the historical package and record any data loss.
Native compatibility tests cover reading older data in the new host only.
Keep rollback pending until the package and restore have both been verified.
Never run two writers against the same data.
