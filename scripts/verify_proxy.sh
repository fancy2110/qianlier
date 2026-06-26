#!/usr/bin/env bash
# =============================================================================
# verify_proxy.sh — Qianlier 代理功能验证脚本
# =============================================================================
# 用法:
#   ./scripts/verify_proxy.sh                          # 使用默认端口 8080/8443
#   ./scripts/verify_proxy.sh 8080 8443                # 指定端口
#   ./scripts/verify_proxy.sh 3128 3129                # 自定义端口
#
# 前置条件:
#   - Qianlier 应用已启动，代理状态为 Running
#   - 系统已安装 curl
#
# 测试层级:
#   Level 1: TCP 端口存活检查
#   Level 2: HTTP 明文转发验证
#   Level 3: HTTPS CONNECT 隧道（MITM 不验证证书）
#   Level 3b: HTTPS CONNECT 隧道（使用代理 CA 证书验证）
#   Level 5: 端到端请求详情
# =============================================================================

set -uo pipefail

HTTP_PORT="${1:-8080}"
HTTPS_PORT="${2:-8443}"
PROXY="http://127.0.0.1:${HTTP_PORT}"

PASS=0
FAIL=0
SKIP=0

RED='\033[31m'
GREEN='\033[32m'
YELLOW='\033[33m'
BLUE='\033[34m'
NC='\033[0m'

result() {
    local status="$1"
    shift
    if [ "${status}" -eq 0 ]; then
        echo -e "  ${GREEN}PASS${NC} $*"
        PASS=$((PASS + 1))
    elif [ "${status}" -eq 2 ]; then
        echo -e "  ${BLUE}SKIP${NC} $*"
        SKIP=$((SKIP + 1))
    else
        echo -e "  ${RED}FAIL${NC} $*"
        FAIL=$((FAIL + 1))
    fi
}

cleanup() {
    # 确保后台 curl 进程被清理
    wait 2>/dev/null || true
}
trap cleanup EXIT

echo -e "${YELLOW}┌─────────────────────────────────────────────┐${NC}"
echo -e "${YELLOW}│  Qianlier Proxy Verification Script        │${NC}"
echo -e "${YELLOW}│  HTTP=${HTTP_PORT}  HTTPS=${HTTPS_PORT}                          │${NC}"
echo -e "${YELLOW}└─────────────────────────────────────────────┘${NC}"

# ─── Level 1: 代理存活 ───
echo -e "\n${YELLOW}=== Level 1: 代理存活检查 ===${NC}"

if command -v nc &>/dev/null; then
    echo -n "  检查 TCP ${HTTP_PORT}... "
    if nc -z -w 3 127.0.0.1 "${HTTP_PORT}" 2>/dev/null; then
        result 0 "HTTP 端口 ${HTTP_PORT} 可达 (netcat)"
    else
        result 1 "HTTP 端口 ${HTTP_PORT} 不可达"
    fi

    echo -n "  检查 TCP ${HTTPS_PORT}... "
    if nc -z -w 3 127.0.0.1 "${HTTPS_PORT}" 2>/dev/null; then
        result 0 "HTTPS 端口 ${HTTPS_PORT} 可达 (netcat)"
    else
        result 1 "HTTPS 端口 ${HTTPS_PORT} 不可达"
    fi
elif command -v lsof &>/dev/null; then
    if lsof -iTCP:"${HTTP_PORT}" -sTCP:LISTEN -t &>/dev/null; then
        result 0 "HTTP 端口 ${HTTP_PORT} 监听中 (lsof)"
    else
        result 1 "HTTP 端口 ${HTTP_PORT} 未监听"
    fi
    if lsof -iTCP:"${HTTPS_PORT}" -sTCP:LISTEN -t &>/dev/null; then
        result 0 "HTTPS 端口 ${HTTPS_PORT} 监听中 (lsof)"
    else
        result 1 "HTTPS 端口 ${HTTPS_PORT} 未监听"
    fi
else
    # 用 curl 间接检查
    if curl -s -o /dev/null --connect-timeout 3 "${PROXY}" 2>/dev/null; then
        result 0 "代理端口 ${HTTP_PORT} 响应中"
    else
        HTTP_CODE=$(curl -s -o /dev/null -w "%{http_code}" --connect-timeout 3 "${PROXY}" 2>/dev/null || true)
        if [ -n "${HTTP_CODE}" ]; then
            result 0 "代理端口 ${HTTP_PORT} 响应中 (HTTP ${HTTP_CODE})"
        else
            result 1 "代理端口 ${HTTP_PORT} 无响应"
        fi
    fi
    result 2 "HTTPS 端口 ${HTTPS_PORT} 存活检查 (无法验证，无 netcat/lsof)"
fi

# ─── Level 2: HTTP 转发 ───
echo -e "\n${YELLOW}=== Level 2: HTTP 明文转发验证 ===${NC}"

