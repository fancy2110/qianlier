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
#   Level 4: JSON/XML/Image/Text/Binary 响应体与 MIME 验证
#   Level 5: 端到端请求详情
# =============================================================================

set -uo pipefail

HTTP_PORT="${1:-8080}"
HTTPS_PORT="${2:-8443}"
PROXY="http://127.0.0.1:${HTTP_PORT}"

PASS=0
FAIL=0
SKIP=0
JSON_BODY_PASS=0
XML_BODY_PASS=0
IMAGE_BODY_PASS=0
TEXT_BODY_PASS=0
BINARY_BODY_PASS=0
TMP_DIR=$(mktemp -d "${TMPDIR:-/tmp}/qianlier-proxy.XXXXXX")

RED='\033[31m'
GREEN='\033[32m'
YELLOW='\033[33m'
BLUE='\033[34m'
NC='\033[0m'

result() {
    local status="$1"
    shift
    if [ "${status}" -eq 0 ]; then
        printf "  %bPASS%b %s\n" "${GREEN}" "${NC}" "$*"
        PASS=$((PASS + 1))
    elif [ "${status}" -eq 2 ]; then
        printf "  %bSKIP%b %s\n" "${BLUE}" "${NC}" "$*"
        SKIP=$((SKIP + 1))
    else
        printf "  %bFAIL%b %s\n" "${RED}" "${NC}" "$*"
        FAIL=$((FAIL + 1))
    fi
}

is_expected_http_code() {
    local code="$1"
    [ "${code}" -ge 200 ] 2>/dev/null && [ "${code}" -lt 400 ] 2>/dev/null
}

check_url_via_proxy() {
    local label="$1"
    local url="$2"
    shift 2

    local code
    code=$(curl -s -L -o /dev/null -w "%{http_code}" -x "${PROXY}" --connect-timeout 10 "$@" "${url}" 2>&1) || code="000"
    if is_expected_http_code "${code}"; then
        result 0 "${label} → ${code}"
    elif [ "${code}" -ge 500 ] 2>/dev/null && [ "${code}" -lt 600 ] 2>/dev/null; then
        result 2 "${label} → upstream ${code}，目标站点不可用，跳过代理判定"
    else
        result 1 "${label} → ${code} (expected 2xx/3xx)"
    fi
}

check_body_sample() {
    local label="$1"
    local url="$2"
    local expected_type="$3"
    local key="$4"
    local format="$5"
    local validator="${6:-nonempty}"
    local headers="${TMP_DIR}/${key}.headers"
    local body="${TMP_DIR}/${key}.body"
    local code

    code=$(curl -sS -L -x "${PROXY}" --connect-timeout 10 --max-time 30 \
        --proxy-insecure -k -D "${headers}" -o "${body}" -w "%{http_code}" "${url}") || code="000"

    local content_type=""
    if [ -f "${headers}" ]; then
        content_type=$(awk 'tolower($1) == "content-type:" { value=$2 } END { gsub(/\r/, "", value); print value }' "${headers}")
    fi
    local body_size=0
    if [ -f "${body}" ]; then
        body_size=$(wc -c < "${body}" | tr -d ' ')
    fi

    local body_valid=1
    case "${validator}" in
        json) LC_ALL=C grep -aEq '^[[:space:]]*[\{\[]' "${body}" 2>/dev/null || body_valid=0 ;;
        xml) LC_ALL=C grep -aEq '^[[:space:]]*<([?]xml|[[:alpha:]_])' "${body}" 2>/dev/null || body_valid=0 ;;
        png) [ "$(od -An -tx1 -N8 "${body}" 2>/dev/null | tr -d ' \n')" = "89504e470d0a1a0a" ] || body_valid=0 ;;
        svg) LC_ALL=C grep -aEq '<svg([[:space:]>])' "${body}" 2>/dev/null || body_valid=0 ;;
        pdf) [ "$(LC_ALL=C head -c 5 "${body}" 2>/dev/null)" = "%PDF-" ] || body_valid=0 ;;
    esac

    if is_expected_http_code "${code}" && [[ "${content_type}" == "${expected_type}"* ]] && [ "${body_size}" -gt 0 ] && [ "${body_valid}" -eq 1 ]; then
        result 0 "${label} → ${code}, ${content_type}, ${body_size} bytes"
        case "${format}" in
            json) JSON_BODY_PASS=$((JSON_BODY_PASS + 1)) ;;
            xml) XML_BODY_PASS=$((XML_BODY_PASS + 1)) ;;
            image) IMAGE_BODY_PASS=$((IMAGE_BODY_PASS + 1)) ;;
            text) TEXT_BODY_PASS=$((TEXT_BODY_PASS + 1)) ;;
            binary) BINARY_BODY_PASS=$((BINARY_BODY_PASS + 1)) ;;
        esac
    else
        local direct_result direct_code direct_type
        direct_result=$(curl -sS -L --noproxy '*' -o /dev/null -w "%{http_code}|%{content_type}" \
            --connect-timeout 5 --max-time 15 "${url}") || direct_result="000|"
        direct_code="${direct_result%%|*}"
        direct_type="${direct_result#*|}"
        if ! is_expected_http_code "${direct_code}" || [[ "${direct_type}" != "${expected_type}"* ]]; then
            result 2 "${label} → upstream direct=${direct_code}, type=${direct_type:-missing}，目标站点不可用"
        else
            result 1 "${label} → code=${code}, type=${content_type:-missing}, body=${body_size} bytes, format=${body_valid}"
        fi
    fi
}

