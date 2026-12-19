#!/usr/bin/env bash
# Self-contained loopback handshake. The app gateway and Android are separate checks.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo build --locked -p tunnel-gateway --bin tunnel-validator
exec python3 scripts/verify_tunnel.py "$@"
