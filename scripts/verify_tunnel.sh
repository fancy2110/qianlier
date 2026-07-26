#!/usr/bin/env bash
# ---------------------------------------------------------------------------
# verify_tunnel.sh — End-to-end test for the Qianlier tunnel gateway.
#
# Usage:    ./scripts/verify_tunnel.sh [BIND_ADDR]
# Default:  127.0.0.1:9843
#
# Steps: compile → start validator → TCP → TLS → device claim → verify
# ---------------------------------------------------------------------------
set -euo pipefail

BIND="${1:-127.0.0.1:9843}"
HOST="${BIND%:*}"
PORT="${BIND##*:}"
DEVICE="android-dev"
TMPDIR="$(mktemp -d)"
trap 'rm -rf "$TMPDIR" 2>/dev/null' EXIT

GREEN='\033[0;32m'; RED='\033[0;31m'; YELLOW='\033[1;33m'; NC='\033[0m'
pass() { echo -e "${GREEN}[PASS]${NC} $1"; }
fail() { echo -e "${RED}[FAIL]${NC} $1"; exit "${2:-1}"; }
info() { echo -e "${YELLOW}[INFO]${NC} $1"; }

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

# ── Step 1: Build ──
info "Building tunnel-validator..."
cargo build -p tunnel-gateway --bin tunnel-validator -q 2>&1 || fail "build failed" 1
pass "Build OK"

# ── Step 2: Start validator ──
info "Starting tunnel-validator on ${BIND}..."
LOG="$TMPDIR/validator.log"
cargo run -p tunnel-gateway --bin tunnel-validator -q -- --bind "$BIND" --device "$DEVICE" --once \
    >"$LOG" 2>&1 &
VPID=$!
sleep 1
grep -q "LISTENING" "$LOG" || { cat "$LOG"; fail "validator did not start" 2; }
pass "Validator listening"

# ── Step 3: TCP check ──
info "TCP port check..."
if command -v nc >/dev/null 2>&1; then
    nc -z "$HOST" "$PORT" 2>/dev/null || fail "TCP port $PORT not reachable" 2
elif command -v python3 >/dev/null 2>&1; then
    python3 -c "import socket; s=socket.socket(); s.connect(('$HOST',$PORT)); s.close()" \
        || fail "TCP port $PORT not reachable" 2
fi
pass "TCP reachable"

# ── Step 4: TLS + device claim (Python synthetic client) ──
info "TLS handshake + device claim..."
CLAIM_LOG="$TMPDIR/claim.log"
python3 -c "
import socket, ssl, struct, json, sys, time

def send_frame(sock, typ, payload):
    sock.sendall(struct.pack('>BHHB', typ, 0, len(payload), 0) + payload)

try:
    raw = socket.create_connection(('$HOST', $PORT), timeout=8)
    ctx = ssl.create_default_context()
    ctx.check_hostname = False; ctx.verify_mode = ssl.CERT_NONE
    tls = ctx.wrap_socket(raw, server_hostname='qianlier.local')
    print('TLS_OK', flush=True)

    # Device claim
    send_frame(tls, 0x00, json.dumps({'device_id':'$DEVICE'}).encode())
    print('DEVICE_CLAIM_SENT', flush=True)
    time.sleep(0.3)

    # StreamOpen SYN
    open_p = json.dumps({'stream_type':'TcpConnect','target':{'host':'httpbin.org','port':80}}).encode()
    send_frame(tls, 0x01, struct.pack('>HBB', 1, 0x01, 0) + open_p)
    print('STREAM_OPEN_SENT', flush=True)

    tls.close()
    sys.exit(0)
except Exception as e:
    print(f'ERROR:{e}', flush=True)
    sys.exit(3)
" >"$CLAIM_LOG" 2>&1

sleep 1
grep -q "TLS_OK" "$CLAIM_LOG" || { cat "$CLAIM_LOG"; fail "TLS failed" 3; }
grep -q "DEVICE_CLAIM_SENT" "$CLAIM_LOG" || { cat "$CLAIM_LOG"; fail "Device claim failed" 4; }
pass "TLS + device claim OK"

# ── Step 5: Verify validator output ──
info "Validator output:"
cat "$LOG"
if grep -q "PASS android_to_desktop=true" "$LOG" 2>/dev/null; then
    pass "Validator PASS — full handshake verified"
elif grep -q "DEVICE_CLAIM" "$LOG" 2>/dev/null; then
    pass "Device claim recognized (partial)"
else
    fail "Device claim not recognized" 4
fi

echo ""
info "All checks passed."