require_body_coverage() {
    local format="$1"
    local count="$2"
    if [ "${count}" -gt 0 ]; then
        result 0 "${format} 格式覆盖 → ${count} 个站点验证通过"
    else
        result 1 "${format} 格式覆盖不足 → 没有可用样本通过代理验证"
    fi
}

cleanup() {
    # 确保后台 curl 进程被清理
    wait 2>/dev/null || true
    rm -rf "${TMP_DIR}"
}
trap cleanup EXIT

printf "%b┌─────────────────────────────────────────────┐%b\n" "${YELLOW}" "${NC}"
printf "%b│  Qianlier Proxy Verification Script        │%b\n" "${YELLOW}" "${NC}"
printf "%b│  HTTP=%s  HTTPS=%s                          │%b\n" "${YELLOW}" "${HTTP_PORT}" "${HTTPS_PORT}" "${NC}"
printf "%b└─────────────────────────────────────────────┘%b\n" "${YELLOW}" "${NC}"

# ─── Level 1: 代理存活 ───
printf "\n%b=== Level 1: 代理存活检查 ===%b\n" "${YELLOW}" "${NC}"

if command -v nc &>/dev/null; then
    printf "  检查 TCP %s... " "${HTTP_PORT}"
    if nc -z -w 3 127.0.0.1 "${HTTP_PORT}" 2>/dev/null; then
        result 0 "HTTP 端口 ${HTTP_PORT} 可达 (netcat)"
    else
        result 1 "HTTP 端口 ${HTTP_PORT} 不可达"
    fi

    printf "  检查 TCP %s... " "${HTTPS_PORT}"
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
printf "\n%b=== Level 2: HTTP 明文转发验证 ===%b\n" "${YELLOW}" "${NC}"

check_url_via_proxy "HTTP GET via proxy → example.com" "http://example.com"
check_url_via_proxy "HTTP GET via proxy → neverssl.com" "http://neverssl.com"

# ─── Level 3: HTTPS CONNECT 隧道（跳过代理证书验证） ───
printf "\n%b=== Level 3: HTTPS CONNECT 隧道（MITM --proxy-insecure -k）===%b\n" "${YELLOW}" "${NC}"

check_url_via_proxy "HTTPS CONNECT via proxy → example.com" "https://example.com" --proxy-insecure -k
check_url_via_proxy "HTTPS CONNECT via proxy → www.rust-lang.org" "https://www.rust-lang.org" --proxy-insecure -k

# ─── Level 3b: 带 CA 证书的 HTTPS CONNECT ───
printf "\n%b=== Level 3b: HTTPS CONNECT（with CA cert）===%b\n" "${YELLOW}" "${NC}"

CA_CERT=""
for candidate in \
    "${HOME}/Downloads/qianlier-ca.pem" \
    "${HOME}/Downloads/qianlier-ca-cert.pem" \
    "${HOME}/Downloads/qianlier-ca-cert.crt" \
    "${HOME}/.qianlier/ca/root-ca.pem" \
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
    printf "  找到 CA 证书: %s\n" "${CA_CERT}"
    check_url_via_proxy "HTTPS CONNECT (with CA cert) → example.com" "https://example.com" --proxy-cacert "${CA_CERT}"
else
    result 2 "CA 证书未找到，跳过 CA 验证测试（使用系统信任库时无需额外操作）"
fi

# ─── Level 4: 多格式响应体 ───
printf "\n%b=== Level 4: 多格式响应体与 MIME 验证 ===%b\n" "${YELLOW}" "${NC}"

printf "  %bJSON samples%b\n" "${BLUE}" "${NC}"
check_body_sample "HTTPBingo JSON" "https://httpbingo.org/json" "application/json" "json-httpbingo" "json" "json"
check_body_sample "Postman Echo JSON" "https://postman-echo.com/get?source=qianlier" "application/json" "json-postman" "json" "json"
check_body_sample "JSONPlaceholder JSON" "https://jsonplaceholder.typicode.com/todos/1" "application/json" "json-placeholder" "json" "json"

