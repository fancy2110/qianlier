#!/usr/bin/env bash
# Live ts-rs hosts only. The standalone GPUI backend has no exporter.
set -euo pipefail
cd "$(dirname "$0")/.."

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
# Legacy DTO export_to paths start with ../../src/lib/types/generated/.
export TS_RS_EXPORT_DIR="$tmp/host/bindings"
mkdir -p "$TS_RS_EXPORT_DIR"
cargo test --locked -p qianlier --lib export_bindings_ -- --format pretty | tee "$tmp/run"
target=src/lib/types/generated
if ! grep -Eq '^test .*export_bindings_.* \.\.\. ok$' "$tmp/run" ||
   ! compgen -G "$tmp/$target/*.ts" >/dev/null; then
    echo "No ts-rs bindings generated. This gate requires a live IPC host." >&2
    exit 1
fi
/usr/bin/diff -ru "$target" "$tmp/$target"
changes="$(git status --porcelain --untracked-files=all -- "$target")"
test -z "$changes" || {
    echo "Uncommitted TypeScript binding changes in $target" >&2
    exit 1
}
echo "Generated TypeScript bindings match Rust DTOs"
