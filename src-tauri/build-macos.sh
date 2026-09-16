#!/bin/bash
# Build, sign, install, and launch Qianlier.app with its Network Extension.
#
# Default behavior is a local debug iteration build:
#   1. build/sign the .systemextension
#   2. `cargo tauri build --debug --bundles app`
#   3. embed extension + provisioning profiles and re-sign the app
#   4. replace /Applications/Qianlier.app and launch it
#
# Debug builds skip Apple's secure timestamp/notarization, which keeps local
# iteration working when Apple's timestamp service is unreachable. System
# extensions still require a real Apple identity and matching profiles.
#
# Prerequisites:
#   - Developer ID Application (debug can also use Apple Development)
#   - provisioning profiles for both bundle IDs below
#   - first-run approval in System Settings → Privacy & Security
#
# Common usage:
#   ./build-macos.sh
#   ./build-macos.sh --no-open
#   ./build-macos.sh --identity <hash> --app-profile a.pp --extension-profile e.pp
#   ./build-macos.sh --release --notarize --notary-profile qianlier

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
APP_NAME="Qianlier"
EXTENSION_BUNDLE_ID="com.fancy2110.qianlier.ProxyProvider"
APP_BUNDLE_ID="com.fancy2110.qianlier"
TEAM_ID="${QIANLIER_TEAM_ID:-A54YRR8B6N}"
APP_GROUP="${QIANLIER_APP_GROUP:-group.com.fancy2110.qianlier}"
SIGN_IDENTITY="${QIANLIER_SIGN_IDENTITY:-F161004FA0D844D423DDC9B540BCBBF52EB7FAE6}"
APP_PROFILE="${QIANLIER_APP_PROFILE:-$SCRIPT_DIR/profiles/Qianlier_macOS_DevID.provisionprofile}"
EXT_PROFILE="${QIANLIER_NE_PROFILE:-$SCRIPT_DIR/profiles/Qianlier_macextension_ID.provisionprofile}"
BUILD_NUMBER="${QIANLIER_BUILD_NUMBER:-}"
INSTALL_PATH="/Applications/$APP_NAME.app"

RELEASE=false
INSTALL=true
OPEN_APP=true
TIMESTAMP=
NOTARIZE=false
AUTO_BUILD_NUMBER=true
REUSE_APP=false
NOTARY_PROFILE="${NOTARY_PROFILE:-}"