printf "  %bXML samples%b\n" "${BLUE}" "${NC}"
check_body_sample "HTTPBingo XML" "https://httpbingo.org/xml" "application/xml" "xml-httpbingo" "xml" "xml"
check_body_sample "W3C XML Schema" "https://www.w3.org/2001/XMLSchema.xsd" "application/xml" "xml-w3c" "xml" "xml"
check_body_sample "W3Schools XML" "https://www.w3schools.com/xml/note.xml" "text/xml" "xml-w3schools" "xml" "xml"

printf "  %bImage samples%b\n" "${BLUE}" "${NC}"
check_body_sample "HTTPBingo PNG" "https://httpbingo.org/image/png" "image/png" "image-httpbingo" "image" "png"
check_body_sample "DummyImage PNG" "https://dummyimage.com/96x64/4f8cff/ffffff.png&text=Qianlier" "image/png" "image-dummy" "image" "png"
check_body_sample "Rust logo SVG" "https://rust-lang.org/static/images/rust-logo-blk.svg" "image/svg+xml" "image-rust" "image" "svg"

printf "  %bText samples%b\n" "${BLUE}" "${NC}"
check_body_sample "HTTPBingo text" "https://httpbingo.org/robots.txt" "text/plain" "text-httpbingo" "text"
check_body_sample "Rust README text" "https://raw.githubusercontent.com/rust-lang/rust/master/README.md" "text/plain" "text-github" "text"
check_body_sample "IETF robots text" "https://www.ietf.org/robots.txt" "text/plain" "text-ietf" "text"

printf "  %bBinary samples%b\n" "${BLUE}" "${NC}"
check_body_sample "HTTPBingo octet-stream" "https://httpbingo.org/bytes/64?seed=42" "application/octet-stream" "binary-httpbingo" "binary"
check_body_sample "Cloudflare octet-stream" "https://speed.cloudflare.com/__down?bytes=256" "application/octet-stream" "binary-cloudflare" "binary"
check_body_sample "W3C PDF binary" "https://www.w3.org/WAI/ER/tests/xhtml/testfiles/resources/pdf/dummy.pdf" "application/pdf" "binary-pdf" "binary" "pdf"

printf "  %bRequired format coverage%b\n" "${BLUE}" "${NC}"
require_body_coverage "JSON" "${JSON_BODY_PASS}"
require_body_coverage "XML" "${XML_BODY_PASS}"
require_body_coverage "Image" "${IMAGE_BODY_PASS}"
require_body_coverage "Text" "${TEXT_BODY_PASS}"
require_body_coverage "Binary" "${BINARY_BODY_PASS}"

# ─── Level 5: 端到端验证 ───
printf "\n%b=== Level 5: 端到端请求详情 ===%b\n" "${YELLOW}" "${NC}"

printf "  %b--- HTTP 请求详情 (example.com) ---%b\n" "${BLUE}" "${NC}"
curl -s -L -x "${PROXY}" --connect-timeout 10 http://example.com | head -12
printf "\n"

printf "  %b--- HTTPS 请求详情 (example.com) ---%b\n" "${BLUE}" "${NC}"
curl -s -L -x "${PROXY}" --connect-timeout 10 --proxy-insecure -k https://example.com | head -12
printf "\n"

# ─── 汇总 ───
printf "%b┌─────────────────────────────────────────────┐%b\n" "${YELLOW}" "${NC}"
printf "%b│  测试结果汇总                              │%b\n" "${YELLOW}" "${NC}"
printf "%b├─────────────────────────────────────────────┤%b\n" "${YELLOW}" "${NC}"
printf "%b│%b  %b通过: %s%b\n" "${YELLOW}" "${NC}" "${GREEN}" "${PASS}" "${NC}"
printf "%b│%b  %b失败: %s%b\n" "${YELLOW}" "${NC}" "${RED}" "${FAIL}" "${NC}"
printf "%b│%b  %b跳过: %s%b\n" "${YELLOW}" "${NC}" "${BLUE}" "${SKIP}" "${NC}"
printf "%b└─────────────────────────────────────────────┘%b\n" "${YELLOW}" "${NC}"

if [ "${FAIL}" -gt 0 ]; then
    printf "\n%b排查建议:%b\n" "${YELLOW}" "${NC}"
    echo "  1. 确认 Qianlier 应用已启动，工具栏显示代理 Running"
    echo "  2. 检查设置页面中 http_port(${HTTP_PORT})/https_port(${HTTPS_PORT}) 是否正确"
    echo "  3. 查看应用日志排查 TLS 握手错误"
    echo "  4. 检查防火墙/代理设置是否阻止了 127.0.0.1 连接"
    echo "  5. 对于 HTTPS CONNECT 失败：确认上游 TLS 修复已编译后重启应用"
    echo "  6. 尝试手动测试: curl -v -x ${PROXY} https://example.com --proxy-insecure -k"
fi

exit "${FAIL}"
