#!/usr/bin/env bash
# =============================================================================
# verify_fixtures.sh — fixture corpus drift gate
# =============================================================================
# The scenario corpus in crates/proxy/src/fixtures.rs is the single source of
# truth for deterministic traffic. The frontend consumes a generated JSON copy at
# src/lib/fixtures/scenarios.json so browser-mode mock data matches the backend.
#
# This script regenerates that copy and fails when it differs from the committed
# file, which is what keeps the two from silently drifting apart.
#
# Usage:
#   ./scripts/verify_fixtures.sh          # check for drift (CI mode)
#   ./scripts/verify_fixtures.sh --write  # regenerate after editing fixtures.rs
# =============================================================================
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

TARGET="src/lib/fixtures/scenarios.json"
MODE="${1:-check}"

GREEN='\033[32m'; RED='\033[31m'; YELLOW='\033[33m'; NC='\033[0m'

TMP="$(mktemp "${TMPDIR:-/tmp}/qianlier-fixtures.XXXXXX")"
trap 'rm -f "$TMP"' EXIT

printf "%bGenerating fixture export...%b\n" "${YELLOW}" "${NC}"
cargo run --locked -q -p trafficgen -- export-fixtures >"$TMP"

if [ "$MODE" = "--write" ]; then
    mv "$TMP" "$TARGET"
    trap - EXIT
    printf "%b[OK]%b Regenerated %s\n" "${GREEN}" "${NC}" "$TARGET"
    exit 0
fi

# Hardcode /usr/bin/diff: on some macOS machines a DevEco toolchain diff sits
# earlier in PATH and silently exits 0 on differing files, which would make
# this drift gate always pass. Do not simplify back to bare diff.
if ! /usr/bin/diff -u "$TARGET" "$TMP" >/dev/null 2>&1; then
    printf "%b[FAIL]%b %s is out of sync with crates/proxy/src/fixtures.rs\n" \
        "${RED}" "${NC}" "$TARGET"
    /usr/bin/diff -u "$TARGET" "$TMP" | head -40 || true
    printf "\nRun ./scripts/verify_fixtures.sh --write to regenerate.\n"
    exit 1
fi

printf "%b[OK]%b %s matches the Rust scenario corpus\n" "${GREEN}" "${NC}" "$TARGET"
