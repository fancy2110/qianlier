#!/usr/bin/env bash
# =============================================================================
# verify_ts_bindings.sh — TypeScript IPC binding drift gate
# =============================================================================
# DTOs annotated with `#[ts(export)]` (currently the tunnel command DTOs in
# src-tauri/src/commands/tunnel.rs) auto-generate bindings under
# src/lib/types/generated/ when `cargo test` runs. This script regenerates them
# and fails if the committed files differ, so Rust DTOs and their TypeScript
# mirrors can never silently drift.
set -euo pipefail

RED='\033[31m'; GREEN='\033[32m'; NC='\033[0m'

# Regenerate (ts-rs exports run as part of the test binary).
cargo test -q -p qianlier --lib >/dev/null 2>&1

# Only tracked-file modifications count as drift; brand-new generated files
# (first bootstrap) are reported separately as something to commit.
modified="$(git status --porcelain -- src/lib/types/generated/ | grep -E '^ ?M' || true)"
untracked="$(git status --porcelain -- src/lib/types/generated/ | grep -E '^\?\?' || true)"

if [ -n "${modified}" ]; then
    printf "%b[FAIL]%b Generated TypeScript bindings are out of sync with Rust DTOs:\n" "${RED}" "${NC}"
    git --no-pager diff --stat -- src/lib/types/generated/ || true
    printf "\nRun this script (or \`cargo test -p qianlier\`) and commit the regenerated files under src/lib/types/generated/.\n"
    exit 1
fi

if [ -n "${untracked}" ]; then
    printf "%b[NOTE]%b New generated binding files present — git add them with the DTO change:\n" "${YELLOW:-\033[33m}" "${NC}"
    printf '%s\n' "${untracked}"
fi

printf "%b[OK]%b TypeScript bindings match Rust DTOs\n" "${GREEN}" "${NC}"
