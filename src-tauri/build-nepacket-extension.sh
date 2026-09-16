#!/bin/bash
# Build the Qianlier Network Extension (NEFilterPacketProvider) into a
# `.systemextension` bundle and code-sign it.
#
# The System Extension must be signed with the same Apple Team as the
# container app and embedded with a provisioning profile that includes the
# Network Extension entitlement.
#
# Usage:
#   ./build-nepacket-extension.sh
#   ./build-nepacket-extension.sh --no-sign
#   ./build-nepacket-extension.sh --no-timestamp
#   ./build-nepacket-extension.sh --identity HASH --profile /path/to/profile
#
# Outputs: nepacket-extension/build/<bundle-id>.systemextension

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
EXT_DIR="$SCRIPT_DIR/nepacket-extension"
SRC_DIR="$EXT_DIR/QianlierPacketCapture"
BUILD_DIR="$EXT_DIR/build"

BUNDLE_ID="${QIANLIER_NE_BUNDLE_ID:-com.fancy2110.qianlier.ProxyProvider}"
TEAM_ID="${QIANLIER_NE_TEAM_ID:-A54YRR8B6N}"
EXTENSION_NAME="QianlierPacketCapture"
APP_GROUP="${QIANLIER_APP_GROUP:-group.com.fancy2110.qianlier}"
VERSION="${QIANLIER_VERSION:-0.0.1}"
BUILD_NUMBER="${QIANLIER_BUILD_NUMBER:-2}"
SIGN_IDENTITY="${QIANLIER_NE_SIGN_IDENTITY:-F161004FA0D844D423DDC9B540BCBBF52EB7FAE6}"
EXT_PROFILE="${QIANLIER_NE_PROFILE:-$SCRIPT_DIR/profiles/Qianlier_macextension_ID.provisionprofile}"
SIGN=true
TIMESTAMP=true

