#!/bin/bash
# Only preinstalled tools. The build receives no runner tokens or command files.
set -euo pipefail
umask 077
exec 3>&1 >/dev/null 2>&1
phase=preflight
trap 'echo "MAS | isolated build failed during $phase" >&3' ERR
root="$(cd "$RUNNER_TEMP" && pwd -P)/qianlier-mas"
mkdir "$root" "$root/private" "$root/build"
build="$root/build"
phase=cms-helper
swiftc -target arm64-apple-macos15.0 scripts/mas_profile.swift -o "$root/private/cms"
phase=toolchain
rust="$(dirname "$(rustup which rustc)")"
test "$(rustc -V | cut -d' ' -f2)" = 1.100.1
test "$(uname -m)" = arm64
phase=compilation
/usr/bin/env -i SDKROOT="$(xcrun --show-sdk-path)" PATH="$rust:$(dirname "$(xcrun --find swiftc)"):/usr/bin:/bin:/usr/sbin:/sbin" HOME="$build" \
    TMPDIR="$build/" CARGO_HOME="$build/cargo" CARGO_TARGET_DIR="$build/target" \
    CLANG_MODULE_CACHE_PATH="$build/modules" MACOSX_DEPLOYMENT_TARGET=15.0 \
    /usr/bin/sandbox-exec -D BUILD="$build" -D PRIVATE="$root/private" \
    -f scripts/mas_build.sb "$(xcrun --find python3)" -B scripts/verify_macos.py \
    --build-mas "$build/Qianlier.app" 3>&-
echo "MAS | locked GPUI and Swift arm64 compilation passed" >&3
