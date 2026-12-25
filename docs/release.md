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

The [0.3.1 ZIP release](release-0.3.1.zh.md) keeps its original assets and
checksums. Use a new reviewed version for a Developer ID draft. Merging does
not authorize a tag, draft or public release.

## Validation matrix

| Platform | Checks and candidate output | Outstanding distribution evidence |
|---|---|---|
| macOS | Native Apple Silicon runner on macOS 15, full ladder, arm64 DMG, app tarball and ZIP | Minimum OS launch, live Developer ID draft, NE |
| Linux | Workspace check, strict Clippy and tests. Manual native binary. | Desktop runtime, deb and AppImage |
| Windows | All-target workspace check. Manual binary links the Npcap SDK. | Runtime with Npcap, NSIS and MSI |

`.github/workflows/release.yml` runs only on manual dispatch. No mode publishes
a release. The default `unsigned` mode keeps read-only repository permissions,
builds the selected native ref without credentials and uploads
`validation-<platform>-<head SHA>` artifacts. Linux and Windows retain their
executable and EXE. The independent `mas` validation retains zero artifacts.
Only the final job in the opt-in `draft` path has repository write permission.

Record the reviewed commit, run ID, tool versions and outer artifact digests.
Check the merge tree against the reviewed tree and check fresh downloads.
Preserve the Linux executable bit. A Windows build alone cannot establish
runtime dependency coverage. Keep local results separate from CI evidence.

## macOS build

Use an arm64 Mac with Xcode, Rust 1.100.1 and a fresh destination.

```bash
python3 -B scripts/release_test.py
python3 -B scripts/package_macos.py target/public-macos
(cd target/public-macos && shasum -a 256 -c SHA256SUMS-macos.txt && shasum -a 256 -c SHA256SUMS)
```

CI checks this output without uploading it. The manual unsigned job keeps
the same files together. Each archive has exactly one checksum entry.

| Artifact | Manifest |
|---|---|
| `Qianlier_<version>_aarch64.dmg` | `SHA256SUMS-macos.txt` |
| `Qianlier_aarch64.app.tar.gz` | `SHA256SUMS-macos.txt` |
| `Qianlier-<version>-macos-arm64.zip` (candidate compatibility) | `SHA256SUMS` |

`verify_macos.py` builds the locked desktop. `package_macos.py` applies one
ad hoc signature to the app. This seals the plist, executable and app icon
without a developer identity. The validation DMG itself is unsigned. Neither item is
notarized. Gatekeeper can reject these downloads. Respect security prompts.
Never use Mac App Store certificates or packages for direct distribution.

The image contains `Qianlier.app` and an `Applications` shortcut to
`/Applications`. Open the DMG, drag the app onto the shortcut and eject the
volume. The volume uses the tracked ICNS artwork and Finder's default layout.
No Finder automation is needed. The packager sets the custom icon on a
temporary writable HFS+ image and converts it to compressed read-only UDZO.
It verifies the image, mounts without opening Finder, checks read-only flags,
volume name, icon, link and contents, and detaches even on verification failure.

The volume icon is separate from the application icon. Before signing the
GPUI host, all channels copy the tracked artwork from `src-tauri/icons/icon.icns`
to `Contents/Resources/Qianlier.icns` and set `CFBundleIconFile` to
`Qianlier.icns`. Only the artwork is reused. Check the 1x and 2x iconset
representations from 16 to 512 points, the declaration, bytes, permissions
and SHA-256 entry in the signature seal. Check the system-resolved icon on
a fresh mount, a copied app, both extracted archives and the running app.
Inspect the Dock separately. Avoid reusing paths or resetting icon caches.

Every format round-trips the same sealed app. Checks include file bytes and
permissions, plist and executable versions, one arm64 slice, macOS 15.0 minimum,
system-only libraries and strict signature validation. The candidate runs
`arch -arm64 … --version` on each copy. Confirm Finder launch and clean shutdown
on minimum and current macOS in a fresh test home without starting capture
or managing proxies. Verify checksums again after download.

## Signed 0.3.2 artifact

For a separately authorized replacement download, select `mode=artifact` and
`tag=v0.3.2` on reviewed `main` or `fancy2110/wt-mac-direct-032`. Set
`candidate_sha` to the full reviewed **workflow commit**, which must be the
current head of that branch. Review the entire workflow and its scripts.
The operator, repository, triggering actor and hosted non-debug runner checks
also apply. Protect all branches and credentials as described below.

