# Release, Signing & Notarization

How Qianlier is packaged and distributed. The build configuration lives in
`src-tauri/tauri.conf.json` (`bundle`), with macOS entitlements in
`src-tauri/entitlements.plist` and version metadata in `src-tauri/Info.plist`.

## Platforms and artifacts

`.github/workflows/release.yml` runs a matrix on every `v*` tag push (or a
manual `workflow_dispatch` with a tag input) and attaches every bundle to one
**draft** GitHub release:

| Runner | Target | Artifacts |
|---|---|---|
| `ubuntu-22.04` | `x86_64-unknown-linux-gnu` | `.AppImage`, `.deb` |
| `windows-latest` | `x86_64-pc-windows-msvc` | NSIS `.exe` installer, `.msi` |
| `macos-15` | `universal-apple-darwin` (Apple Silicon + Intel) | `Qianlier_<version>_universal.dmg` |

All three entries run on every tag. macOS is signed and notarized when the
`APPLE_*` secrets exist; without them the job still produces an unsigned DMG.

Platform notes:

- **Linux** needs the Tauri system packages (`libglib2.0-dev`, `libgtk-3-dev`,
  `libwebkit2gtk-4.1-dev`, `libayatana-appindicator3-dev`, `librsvg2-dev`,
  `patchelf`, `libfuse2`) plus `libpcap-dev` for packet capture. The workflow
  installs them.
- **Windows** links `pcap` against `wpcap.lib`; the workflow downloads the
  Npcap SDK and appends its `Lib\x64` to `LIB`. At runtime, live capture
  additionally requires [Npcap](https://npcap.com/) to be installed by the
  user; the proxy and MITM features work without it.
- **macOS** bundles a hardened-runtime entitlements file:
  - `com.apple.security.network.server/client` — the app is a local proxy and
    tunnel gateway.
  - `com.apple.security.cs.disable-library-validation` and `allow-jit` —
    required for bundling third-party/native runtime code.
  - App sandbox is **disabled**; a traffic inspector must bind sockets and read
    user-chosen traffic, which is incompatible with the sandbox.
  - Minimum macOS version: 10.15.

## Local build

```bash
pnpm tauri dev          # debug run
pnpm tauri build        # host-platform bundle
```

Products land in the Cargo workspace target (repository-root `target/`), not
`src-tauri/target/`:

```
target/release/bundle/dmg/        # macOS
target/release/bundle/deb|appimage/  # Linux
target/release/bundle/nsis|msi/   # Windows
```

## Code signing + notarization

Signing and notarization are opt-in via GitHub secrets. When the Apple secrets
are absent the workflow still produces an unsigned draft artifact (fine for
local testing; Gatekeeper blocks it on other machines). Windows and Linux
artifacts are unsigned.

Required GitHub repository secrets (Settings &rarr; Secrets and variables &rarr;
Actions):

| Secret | Contents |
|---|---|
| `APPLE_CERTIFICATE` | Base64-encoded `.p12` Developer ID Application certificate |
| `APPLE_CERTIFICATE_PASSWORD` | Password for the `.p12` |
| `APPLE_SIGNING_IDENTITY` | e.g. `Developer ID Application: Your Name (TEAMID)` |
| `APPLE_ID` | Apple ID email used for notarization |
| `APPLE_APP_SPECIFIC_PASSWORD` | App-specific password from appleid.apple.com |
| `APPLE_TEAM_ID` | 10-character Apple Developer Team ID |

Generate the base64 certificate:

```bash
base64 -i DeveloperIDApplication.p12 | pbcopy
```

Verify what the repository actually has:

```bash
gh secret list          # empty output means unsigned macOS builds
```

## Cutting a release

1. Bump `[workspace.package].version`, `src-tauri/Cargo.toml`,
   `package.json`, `src-tauri/tauri.conf.json`, and add a `CHANGELOG.md`
   section for the new version. `pnpm check` reads the version from
   `package.json`.
2. Create the tag and push it:

```bash
git tag -a v0.2.0 -m "Qianlier v0.2.0"
git push origin v0.2.0
```

3. The `release` workflow builds all three platforms, signs/notarizes macOS
   when the secrets exist, and opens a **draft** release. Review the assets and
   publish.

To rebuild a single platform group without redoing the others (for example
after fixing macOS signing), dispatch the workflow against the existing tag:

```bash
gh workflow run release.yml --ref main -f tag=v0.2.0 -f platforms=macos
# platforms: all | linux-windows | macos
```

The manual run checks out the tag it releases, so the artifact versions match
the tag even though the workflow definition comes from `main`.

## Post-install trust

Even with notarization, HTTPS interception requires the user to trust the
Qianlier root CA (see the in-app certificate guidance). App notarization and CA
trust are separate steps.
