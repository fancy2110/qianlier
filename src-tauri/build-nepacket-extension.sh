#!/bin/bash
# Build the Qianlier Network Extension (NEFilterPacketProvider) into a
# `.systemextension` bundle and (optionally) code-sign it.
#
# The System Extension must be signed with the same Apple Development /
# Developer ID identity as the container app and embedded with a provisioning
# profile that includes the Network Extension entitlement.
#
# Usage:
#   ./build-nepacket-extension.sh [--no-sign]
#
# Outputs: src-tauri/nepacket-extension/build/<bundle-id>.systemextension

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
EXT_DIR="$SCRIPT_DIR/nepacket-extension"
SRC_DIR="$EXT_DIR/QianlierPacketCapture"
BUILD_DIR="$EXT_DIR/build"

# ── Identity ────────────────────────────────────────────────────────────────
BUNDLE_ID="${QIANLIER_NE_BUNDLE_ID:-com.fancy2110.qianlier.ProxyProvider}"
TEAM_ID="${QIANLIER_NE_TEAM_ID:-A54YRR8B6N}"
EXTENSION_NAME="QianlierPacketCapture"
VERSION="${QIANLIER_VERSION:-0.0.1}"
BUILD_NUMBER="${QIANLIER_BUILD_NUMBER:-2}"
# Developer ID identity (set to full identity name or hash).
# `security find-identity -v -p codesigning` lists available identities.
SIGN_IDENTITY="${QIANLIER_NE_SIGN_IDENTITY:-F161004FA0D844D423DDC9B540BCBBF52EB7FAE6}"
# Extension provisioning profile (authorizes the restricted networkextension
# entitlement). Embedded into the extension bundle so the system can validate it.
EXT_PROFILE="${QIANLIER_NE_PROFILE:-$SCRIPT_DIR/profiles/Qianlier_macextension_ID.provisionprofile}"

# ── Clean + scaffold ────────────────────────────────────────────────────────
# The bundle directory name MUST be the extension's bundle identifier with a
# `.systemextension` suffix (matches Apple's SimpleFirewall sample layout).
rm -rf "$BUILD_DIR"
mkdir -p "$BUILD_DIR/$BUNDLE_ID.systemextension/Contents/MacOS"

SYSEXT="$BUILD_DIR/$BUNDLE_ID.systemextension"

# ── Compile Swift ───────────────────────────────────────────────────────────
echo "▶ Compiling Network Extension…"
swiftc -O \
    -swift-version 5 \
    -module-name "$EXTENSION_NAME" \
    -framework NetworkExtension \
    -framework Network \
    -framework Foundation \
    -target arm64-apple-macos13.0 \
    "$SRC_DIR/main.swift" \
    "$SRC_DIR/FilterDataProvider.swift" \
    "$SRC_DIR/PacketCaptureProvider.swift" \
    "$SRC_DIR/PacketSender.swift" \
    -o "$SYSEXT/Contents/MacOS/$EXTENSION_NAME"

# ── Info.plist ──────────────────────────────────────────────────────────────
echo "▶ Assembling bundle…"
sed \
    -e "s|\$(EXECUTABLE_NAME)|$EXTENSION_NAME|g" \
    -e "s|\$(PRODUCT_BUNDLE_IDENTIFIER)|$BUNDLE_ID|g" \
    -e "s|\$(PRODUCT_MODULE_NAME)|$EXTENSION_NAME|g" \
    -e "s|\$(TEAM_ID)|$TEAM_ID|g" \
    -e "s|\$(MARKETING_VERSION)|$VERSION|g" \
    -e "s|\$(CURRENT_PROJECT_VERSION)|$BUILD_NUMBER|g" \
    "$EXT_DIR/Info.plist" \
    > "$SYSEXT/Contents/Info.plist"

# ── Sign ────────────────────────────────────────────────────────────────────
if [[ "${1:-}" == "--no-sign" ]]; then
    echo "⚠ Skipping code signing (--no-sign). The extension will not load."
else
    echo "▶ Code-signing with identity: $SIGN_IDENTITY"
    if [[ -f "$EXT_PROFILE" ]]; then
        cp "$EXT_PROFILE" "$SYSEXT/Contents/embedded.provisionprofile"
    else
        echo "⚠ Extension profile not found at $EXT_PROFILE; extension may fail to load."
    fi
    codesign --force \
        --sign "$SIGN_IDENTITY" \
        --options runtime \
        --entitlements "$EXT_DIR/$EXTENSION_NAME.entitlements" \
        --timestamp \
        "$SYSEXT"
fi

echo "✅ Extension built at: $SYSEXT"