usage() {
    cat <<'USAGE'
Build and sign the Qianlier packet-capture system extension.

Options:
  --no-sign                 Compile/assemble only; the extension cannot load.
  --timestamp               Request an Apple secure timestamp (default).
  --no-timestamp            Skip the timestamp request for offline debug builds.
  --identity <identity>     Codesigning identity name or SHA-1 hash.
  --profile <path>         Extension provisioning profile.
  --build-number <number>  CFBundleVersion for this extension build.
  -h, --help                Show this help.
USAGE
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        --no-sign)
            SIGN=false
            shift
            ;;
        --timestamp)
            TIMESTAMP=true
            shift
            ;;
        --no-timestamp)
            TIMESTAMP=false
            shift
            ;;
        --identity)
            [[ $# -ge 2 ]] || { echo "✗ --identity requires a value" >&2; exit 2; }
            SIGN_IDENTITY="$2"
            shift 2
            ;;
        --profile)
            [[ $# -ge 2 ]] || { echo "✗ --profile requires a path" >&2; exit 2; }
            EXT_PROFILE="$2"
            shift 2
            ;;
        --build-number)
            [[ $# -ge 2 ]] || { echo "✗ --build-number requires a value" >&2; exit 2; }
            BUILD_NUMBER="$2"
            shift 2
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "✗ Unknown argument: $1" >&2
            usage >&2
            exit 2
            ;;
    esac
done

plist_value() {
    local key="$1"
    local plist="$2"
    /usr/libexec/PlistBuddy -c "Print :$key" "$plist" 2>/dev/null || true
}

fail() {
    echo "✗ $*" >&2
    exit 1
}

validate_extension_profile() {
    local profile="$1"
    local decoded="$2"
    local app_id team_id

    [[ -f "$profile" ]] || fail "Extension profile not found: $profile"

    security cms -D -i "$profile" >"$decoded" 2>/dev/null \
        || fail "Could not decode provisioning profile: $profile"

    app_id="$(plist_value "Entitlements:com.apple.application-identifier" "$decoded")"
    [[ "$app_id" == "$TEAM_ID.$BUNDLE_ID" ]] \
        || fail "Extension profile app ID is '$app_id', expected '$TEAM_ID.$BUNDLE_ID': $profile"

    team_id="$(plist_value "TeamIdentifier:0" "$decoded")"
    [[ "$team_id" == "$TEAM_ID" ]] \
        || fail "Extension profile team is '$team_id', expected '$TEAM_ID': $profile"

    /usr/libexec/PlistBuddy -x -c 'Print :Entitlements:com.apple.developer.networking.networkextension' "$decoded" 2>/dev/null \
        | grep -Fq '<string>content-filter-provider-systemextension</string>' \
        || fail "Extension profile lacks content-filter-provider-systemextension: $profile"

    /usr/libexec/PlistBuddy -x -c 'Print :Entitlements:com.apple.security.application-groups' "$decoded" 2>/dev/null \
        | grep -Fq "<string>$APP_GROUP</string>" \
        || fail "Extension profile lacks App Group $APP_GROUP: $profile"

    local expiration expires_at
    expiration="$(plist_value "ExpirationDate" "$decoded")"
    [[ -n "$expiration" ]] || fail "Profile has no ExpirationDate: $profile"
    if expires_at="$(date -j -f '%a %b %d %H:%M:%S %Z %Y' "$expiration" '+%s' 2>/dev/null)"; then
        :
    elif expires_at="$(date -j -f '%Y-%m-%d %H:%M:%S %z' "$expiration" '+%s' 2>/dev/null)"; then
        :
    else
        fail "Could not parse profile ExpirationDate '$expiration': $profile"
    fi
    [[ "$expires_at" -gt "$(date +%s)" ]] \
        || fail "Provisioning profile expired at $expiration: $profile"
}

# ── Clean + scaffold ────────────────────────────────────────────────────────
# The bundle directory name MUST be the extension's bundle identifier with a
# `.systemextension` suffix (matches Apple's SimpleFirewall sample layout).
rm -rf "$BUILD_DIR"
mkdir -p "$BUILD_DIR/$BUNDLE_ID.systemextension/Contents/MacOS"

SYSEXT="$BUILD_DIR/$BUNDLE_ID.systemextension"
DECODED_PROFILE="$(mktemp -t qianlier-ne-profile)"
trap 'rm -f "$DECODED_PROFILE"' EXIT

if [[ "$SIGN" == true ]]; then
    validate_extension_profile "$EXT_PROFILE" "$DECODED_PROFILE"
    if ! security find-identity -v -p codesigning 2>/dev/null | grep -Fq -- "$SIGN_IDENTITY"; then
        fail "Codesigning identity not found: $SIGN_IDENTITY"
    fi
fi

# ── Compile Swift ───────────────────────────────────────────────────────────
echo "▶ Compiling Network Extension ($BUNDLE_ID $VERSION ($BUILD_NUMBER))…"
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
if [[ "$SIGN" == false ]]; then
    echo "⚠ Skipping code signing (--no-sign). The extension will not load."
else
    echo "▶ Embedding extension provisioning profile…"
    cp "$EXT_PROFILE" "$SYSEXT/Contents/embedded.provisionprofile"

    echo "▶ Code-signing with identity: $SIGN_IDENTITY"
    codesign_args=(
        --force
        --sign "$SIGN_IDENTITY"
        --options runtime
        --entitlements "$EXT_DIR/$EXTENSION_NAME.entitlements"
    )
    if [[ "$TIMESTAMP" == true ]]; then
        codesign_args+=(--timestamp)
    else
        echo "ℹ Skipping Apple timestamp (offline debug build)."
    fi
    codesign "${codesign_args[@]}" "$SYSEXT"
    codesign --verify --strict --verbose=2 "$SYSEXT"
fi

echo "✅ Extension built at: $SYSEXT"