usage() {
    cat <<'USAGE'
Build/sign/install Qianlier.app with the packet-capture system extension.

Options:
  --release                  Release profile (default: debug).
  --identity <identity>      Codesigning identity name or SHA-1 hash.
  --app-profile <path>       Container app provisioning profile.
  --extension-profile <path> System extension provisioning profile.
  --build-number <number>    Extension CFBundleVersion (default: auto-increment).
  --no-auto-build-number     Fall back to the script's fixed build number.
  --timestamp                Request an Apple secure timestamp.
  --no-timestamp             Skip timestamp. Default for debug; release uses it.
  --notarize                 Notarize and staple (release only).
  --notary-profile <name>    notarytool keychain profile.
  --no-install               Build/sign only; do not replace /Applications.
  --no-open                  Install but do not launch the app.
  --reuse-app                Skip `cargo tauri build` and reuse an existing app.
  --install-path <path>      Override the .app install destination.
  -h, --help                 Show this help.

Environment overrides:
  QIANLIER_SIGN_IDENTITY, QIANLIER_APP_PROFILE, QIANLIER_NE_PROFILE,
  QIANLIER_BUILD_NUMBER, NOTARY_PROFILE
USAGE
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        --release)
            RELEASE=true
            shift
            ;;
        --identity)
            [[ $# -ge 2 ]] || { echo "✗ --identity requires a value" >&2; exit 2; }
            SIGN_IDENTITY="$2"
            shift 2
            ;;
        --app-profile)
            [[ $# -ge 2 ]] || { echo "✗ --app-profile requires a path" >&2; exit 2; }
            APP_PROFILE="$2"
            shift 2
            ;;
        --extension-profile)
            [[ $# -ge 2 ]] || { echo "✗ --extension-profile requires a path" >&2; exit 2; }
            EXT_PROFILE="$2"
            shift 2
            ;;
        --build-number)
            [[ $# -ge 2 ]] || { echo "✗ --build-number requires a value" >&2; exit 2; }
            BUILD_NUMBER="$2"
            AUTO_BUILD_NUMBER=false
            shift 2
            ;;
        --no-auto-build-number)
            AUTO_BUILD_NUMBER=false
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
        --notarize)
            NOTARIZE=true
            shift
            ;;
        --notary-profile)
            [[ $# -ge 2 ]] || { echo "✗ --notary-profile requires a value" >&2; exit 2; }
            NOTARY_PROFILE="$2"
            shift 2
            ;;
        --no-install)
            INSTALL=false
            OPEN_APP=false
            shift
            ;;
        --reuse-app)
            REUSE_APP=true
            shift
            ;;
        --no-open)
            OPEN_APP=false
            shift
            ;;
        --install-path)
            [[ $# -ge 2 ]] || { echo "✗ --install-path requires a path" >&2; exit 2; }
            INSTALL_PATH="$2"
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

if [[ -z "$BUILD_NUMBER" ]]; then
    if [[ "$AUTO_BUILD_NUMBER" == true && "$RELEASE" != true ]]; then
        # macOS CFBundleVersion accepts 10 numeric components; days since 2026
        # gives a short, monotonically increasing local-debug build number.
        BUILD_NUMBER="$(( ($(date +%s) - 1767225600) / 86400 + 2 ))"
    else
        BUILD_NUMBER="2"
    fi
fi
if ! [[ "$BUILD_NUMBER" =~ ^[0-9]+$ ]]; then
    echo "✗ Build number must be a positive integer: $BUILD_NUMBER" >&2
    exit 2
fi

if [[ "$RELEASE" == true ]]; then
    PROFILE="release"
    TIMESTAMP="${TIMESTAMP:-true}"
else
    PROFILE="debug"
    TIMESTAMP="${TIMESTAMP:-false}"
fi

if [[ "$NOTARIZE" == true && "$RELEASE" != true ]]; then
    echo "✗ --notarize is only valid with --release" >&2
    exit 2
fi
if [[ "$NOTARIZE" == true && -z "$NOTARY_PROFILE" ]]; then
    echo "✗ --notarize requires --notary-profile or NOTARY_PROFILE" >&2
    exit 2
fi
case "$INSTALL_PATH" in
    /Applications/*.app|$HOME/Applications/*.app) ;;
    *) echo "✗ Refusing install path outside /Applications: $INSTALL_PATH" >&2; exit 2 ;;
esac

fail() {
    echo "✗ $*" >&2
    exit 1
}

verify_profile_accepts_identity() {
    local profile="$1"
    local label="$2"
    local cert_sha1 decoded

    cert_sha1="${SIGN_IDENTITY// /}"
    if [[ ! "$cert_sha1" =~ ^[A-Fa-f0-9]{40}$ ]]; then
        cert_sha1="$(
            security find-identity -v -p codesigning 2>/dev/null \
                | grep -F "\"$SIGN_IDENTITY\"" \
                | awk '{print $1; exit}'
        )"
    fi
    [[ "$cert_sha1" =~ ^[A-F0-9]{40}$ ]] \
        || fail "Could not resolve codesigning identity: $SIGN_IDENTITY"

    decoded="$(mktemp -t qianlier-profile-cert)"
    security cms -D -i "$profile" >"$decoded" 2>/dev/null \
        || fail "Could not decode $label provisioning profile: $profile"

    /usr/bin/python3 - "$decoded" "$cert_sha1" <<'PY' \
        || fail "$label provisioning profile does not include the selected signing identity ($SIGN_IDENTITY): $profile"
import hashlib
import plistlib
import sys

with open(sys.argv[1], "rb") as fp:
    profile = plistlib.load(fp)
expected = sys.argv[2].lower()
raise SystemExit(
    0
    if any(
        hashlib.sha1(cert).hexdigest() == expected
        for cert in profile.get("DeveloperCertificates", [])
    )
    else 1
)
PY

    rm -f "$decoded"
}

verify_signed_entitlements() {
    local bundle="$1"
    local kind="$2"
    local entitlements

    entitlements="$(codesign -d --entitlements :- "$bundle" 2>/dev/null || true)"
    [[ -n "$entitlements" ]] || fail "No entitlements found on signed bundle: $bundle"
    echo "$entitlements" | grep -Fq '<string>content-filter-provider-systemextension</string>' \
        || fail "$kind signature lacks content-filter-provider-systemextension: $bundle"
    echo "$entitlements" | grep -Fq "<string>$APP_GROUP</string>" \
        || fail "$kind signature lacks App Group $APP_GROUP: $bundle"

    if [[ "$kind" == "App" ]]; then
        echo "$entitlements" | grep -A1 -F '<key>com.apple.developer.system-extension.install</key>' \
            | grep -Fq '<true/>' \
            || fail "App signature lacks system-extension.install: $bundle"
    fi
}

plist_value() {
    local key="$1"
    local plist="$2"
    /usr/libexec/PlistBuddy -c "Print :$key" "$plist" 2>/dev/null || true
}

profile_has_string() {
    local key="$1"
    local expected="$2"
    local plist="$3"
    /usr/libexec/PlistBuddy -x -c "Print :$key" "$plist" 2>/dev/null \
        | grep -Fq "<string>$expected</string>"
}

validate_profile() {
    local profile="$1"
    local expected_app_id="$2"
    local require_system_extension="$3"
    local decoded="$4"
    local app_id team_id

    [[ -f "$profile" ]] || fail "Provisioning profile not found: $profile"
    security cms -D -i "$profile" >"$decoded" 2>/dev/null \
        || fail "Could not decode provisioning profile: $profile"

    app_id="$(plist_value "Entitlements:com.apple.application-identifier" "$decoded")"
    [[ "$app_id" == "$expected_app_id" ]] \
        || fail "Profile app ID is '$app_id', expected '$expected_app_id': $profile"

    team_id="$(plist_value "TeamIdentifier:0" "$decoded")"
    [[ "$team_id" == "$TEAM_ID" ]] \
        || fail "Profile Team ID is '$team_id', expected '$TEAM_ID': $profile"

    profile_has_string "Entitlements:com.apple.developer.networking.networkextension" \
        "content-filter-provider-systemextension" "$decoded" \
        || fail "Profile lacks content-filter-provider-systemextension: $profile"
    profile_has_string "Entitlements:com.apple.security.application-groups" \
        "$APP_GROUP" "$decoded" \
        || fail "Profile lacks App Group $APP_GROUP: $profile"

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

    if [[ "$require_system_extension" == true ]]; then
        [[ "$(plist_value "Entitlements:com.apple.developer.system-extension.install" "$decoded")" == "true" ]] \
            || fail "Profile lacks com.apple.developer.system-extension.install: $profile"
    fi
}

find_installed_profile() {
    local expected_app_id="$1"
    local require_system_extension="$2"
    local dir candidate decoded app_id
    local -a search_dirs=(
        "$HOME/Library/Developer/Xcode/UserData/Provisioning Profiles"
        "/Library/Developer/Xcode/ProvisioningProfiles"
        "/Library/MobileDevice/Provisioning Profiles"
    )

    decoded="$(mktemp -t qianlier-profile-scan)"
    for dir in "${search_dirs[@]}"; do
        [[ -d "$dir" ]] || continue
        while IFS= read -r -d '' candidate; do
            if security cms -D -i "$candidate" >"$decoded" 2>/dev/null; then
                app_id="$(plist_value "Entitlements:com.apple.application-identifier" "$decoded")"
                if [[ "$app_id" == "$expected_app_id" ]]; then
                    validate_profile "$candidate" "$expected_app_id" "$require_system_extension" "$decoded"
                    rm -f "$decoded"
                    printf '%s\n' "$candidate"
                    return 0
                fi
            fi
        done < <(find "$dir" -type f \( -name '*.provisionprofile' -o -name '*.mobileprovision' \) -print0)
    done
    rm -f "$decoded"
    return 1
}

ensure_profile() {
    local explicit="$1"
    local repo_default="$2"
    local expected_app_id="$3"
    local require_system_extension="$4"
    local label="$5"
    local decoded discovered

    decoded="$(mktemp -t qianlier-profile)"
    if [[ -f "$explicit" ]]; then
        validate_profile "$explicit" "$expected_app_id" "$require_system_extension" "$decoded"
        rm -f "$decoded"
        printf '%s\n' "$explicit"
        return 0
    fi

    if [[ "$explicit" != "$repo_default" ]]; then
        rm -f "$decoded"
        fail "$label profile path does not exist: $explicit"
    fi

    echo "ℹ $label profile not found in src-tauri/profiles; searching installed Xcode profiles…" >&2
    if discovered="$(find_installed_profile "$expected_app_id" "$require_system_extension")"; then
        echo "ℹ Using $label profile: $discovered" >&2
        printf '%s\n' "$discovered"
    else
        rm -f "$decoded"
        local flag="extension-profile"
        [[ "$label" == "App" ]] && flag="app-profile"
        print_installed_qianlier_profiles >&2
        fail "$label provisioning profile for $expected_app_id is missing. Download it from Apple Developer or pass --$flag <path>."
    fi
}

print_installed_qianlier_profiles() {
    local dir candidate decoded name app_id team_id
    local -a search_dirs=(
        "$HOME/Library/Developer/Xcode/UserData/Provisioning Profiles"
        "/Library/Developer/Xcode/ProvisioningProfiles"
        "/Library/MobileDevice/Provisioning Profiles"
    )

    echo "ℹ Installed macOS Qianlier provisioning profiles:" >&2
    for dir in "${search_dirs[@]}"; do
        [[ -d "$dir" ]] || continue
        while IFS= read -r -d '' candidate; do
            decoded="$(mktemp -t qianlier-profile-list)"
            if security cms -D -i "$candidate" >"$decoded" 2>/dev/null; then
                app_id="$(plist_value "Entitlements:com.apple.application-identifier" "$decoded")"
                case "$app_id" in
                    *qianlier*)
                        name="$(plist_value "Name" "$decoded")"
                        team_id="$(plist_value "TeamIdentifier:0" "$decoded")"
                        printf '   - %s [%s] team=%s\n     %s\n' "$name" "$app_id" "$team_id" "$candidate" >&2
                        ;;
                esac
            fi
            rm -f "$decoded"
        done < <(find "$dir" -type f \( -name '*.provisionprofile' -o -name '*.mobileprovision' \) -print0)
    done
}

[[ "$(uname -s)" == "Darwin" ]] || fail "This script only supports macOS."
IDENTITY_TO_FIND="$SIGN_IDENTITY"
if [[ "$IDENTITY_TO_FIND" =~ ^[A-Fa-f0-9]{40}$ ]]; then
    IDENTITY_TO_FIND="$(printf '%s' "$IDENTITY_TO_FIND" | tr '[:lower:]' '[:upper:]')"
fi
security find-identity -v -p codesigning 2>/dev/null | grep -Fq -- "$IDENTITY_TO_FIND" \
    || fail "Codesigning identity not found: $SIGN_IDENTITY"

APP_PROFILE="$(ensure_profile "$APP_PROFILE" "$SCRIPT_DIR/profiles/Qianlier_macOS_DevID.provisionprofile" \
    "$TEAM_ID.$APP_BUNDLE_ID" true "App")"
EXT_PROFILE="$(ensure_profile "$EXT_PROFILE" "$SCRIPT_DIR/profiles/Qianlier_macextension_ID.provisionprofile" \
    "$TEAM_ID.$EXTENSION_BUNDLE_ID" false "Extension")"

APP="$REPO_ROOT/target/$PROFILE/bundle/macos/$APP_NAME.app"
SYSEXT="$SCRIPT_DIR/nepacket-extension/build/$EXTENSION_BUNDLE_ID.systemextension"

# ── 1. Build + sign the Network Extension ───────────────────────────────────
echo "▶ [1/5] Building Network Extension…"
extension_args=(--identity "$SIGN_IDENTITY" --profile "$EXT_PROFILE" --build-number "$BUILD_NUMBER")
if [[ "$TIMESTAMP" == true ]]; then
    extension_args+=(--timestamp)
else
    extension_args+=(--no-timestamp)
fi
"$SCRIPT_DIR/build-nepacket-extension.sh" "${extension_args[@]}"
[[ -d "$SYSEXT" ]] || fail "System extension bundle missing after build: $SYSEXT"

# ── 2. Build or reuse the app bundle ────────────────────────────────────────
if [[ "$REUSE_APP" == true ]]; then
    echo "▶ [2/5] Reusing existing $PROFILE app bundle…"
    [[ -d "$APP" ]] || fail "Reused app bundle not found: $APP (run without --reuse-app first)"
else
    echo "▶ [2/5] Building $PROFILE app bundle…"
    cd "$REPO_ROOT"
    tauri_args=(tauri build --bundles app)
    if [[ "$RELEASE" != true ]]; then
        tauri_args+=(--debug)
    fi
    APPLE_SIGNING_IDENTITY="$SIGN_IDENTITY" cargo "${tauri_args[@]}"
    [[ -d "$APP" ]] || fail "App bundle not found: $APP"
fi

# ── 3. Embedded code and profiles ───────────────────────────────────────────
echo "▶ [3/5] Embedding System Extension and provisioning profiles…"
DEST="$APP/Contents/Library/SystemExtensions"
mkdir -p "$DEST"
rm -rf "$DEST/$EXTENSION_BUNDLE_ID.systemextension"
cp -R "$SYSEXT" "$DEST/"
cp "$APP_PROFILE" "$APP/Contents/embedded.provisionprofile"
verify_profile_accepts_identity "$APP_PROFILE" "App"
verify_profile_accepts_identity "$EXT_PROFILE" "Extension"

# ── 4. Re-sign and verify the outer bundle ──────────────────────────────────
echo "▶ [4/5] Re-signing app bundle…"
codesign_args=(
    --force
    --sign "$SIGN_IDENTITY"
    --options runtime
    --entitlements "$SCRIPT_DIR/Qianlier.entitlements"
)
if [[ "$TIMESTAMP" == true ]]; then
    codesign_args+=(--timestamp)
else
    echo "ℹ Skipping Apple timestamp (offline/local build)."
fi
codesign "${codesign_args[@]}" "$APP"
codesign --verify --deep --strict --verbose=2 "$APP"
verify_signed_entitlements "$APP" "App"
verify_signed_entitlements "$APP/Contents/Library/SystemExtensions/$EXTENSION_BUNDLE_ID.systemextension" "Extension"
[[ -f "$APP/Contents/embedded.provisionprofile" ]] \
    || fail "Container app provisioning profile is missing"
[[ -f "$APP/Contents/Library/SystemExtensions/$EXTENSION_BUNDLE_ID.systemextension/Contents/embedded.provisionprofile" ]] \
    || fail "Extension provisioning profile is missing from embedded extension"

# ── 5. Notarize / install / launch ──────────────────────────────────────────
if [[ "$NOTARIZE" == true ]]; then
    echo "▶ [5/5] Notarizing and stapling…"
    ZIP="$REPO_ROOT/target/$PROFILE/bundle/macos/$APP_NAME.zip"
    ditto -c -k --keepParent "$APP" "$ZIP"
    xcrun notarytool submit "$ZIP" --keychain-profile "$NOTARY_PROFILE" --wait
    xcrun stapler staple "$APP"
    rm -f "$ZIP"
else
    echo "▶ [5/5] Skipping notarization."
fi

if [[ "$INSTALL" != true ]]; then
    echo "✅ Built and verified: $APP"
    echo "   Manual install: ditto \"$APP\" \"$INSTALL_PATH\""
    exit 0
fi

echo "▶ Installing $INSTALL_PATH…"
if pgrep -x "$APP_NAME" >/dev/null 2>&1; then
    echo "ℹ Quitting running $APP_NAME…"
    osascript -e "tell application id \"$APP_BUNDLE_ID\" to quit" >/dev/null 2>&1 || true
    for _ in {1..20}; do
        pgrep -x "$APP_NAME" >/dev/null 2>&1 || break
        sleep 0.25
    done
    pkill -TERM -x "$APP_NAME" 2>/dev/null || true
    sleep 0.5
    pkill -KILL -x "$APP_NAME" 2>/dev/null || true
fi

rm -rf "$INSTALL_PATH"
ditto "$APP" "$INSTALL_PATH"
codesign --verify --deep --strict --verbose=2 "$INSTALL_PATH"
verify_signed_entitlements "$INSTALL_PATH" "App"
verify_signed_entitlements "$INSTALL_PATH/Contents/Library/SystemExtensions/$EXTENSION_BUNDLE_ID.systemextension" "Extension"

echo "✅ Installed: $INSTALL_PATH (extension build $BUILD_NUMBER)"
if [[ "$OPEN_APP" == true ]]; then
    echo "▶ Launching…"
    open -n "$INSTALL_PATH"
    echo "ℹ On first activation, approve the extension in System Settings → Privacy & Security."
else
    echo "ℹ Installed without launching."
fi

cat <<EOF

Inspect after starting System Capture:
  systemextensionsctl list | grep -i qianlier
  ls -l /tmp/qianlier-packets.sock
  log stream --predicate 'subsystem == "com.apple.sysextd"' --info --debug
EOF