This path has read-only repository permissions. The application source is fixed
independently of the workflow commit. The annotated tag must peel to
`a7b379e72e62ed40d2c05576eecaffa6b9727dd2`. The published release ID, ZIP
asset ID and SHA-256 must match the pins in `scripts/direct_artifact.py`.
Check the downloaded ZIP digest before opening it. Only its arm64 executable
enters a fresh host with the same version and icon. No downloaded code runs
on the signing runner. The existing Developer ID procedure below applies to
both the application and the image. A missing credential, non-Accepted result,
missing ticket or failed assessment stops delivery.

Only the final DMG, app tarball and `SHA256SUMS-macos.txt` enter one seven-day
Actions artifact. No release, tag or existing asset changes. Wait for the
independent read-only download job to pass before sharing a run link. It
checks the manifest digest from the signing job, both archive digests, image
signature, ticket and open assessment, and the mounted, copied and unpacked
apps against the same Developer ID certificate. It checks the copied app's
CLI version only after signature, ticket and execution assessments pass.
Retain download quarantine and verify first launch on a clean Mac separately.
Never use an unsigned or partially signed sample as a replacement.

## Developer ID draft

Only the owner may select `mode=draft` on `main` with the full reviewed
`candidate_sha` and an existing `tag=vX.Y.Z`. Check green CI and review the
workflow, signing scripts, dependencies and lockfile before dispatch.
Restrict write access and protect main, release tags and signing secrets.
Repository secrets are only as safe as the workflows that can access them.
The owner, repository, triggering actor, hosted runner, non-debug context,
main head, tag commit and checkout must match. Lightweight tags and a single
annotated tag are supported. The locked desktop version, changelog heading and
`docs/release-X.Y.Z.zh.md` must match. Start the notes with `# Qianlier X.Y.Z`
and describe Developer ID and the three macOS draft filenames from the table,
including the platform manifest. Reject existing releases and visible drafts.

1. A fresh arm64 runner builds the locked host and checks its CLI version.
   Only the executable enters a one-day Actions transfer artifact.
2. A fresh arm64 runner checks the tag again, downloads that run's artifact
   by ID and assembles a new app without running the payload. Only its signing
   step receives `APPLE_CERTIFICATE` (base64 PKCS#12),
   `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY` (exact Developer ID
   Application common name), `APPLE_TEAM_ID` (expected team A54YRR8B6N),
   `APPLE_ID` and `APPLE_PASSWORD` (app-specific password).
   The signing key is imported into a temporary keychain. Check the single
   valid identity, Apple certificate policy, fingerprint, team and secure
   timestamp. Require hardened runtime for the app. Remove private files and
   restore keychain state on exit, with a separate cleanup step as a backstop.
3. Submit a temporary ZIP to Apple's notary service and require acceptance.
   Staple the app, validate its ticket and assess execution with Gatekeeper.
   Package that app into both the tarball and DMG. Independently sign,
   notarize, staple and validate the DMG. Require Gatekeeper's open assessment
   with `context:primary-signature` and repeat app checks on the mounted and
   extracted copies. Compute final hashes only after these checks. No failure
   permits an ad hoc fallback. See Apple's [notarization requirements](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution),
   [ticket workflow](https://developer.apple.com/documentation/security/customizing-the-notarization-workflow)
   and [disk image assessment](https://developer.apple.com/library/archive/technotes/tn2206/).
4. A fresh Linux job receives only the three final files by artifact ID.
   It checks filenames and SHA-256, rechecks tag, main and release availability
   with write access, creates a new unpublished draft and uploads by release ID.
   It checks the draft state and exact [GitHub asset digests](https://docs.github.com/en/rest/releases/assets)
   including the manifest. It never deletes, replaces or publishes assets.
   A failed upload can leave an incomplete draft for owner review. Keep it
   unpublished. Avoid changing tags or draft state while the job runs.
5. This draft covers macOS only. Separately review other platform files and
   hashes before any multi-platform publication. Check fresh draft downloads,
   quarantine-aware launch, offline ticket validation and minimum OS behavior.
   A human decides whether to publish and rechecks public downloads.

## System capture

The default validation app has no System Extension. The historical
`src-tauri/build-macos.sh` still calls Cargo Tauri and can replace an installed
app. Its reuse mode can pick up stale output. Neither path is a native build.
The public arm64 build does not provide System Capture.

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
build cache are passed in. Only the two binaries, two property lists and the host icon
enter fresh staging. To check the build locally without credentials use a new path:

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
App Store Connect validation and distribution remain untested.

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
