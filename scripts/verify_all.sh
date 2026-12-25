#!/usr/bin/env bash
# Run all offline tiers, or stop at a specified tier. See docs/verification-workflow.md.
set -euo pipefail
cd "$(dirname "$0")/.."

MAX_TIER=3
if (( $# )); then
    if [[ $# != 2 || $1 != --tier || ! ${2:-} =~ ^[123]$ ]]; then
        echo "Usage: $0 [--tier 1|2|3]" >&2
        exit 2
    fi
    MAX_TIER="$2"
fi
if [[ $(uname -s) == Darwin ]]; then
    export MACOSX_DEPLOYMENT_TARGET=15.0
fi

# Keep Rust tests away from the developer's settings, sessions and CA files.
test_home="$(mktemp -d)"
trap 'rm -rf "$test_home"' EXIT
isolated() (
    export CARGO_HOME="${CARGO_HOME:-$HOME/.cargo}" RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}"
    export HOME="$test_home" XDG_CONFIG_HOME="$test_home/.config"
    "$@"
)

steps=0
failed=()
run_step() {
    local label="$1"
    shift
    steps=$((steps + 1))
    printf '\n▶ %s\n' "$label"
    if "$@"; then
        echo "[PASS] $label"
    else
        echo "[FAIL] $label"
        failed+=("$label")
    fi
}

echo "=== Tier 1: format, packages and static analysis ==="
run_step "verification regression tests" python3 -B scripts/verify_gates_test.py
run_step "offline macOS release policy" python3 -B scripts/release_test.py
run_step "native dependency graph" python3 scripts/verify_native.py graph
run_step "cargo fmt" cargo fmt --all -- --check
run_step "cargo check" cargo check --locked --workspace --all-targets
run_step "cargo clippy" cargo clippy --locked --workspace --all-targets -- -D warnings
run_step "frontend types" pnpm check

if (( MAX_TIER >= 2 )); then
    echo "=== Tier 2: workspace and retained frontend ==="
    run_step "cargo test" isolated cargo test --locked --workspace --no-fail-fast
    run_step "GPUI Kit" isolated python3 scripts/verify_native.py kit
    run_step "compatibility" isolated python3 scripts/verify_native.py compat
    run_step "IPC bindings" python3 scripts/verify_native.py bindings
    run_step "frontend tests" pnpm test
    run_step "frontend build" pnpm build:web
    run_step "layout contract" pnpm check:layout
fi

if (( MAX_TIER >= 3 )); then
    echo "=== Tier 3: fixtures, loopback traffic and native release ==="
    run_step "fixture drift" ./scripts/verify_fixtures.sh
    run_step "traffic replay" isolated python3 scripts/verify_native.py replay
    run_step "validator handshake" isolated ./scripts/verify_tunnel.sh 127.0.0.1:19843
    run_step "desktop release" cargo build --locked --release -p qianlier-desktop
fi

if (( steps == 0 || ${#failed[@]} )); then
    echo "${#failed[@]} of $steps steps failed"
    printf '  %s\n' "${failed[@]}"
    exit 1
fi
echo "Offline tiers 1–$MAX_TIER passed ($steps steps)"
