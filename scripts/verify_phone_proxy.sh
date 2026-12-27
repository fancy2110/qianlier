#!/usr/bin/env bash
# Simulate a phone using Qianlier as its LAN HTTP/HTTPS proxy and verify
# HTTP/HTTPS correctness, data-type rendering inputs, /cert trust chain and
# session_store records. Thin wrapper around scripts/verify_phone_proxy.py
# (mirrors scripts/verify_tunnel.sh).
set -euo pipefail
cd "$(dirname "$0")/.."
exec python3 -B scripts/verify_phone_proxy.py "$@"
