# macOS Release & Code Signing (D1)

How Qianlier is packaged and distributed on macOS. The build configuration is
in `src-tauri/tauri.conf.json` (`bundle.macOS`), with entitlements in
`src-tauri/entitlements.plist` and version metadata in `src-tauri/Info.plist`.

## What is configured

- DMG + `.app` bundles with a hardened-runtime entitlements file:
  - `com.apple.security.network.server/client` — the app is a local proxy and
    tunnel gateway.
  - `com.apple.security.cs.disable-library-validation` and `allow-jit` —
    required for bundling third-party/native runtime code.
  - App sandbox is **disabled**; a traffic inspector must bind sockets and read
    user-chosen traffic, which is incompatible with the sandbox.
- Minimum macOS version: 10.15.
- GitHub Actions workflow `.github/workflows/release.yml`, triggered by a `v*`
  tag, builds on `macos-14`.

## Local build

```bash
# Debug run
pnpm tauri dev

# Release bundle (unsigned unless signing env vars are set)
pnpm tauri build
# Products (Cargo workspace target, i.e. repository-root target/):
#   target/release/bundle/macos/Qianlier.app
#   target/release/bundle/dmg/Qianlier_<version>_<arch>.dmg
```

An unsigned build runs on the developer machine but Gatekeeper blocks it on
other machines.

## Code signing + notarization

Signing and notarization are opt-in via environment variables / GitHub secrets.
When they are absent the workflow still produces an unsigned draft artifact.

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

## Cutting a release

1. Confirm `CHANGELOG.md` and the version in `src-tauri/tauri.conf.json` /
   `package.json` are updated.
2. Tag and push:

```bash
git tag -a v0.1.0 -m "Qianlier v0.1.0"
git push origin v0.1.0
```

3. The `release` workflow builds, signs/notarizes (when secrets exist), and
   opens a **draft** GitHub release with the DMG attached. Review and publish.

## Post-install trust

Even with notarization, HTTPS interception requires the user to trust the
Qianlier root CA (see the in-app certificate guidance). App notarization and CA
trust are separate steps.
