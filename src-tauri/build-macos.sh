#!/bin/bash
# Build + sign + notarize the Qianlier macOS app with the Network Extension.
#
# Uses Developer ID signing (no SIP changes required). The container app and
# the extension are signed with hardened runtime, then the whole bundle is
# notarized and stapled so Gatekeeper accepts it.
#
# Prerequisites:
#   - Developer ID Application certificate in the keychain
#   - Developer ID provisioning profiles (container app + extension) installed
#   - Notary credentials saved via:
#       xcrun notarytool store-credentials <profile-name> \
#           --apple-id <apple-id> --team-id A54YRR8B6N --password <app-specific-password>
#
# Usage:
#   ./build-macos.sh                     # debug, sign only (no notarize)
#   ./build-macos.sh --release           # release, sign + notarize + staple
#   NOTARY_PROFILE=qianlier ./build-macos.sh --release

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
APP_NAME="Qianlier"
EXTENSION_NAME="QianlierPacketCapture"
# Extension bundle identifier (must match QIANLIER_NE_BUNDLE_ID in build-nepacket-extension.sh).
EXTENSION_BUNDLE_ID="com.fancy2110.qianlier.ProxyProvider"
# Developer ID identity. Use the full SHA-1 hash to avoid ambiguity when
# multiple Developer ID certs share the same display name.
# `security find-identity -v -p codesigning` lists available identities.
SIGN_IDENTITY="${QIANLIER_SIGN_IDENTITY:-F161004FA0D844D423DDC9B540BCBBF52EB7FAE6}"
# Notary keychain profile (set to enable notarization)
NOTARY_PROFILE="${NOTARY_PROFILE:-}"
# Container-app Developer ID provisioning profile (authorizes the restricted
# entitlements `system-extension.install` + `networkextension`). Embedded into
# the app so amfid can validate the app at launch.
APP_PROFILE="${QIANLIER_APP_PROFILE:-$SCRIPT_DIR/profiles/Qianlier_macOS_DevID.provisionprofile}"

RELEASE=false
if [[ "${1:-}" == "--release" ]]; then
    RELEASE=true
fi

# ── 1. Build + sign the Network Extension ───────────────────────────────────
echo "▶ Step 1/5: Building Network Extension…"
QIANLIER_NE_SIGN_IDENTITY="$SIGN_IDENTITY" \
    "$SCRIPT_DIR/build-nepacket-extension.sh"

# ── 2. Build the app bundle ─────────────────────────────────────────────────
echo "▶ Step 2/5: Building app bundle…"
cd "$SCRIPT_DIR/.."
if [[ "$RELEASE" == true ]]; then
    APPLE_SIGNING_IDENTITY="$SIGN_IDENTITY" cargo tauri build --bundles app
    PROFILE="release"
else
    APPLE_SIGNING_IDENTITY="$SIGN_IDENTITY" cargo tauri build --bundles app --debug
    PROFILE="debug"
fi

APP="$SCRIPT_DIR/../target/$PROFILE/bundle/macos/$APP_NAME.app"
SYSEXT="$SCRIPT_DIR/nepacket-extension/build/$EXTENSION_BUNDLE_ID.systemextension"

if [[ ! -d "$APP" ]]; then
    echo "✗ App bundle not found at $APP" >&2
    exit 1
fi

# ── 3. Embed the extension ──────────────────────────────────────────────────
echo "▶ Step 3/5: Embedding Network Extension…"
DEST="$APP/Contents/Library/SystemExtensions"
mkdir -p "$DEST"
rm -rf "$DEST/$EXTENSION_BUNDLE_ID.systemextension"
cp -R "$SYSEXT" "$DEST/"

# ── 3b. Embed the container-app provisioning profile ─────────────────────────
if [[ -f "$APP_PROFILE" ]]; then
    echo "▶ Step 3b/5: Embedding container-app provisioning profile…"
    cp "$APP_PROFILE" "$APP/Contents/embedded.provisionprofile"
else
    echo "⚠ App profile not found at $APP_PROFILE — app may be rejected at launch."
fi

# ── 4. Re-sign the outer bundle (hardened runtime + timestamp) ──────────────
echo "▶ Step 4/5: Re-signing app bundle…"
codesign --force --sign "$SIGN_IDENTITY" \
    --options runtime \
    --entitlements "$SCRIPT_DIR/Qianlier.entitlements" \
    --timestamp \
    "$APP"

# ── 5. Notarize + staple (release only) ─────────────────────────────────────
if [[ "$RELEASE" == true && -n "$NOTARY_PROFILE" ]]; then
    echo "▶ Step 5/5: Notarizing + stapling…"
    ZIP="$SCRIPT_DIR/../target/$PROFILE/bundle/macos/$APP_NAME.zip"
    ditto -c -k --keepParent "$APP" "$ZIP"
    xcrun notarytool submit "$ZIP" --keychain-profile "$NOTARY_PROFILE" --wait
    xcrun stapler staple "$APP"
    rm -f "$ZIP"
    echo "✅ Notarized + stapled"
elif [[ "$RELEASE" == true ]]; then
    echo "⚠ Skipping notarization: set NOTARY_PROFILE to enable (see header)."
else
    echo "ℹ Debug build — skipping notarization (run with --release to notarize)."
fi

echo ""
echo "✅ Done: $APP"
echo "   Install: ditto \"$APP\" \"/Applications/$APP_NAME.app\""