HTTP_RESP=$(curl -s -o /dev/null -w "%{http_code}" -x "${PROXY}" --connect-timeout 5 http://httpbin.org/get 2>&1) || HTTP_RESP="000"
if [ "${HTTP_RESP}" = "200" ]; then
    result 0 "HTTP GET via proxy → httpbin.org → 200"
else
    result 1 "HTTP GET via proxy → httpbin.org → ${HTTP_RESP} (expected 200)"
fi

HTTP_RESP=$(curl -s -o /dev/null -w "%{http_code}" -x "${PROXY}" --connect-timeout 5 http://example.com 2>&1) || HTTP_RESP="000"
if [ "${HTTP_RESP}" = "200" ]; then
    result 0 "HTTP GET via proxy → example.com → 200"
else
    result 1 "HTTP GET via proxy → example.com → ${HTTP_RESP} (expected 200)"
fi

# ─── Level 3: HTTPS CONNECT 隧道（跳过代理证书验证） ───
echo -e "\n${YELLOW}=== Level 3: HTTPS CONNECT 隧道（MITM --proxy-insecure -k）===${NC}"

HTTPS_RESP=$(curl -s -o /dev/null -w "%{http_code}" -x "${PROXY}" --connect-timeout 10 --proxy-insecure -k https://httpbin.org/get 2>&1) || HTTPS_RESP="000"
if [ "${HTTPS_RESP}" = "200" ]; then
    result 0 "HTTPS CONNECT via proxy → httpbin.org → 200"
else
    result 1 "HTTPS CONNECT via proxy → httpbin.org → ${HTTPS_RESP} (expected 200)"
fi

HTTPS_RESP=$(curl -s -o /dev/null -w "%{http_code}" -x "${PROXY}" --connect-timeout 10 --proxy-insecure -k https://example.com 2>&1) || HTTPS_RESP="000"
if [ "${HTTPS_RESP}" = "200" ]; then
    result 0 "HTTPS CONNECT via proxy → example.com → 200"
else
    result 1 "HTTPS CONNECT via proxy → example.com → ${HTTPS_RESP} (expected 200)"
fi

# ─── Level 3b: 带 CA 证书的 HTTPS CONNECT ───
echo -e "\n${YELLOW}=== Level 3b: HTTPS CONNECT（with CA cert）===${NC}"

CA_CERT=""
for candidate in \
    "${HOME}/Downloads/qianlier-ca-cert.pem" \
    "${HOME}/Downloads/qianlier-ca-cert.crt" \
    "${HOME}/Library/Application Support/qianlier/certs/ca-cert.pem" \
    "/tmp/qianlier-ca/ca-cert.pem"; do
    if [ -f "${candidate}" ]; then
        CA_CERT="${candidate}"
        break
    fi
done

# 也尝试查找最近的 qianlier CA 证书
if [ -z "${CA_CERT}" ] && command -v find &>/dev/null; then
    CA_CERT=$(find /tmp -name "qianlier*" -type d 2>/dev/null | while read -r dir; do
        if [ -f "${dir}/ca-cert.pem" ]; then
            echo "${dir}/ca-cert.pem"
            break
        fi
    done)
    [ -z "${CA_CERT}" ] && CA_CERT=$(find "${HOME}" -name "qianlier-ca-cert.pem" -maxdepth 4 2>/dev/null | head -1)
fi

if [ -n "${CA_CERT}" ] && [ -f "${CA_CERT}" ]; then
    echo "  找到 CA 证书: ${CA_CERT}"
    HTTPS_RESP=$(curl -s -o /dev/null -w "%{http_code}" -x "${PROXY}" --connect-timeout 10 --proxy-cacert "${CA_CERT}" https://httpbin.org/get 2>&1) || HTTPS_RESP="000"
    if [ "${HTTPS_RESP}" = "200" ]; then
        result 0 "HTTPS CONNECT (with CA cert) → httpbin.org → 200"
    else
        result 1 "HTTPS CONNECT (with CA cert) → httpbin.org → ${HTTPS_RESP}"
    fi
else
    result 2 "CA 证书未找到，跳过 CA 验证测试（使用系统信任库时无需额外操作）"
fi

# ─── Level 5: 端到端验证 ───
echo -e "\n${YELLOW}=== Level 5: 端到端请求详情 ===${NC}"

echo -e "  ${BLUE}--- HTTP 请求详情 (httpbin.org/get) ---${NC}"
curl -s -x "${PROXY}" --connect-timeout 5 http://httpbin.org/get | python3 -m json.tool 2>/dev/null | head -12 || \
    curl -s -x "${PROXY}" --connect-timeout 5 http://httpbin.org/get | head -12
echo

echo -e "  ${BLUE}--- HTTPS 请求详情 (httpbin.org/get) ---${NC}"
curl -s -x "${PROXY}" --connect-timeout 10 --proxy-insecure -k https://httpbin.org/get | python3 -m json.tool 2>/dev/null | head -12 || \
    curl -s -x "${PROXY}" --connect-timeout 10 --proxy-insecure -k https://httpbin.org/get | head -12
echo

# ─── 汇总 ───
echo -e "${YELLOW}┌─────────────────────────────────────────────┐${NC}"
echo -e "${YELLOW}│  测试结果汇总                              │${NC}"
echo -e "${YELLOW}├─────────────────────────────────────────────┤${NC}"
echo -e "${YELLOW}│${NC}  ${GREEN}通过: ${PASS}${NC}"
echo -e "${YELLOW}│${NC}  ${RED}失败: ${FAIL}${NC}"
echo -e "${YELLOW}│${NC}  ${BLUE}跳过: ${SKIP}${NC}"
echo -e "${YELLOW}└─────────────────────────────────────────────┘${NC}"

if [ "${FAIL}" -gt 0 ]; then
    echo -e "\n${YELLOW}排查建议:${NC}"
    echo "  1. 确认 Qianlier 应用已启动，工具栏显示代理 Running"
    echo "  2. 检查设置页面中 http_port(${HTTP_PORT})/https_port(${HTTPS_PORT}) 是否正确"
    echo "  3. 查看应用日志排查 TLS 握手错误"
    echo "  4. 检查防火墙/代理设置是否阻止了 127.0.0.1 连接"
    echo "  5. 对于 HTTPS CONNECT 失败：确认上游 TLS 修复已编译后重启应用"
    echo "  6. 尝试手动测试: curl -v -x ${PROXY} https://httpbin.org/get --proxy-insecure -k"
fi

exit "${FAIL}"
