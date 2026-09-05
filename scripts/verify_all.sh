#!/usr/bin/env bash
# =============================================================================
# verify_all.sh — layered verification entrypoint
# =============================================================================
# Runs the checks that need no running app, no device, and no internet, in
# increasing cost order. This is the loop an agent or CI can drive end to end.
#
# Usage:
#   ./scripts/verify_all.sh            # all offline tiers
#   ./scripts/verify_all.sh --tier 2   # stop after tier 2
#
# Tiers:
#   1  format + static analysis (cargo fmt, clippy, svelte-check)
#   2  unit/integration tests (cargo test, UI layout contract)
#   3  fixture drift gate + offline traffic replay (trafficgen)
#
# Not covered here (needs a running app or real device):
#   ./scripts/verify_proxy.sh 8080 8443     external upstream response matrix
#   ./scripts/verify_tunnel.sh              tunnel gateway handshake
#   ./scripts/verify_android_tunnel.sh      Android VpnService validation
# =============================================================================
set -uo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

MAX_TIER=3
if [ "${1:-}" = "--tier" ]; then
    MAX_TIER="${2:-3}"
fi

GREEN='\033[32m'; RED='\033[31m'; YELLOW='\033[33m'; NC='\033[0m'
FAILED=()

run_step() {
    local label="$1"
    shift
    printf "\n%b▶ %s%b\n" "${YELLOW}" "${label}" "${NC}"
    if "$@"; then
        printf "%b[PASS]%b %s\n" "${GREEN}" "${NC}" "${label}"
    else
        printf "%b[FAIL]%b %s\n" "${RED}" "${NC}" "${label}"
        FAILED+=("${label}")
    fi
}

svelte_check() {
    CI=true ./node_modules/.bin/svelte-check --tsconfig ./tsconfig.json
}

vitest_run() {
    ./node_modules/.bin/vitest run
}

# ── Tier 1: static ──
if [ "$MAX_TIER" -ge 1 ]; then
    printf "%b=== Tier 1: format and static analysis ===%b\n" "${YELLOW}" "${NC}"
    run_step "cargo fmt" cargo fmt --all -- --check
    run_step "cargo clippy" cargo clippy --workspace --all-targets -- -D warnings
    run_step "svelte-check" svelte_check
fi

# ── Tier 2: tests ──
if [ "$MAX_TIER" -ge 2 ]; then
    printf "\n%b=== Tier 2: automated tests ===%b\n" "${YELLOW}" "${NC}"
    run_step "cargo test" cargo test --workspace
    run_step "TS IPC bindings drift" ./scripts/verify_ts_bindings.sh
    run_step "vitest (store logic)" vitest_run
    run_step "UI layout contract" node scripts/verify-ui-layout.mjs
fi

# ── Tier 3: offline traffic ──
if [ "$MAX_TIER" -ge 3 ]; then
    printf "\n%b=== Tier 3: offline traffic verification ===%b\n" "${YELLOW}" "${NC}"
    run_step "fixture drift gate" ./scripts/verify_fixtures.sh
    run_step "offline traffic replay" cargo run -q -p trafficgen -- verify
fi

printf "\n%b┌─────────────────────────────────────────────┐%b\n" "${YELLOW}" "${NC}"
if [ "${#FAILED[@]}" -eq 0 ]; then
    printf "%b│%b  %ball offline verification passed%b\n" "${YELLOW}" "${NC}" "${GREEN}" "${NC}"
    printf "%b└─────────────────────────────────────────────┘%b\n" "${YELLOW}" "${NC}"
    exit 0
fi

printf "%b│%b  %b%s step(s) failed:%b\n" "${YELLOW}" "${NC}" "${RED}" "${#FAILED[@]}" "${NC}"
for step in "${FAILED[@]}"; do
    printf "%b│%b    - %s\n" "${YELLOW}" "${NC}" "${step}"
done
printf "%b└─────────────────────────────────────────────┘%b\n" "${YELLOW}" "${NC}"
exit 1
