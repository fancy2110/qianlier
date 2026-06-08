#!/bin/bash
# Qianlier HTTPS MITM Integration Test
# Tests: CA generation, HTTP proxy, HTTPS MITM interception
# Usage: ./test-mitm.sh [port]
# Default port: 8080

set -e

PORT="${1:-8080}"
PROXY="http://localhost:${PORT}"
CA_DIR="$HOME/.qianlier/ca"
CA_CERT="$CA_DIR/root-ca.pem"
PASS=0
FAIL=0

red() { echo -e "\033[31m$1\033[0m"; }
green() { echo -e "\033[32m$1\033[0m"; }
pass() { green "  ✓ PASS: $1"; PASS=$((PASS+1)); }
fail() { red "  ✗ FAIL: $1"; FAIL=$((FAIL+1)); }

echo "=== Qianlier MITM Test ==="
echo ""

# ── Test 1: Check CA certificate exists ──
echo "--- CA Certificate ---"
if [ -f "$CA_CERT" ]; then
    pass "CA cert found at $CA_CERT"
else
    fail "CA cert NOT found at $CA_CERT. Start Qianlier first (cargo run -p Qianlier)"
    exit 1
fi

# ── Test 2: Check proxy is reachable ──
echo ""
echo "--- Proxy Health ---"
if curl -s --max-time 3 "$PROXY" > /dev/null 2>&1; then
    pass "Proxy is reachable at $PROXY"
else
    fail "Proxy NOT reachable at $PROXY. Is Qianlier running with proxy started?"
    echo "    Start: cargo run -p Qianlier, then click Start button"
    exit 1
fi

# ── Test 3: HTTP proxy (plain) ──
# echo ""
# echo "--- HTTP Proxy Test ---"
# HTTP_RESP=$(curl -s -x "$PROXY" --max-time 10 http://httpbin.org/get 2>&1)
# if echo "$HTTP_RESP" | grep -q '"url"'; then
#     pass "HTTP proxy: got valid response from httpbin.org"
# else
#     fail "HTTP proxy: unexpected response: $(echo "$HTTP_RESP" | head -c 200)"
# fi

# ── Test 4: HTTPS MITM (the critical test) ──
echo ""
echo "--- HTTPS MITM Test ---"
HTTPS_RESP=$(curl -s -x "$PROXY" --max-time 15 -k https://www.baidu.com 2>&1)
if echo "$HTTPS_RESP" | grep -qi 'baidu'; then
    pass "HTTPS MITM: successfully fetched https://www.baidu.com through proxy"
else
    fail "HTTPS MITM: failed to fetch https://www.baidu.com"
    echo "    Response preview: $(echo "$HTTPS_RESP" | head -c 200)"
fi

# ── Test 5: HTTPS with certificate check ──
echo ""
echo "--- HTTPS MITM Cert Check ---"
# Install CA cert for this test session
CERT_INFO=$(curl -s -x "$PROXY" --max-time 15 \
    --cacert "$CA_CERT" \
    https://www.baidu.com 2>&1 | head -c 100 || echo "")
if echo "$CERT_INFO" | grep -qi 'baidu'; then
    pass "HTTPS MITM with CA trust: request succeeded with --cacert"
else
    fail "HTTPS MITM with CA trust: request failed"
    echo "    This may be OK if CA cert not in trust store yet"
fi

# ── Summary ──
echo ""
echo "=== Results: $PASS passed, $FAIL failed ==="
if [ "$FAIL" -gt 0 ]; then
    red "Some tests FAILED. Check proxy logs for details."
    exit 1
else
    green "All tests PASSED. HTTPS MITM is working!"
    exit 0
fi
