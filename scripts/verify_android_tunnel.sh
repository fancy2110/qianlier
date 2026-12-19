#!/usr/bin/env bash
set -euo pipefail

DEVICE="${ANDROID_SERIAL:-emulator-5554}"
PORT="${QIANLIER_TUNNEL_PORT:-9843}"

command -v adb >/dev/null || {
  echo "adb is required" >&2
  exit 1
}

adb -s "$DEVICE" get-state >/dev/null
adb -s "$DEVICE" reverse "tcp:$PORT" "tcp:$PORT"

echo "Android reverse transport is ready: $DEVICE tcp:$PORT -> desktop tcp:$PORT"
echo "Start capture in the Android app, then open any app that creates network traffic."
echo "Waiting for one Android stream..."

exec cargo run --locked -p tunnel-gateway --bin tunnel-validator -- \
  --bind "127.0.0.1:$PORT" \
  --device android-dev \
  --once
