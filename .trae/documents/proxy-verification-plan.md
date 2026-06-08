# HTTPS 代理 CLI 验证方案

## 一、当前状态分析

### 1.1 架构确认

```
浏览器 → 代理(HTTP :8080) → HTTPS_CONNECT → MITM隧道 → 上游(:443)
浏览器 → 代理(HTTPS :8443) → 直接TLS转发 → 上游(:443)
```

### 1.2 两个代理端口

| 端口 | TLS | 用途 |
|------|-----|------|
| `http_port = 8080` | 否（明文） | 标准 HTTP 代理。HTTPS 请求通过 `CONNECT` + MITM 隧道代理 |
| `https_port = 8443` | 是（TLS） | HTTPS 代理。浏览器先与代理建立 TLS，再发送明文请求 |

### 1.3 已验证的修复

- ✅ 上游 TLS 证书验证：`tunnel.rs` 已从空 `RootCertStore` 改为 `rustls-platform-verifier`
- ✅ `cert_cache` 始终在 `ProxyService::start()` 中创建，CONNECT 隧道理论上可用

### 1.4 可能的失败点

| 失败点 | 症状 | 排查方法 |
|--------|------|---------|
| 上游 TLS 验证失败（已修复） | `UnknownIssuer` | 检查日志中 `Upstream TLS handshake failed` |
| CA 证书未安装 | 浏览器拒绝代理证书 | https 端口 curl 需 `--proxy-insecure` |
| 代理未启动 | 连接拒绝 | `curl --proxy http://127.0.0.1:8080 http://example.com` |
| `ssl_proxying_enabled = false`（仅 UI 标志，不影响运行时） | 对代理行为无影响 | — |

---

## 二、CLI 测试脚本设计

### 2.1 测试层级

```
Level 1: 代理存活检查 — curl 连接代理端口
Level 2: HTTP 转发 — curl 通过代理访问 HTTP 站点
Level 3: HTTPS CONNECT 隧道（MITM） — curl 通过代理访问 HTTPS 站点
Level 4: HTTPS 直接端口 — curl 通过 https_port 访问
Level 5: 端到端验证 — 完整请求-响应-记录流程
```

### 2.2 新增文件

**`scripts/verify_proxy.sh`** — 自动化测试脚本

```
位置：scripts/verify_proxy.sh
功能：
- Level 1: 代理存活 (TCP 连接检查)
- Level 2: HTTP 转发 (curl -x http://127.0.0.1:8080 http://httpbin.org/get)
- Level 3: HTTPS CONNECT (curl -x http://127.0.0.1:8080 https://httpbin.org/get -k)
- Level 4: HTTPS 端口暂不测试 (需要浏览器级 TLS 协商)
- Level 5: 全链路输出格式化的请求/响应详情
```

### 2.3 脚本内容

```bash
#!/usr/bin/env bash
# verify_proxy.sh — Qianlier 代理功能验证脚本
# 用法: ./scripts/verify_proxy.sh [HTTP_PORT] [HTTPS_PORT]
# 默认: HTTP=8080, HTTPS=8443

set -euo pipefail

HTTP_PORT="${1:-8080}"
HTTPS_PORT="${2:-8443}"
PROXY="http://127.0.0.1:${HTTP_PORT}"
PASS=0
FAIL=0
RED='\033[31m'
GREEN='\033[32m'
YELLOW='\033[33m'
NC='\033[0m'

result() {
    if [ "$1" -eq 0 ]; then
        echo -e "  ${GREEN}PASS${NC} $2"
        PASS=$((PASS + 1))
    else
        echo -e "  ${RED}FAIL${NC} $2"
        FAIL=$((FAIL + 1))
    fi
}

# ─── Level 1: 代理存活 ───
echo -e "\n${YELLOW}=== Level 1: 代理存活检查 ===${NC}"

echo "  检查 TCP 连接 ${PROXY}..."
timeout 3 bash -c "echo >/dev/tcp/127.0.0.1/${HTTP_PORT}" 2>/dev/null
result $? "HTTP 端口 ${HTTP_PORT} 可达"

timeout 3 bash -c "echo >/dev/tcp/127.0.0.1/${HTTPS_PORT}" 2>/dev/null
result $? "HTTPS 端口 ${HTTPS_PORT} 可达"

# ─── Level 2: HTTP 转发 ───
echo -e "\n${YELLOW}=== Level 2: HTTP 转发验证 ===${NC}"

HTTP_RESP=$(curl -s -o /dev/null -w "%{http_code}" -x "${PROXY}" --connect-timeout 5 http://httpbin.org/get 2>&1)
if [ "${HTTP_RESP}" = "200" ]; then
    result 0 "HTTP GET via proxy → httpbin.org → 200"
else
    result 1 "HTTP GET via proxy → httpbin.org → ${HTTP_RESP} (expected 200)"
fi

HTTP_RESP=$(curl -s -o /dev/null -w "%{http_code}" -x "${PROXY}" --connect-timeout 5 http://example.com 2>&1)
if [ "${HTTP_RESP}" = "200" ]; then
    result 0 "HTTP GET via proxy → example.com → 200"
else
    result 1 "HTTP GET via proxy → example.com → ${HTTP_RESP} (expected 200)"
fi

# ─── Level 3: HTTPS CONNECT 隧道（MITM） ───
echo -e "\n${YELLOW}=== Level 3: HTTPS CONNECT 隧道（MITM 验证）===${NC}"

# 使用 -k 跳过代理证书验证（因为代理使用的是自签名 CA，未经系统信任）
HTTPS_RESP=$(curl -s -o /dev/null -w "%{http_code}" -x "${PROXY}" --connect-timeout 10 --proxy-insecure https://httpbin.org/get 2>&1)
if [ "${HTTPS_RESP}" = "200" ]; then
    result 0 "HTTPS CONNECT via proxy → httpbin.org → 200"
else
    result 1 "HTTPS CONNECT via proxy → httpbin.org → ${HTTPS_RESP} (expected 200)"
fi

HTTPS_RESP=$(curl -s -o /dev/null -w "%{http_code}" -x "${PROXY}" --connect-timeout 10 --proxy-insecure https://example.com 2>&1)
if [ "${HTTPS_RESP}" = "200" ]; then
    result 0 "HTTPS CONNECT via proxy → example.com → 200"
else
    result 1 "HTTPS CONNECT via proxy → example.com → ${HTTPS_RESP} (expected 200)"
fi

# ─── Level 3b: 带 CA 证书的 HTTPS CONNECT ───
echo -e "\n${YELLOW}=== Level 3b: HTTPS CONNECT (with CA cert) ===${NC}"

# 查找生成的 CA 证书（默认位于 ~/Downloads/qianlier-ca-cert.pem 或代理的 certs 目录）
CA_CERT=""
for candidate in \
    "$HOME/Downloads/qianlier-ca-cert.pem" \
    "$HOME/Downloads/qianlier-ca-cert.crt" \
    "$(ls -t /tmp/qianlier*/ca-cert.pem 2>/dev/null | head -1)"; do
    if [ -f "${candidate}" ]; then
        CA_CERT="${candidate}"
        break
    fi
done

if [ -n "${CA_CERT}" ]; then
    echo "  找到 CA 证书: ${CA_CERT}"
    HTTPS_RESP=$(curl -s -o /dev/null -w "%{http_code}" -x "${PROXY}" --connect-timeout 10 --proxy-cacert "${CA_CERT}" https://httpbin.org/get 2>&1)
    if [ "${HTTPS_RESP}" = "200" ]; then
        result 0 "HTTPS CONNECT (with CA cert) → httpbin.org → 200"
    else
        result 1 "HTTPS CONNECT (with CA cert) → httpbin.org → ${HTTPS_RESP}"
    fi
else
    echo "  ${YELLOW}SKIP${NC} CA 证书未找到（已安装到系统时无需显式指定）"
fi

# ─── Level 5: 端到端验证 ───
echo -e "\n${YELLOW}=== Level 5: 端到端请求验证 ===${NC}"

echo "  --- HTTP 请求详情 ---"
curl -s -x "${PROXY}" --connect-timeout 5 http://httpbin.org/get | head -15
echo

echo "  --- HTTPS 请求详情 ---"
curl -s -x "${PROXY}" --connect-timeout 10 --proxy-insecure https://httpbin.org/get | head -15
echo

# ─── 汇总 ───
echo -e "\n${YELLOW}=== 测试结果 ===${NC}"
echo -e "  ${GREEN}通过: ${PASS}${NC}"
echo -e "  ${RED}失败: ${FAIL}${NC}"

if [ "${FAIL}" -gt 0 ]; then
    echo -e "\n${YELLOW}排查建议:${NC}"
    echo "  1. 确认 Qianlier 应用已启动且代理正在运行"
    echo "  2. 检查设置中 http_port / https_port 是否与测试端口一致"
    echo "  3. 查看应用日志排查 TLS 握手错误"
    echo "  4. 检查防火墙是否阻止了代理端口"
    echo "  5. 对于 HTTPS CONNECT 失败：确认已安装 Qianlier 的 CA 证书到系统信任库"
fi

exit "${FAIL}"
```

### 2.4 测试场景矩阵

| 测试 | 命令 | 预期结果 | 验证点 |
|------|------|---------|--------|
| TCP 存活 | `echo >/dev/tcp/127.0.0.1/8080` | 无超时 | 代理端口监听中 |
| HTTP GET | `curl -x http://127.0.0.1:8080 http://httpbin.org/get` | 200 JSON | HTTP 转发正常 |
| HTTPS CONNECT（无验证） | `curl -x http://127.0.0.1:8080 --proxy-insecure https://httpbin.org/get` | 200 JSON | CONNECT 隧道 + MITM 证书生成 |
| HTTPS CONNECT（CA 验证） | `curl -x http://127.0.0.1:8080 --proxy-cacert ca.pem https://httpbin.org/get` | 200 JSON | CA 证书正确签发 |
| 端到端 | 上述各请求的响应体查看 | 完整 JSON | 数据未截断/损坏 |

### 2.5 手动单步测试命令（无需脚本）

```bash
# 1. 检查代理是否监听
lsof -iTCP:8080 -sTCP:LISTEN
lsof -iTCP:8443 -sTCP:LISTEN

# 2. HTTP 直连测试
curl -v -x http://127.0.0.1:8080 http://httpbin.org/get

# 3. HTTPS CONNECT 隧道测试（跳过代理证书验证）
curl -v -x http://127.0.0.1:8080 --proxy-insecure https://httpbin.org/get

# 4. HTTPS CONNECT 隧道测试（使用代理 CA 证书）
# 先找到证书位置
ls ~/Downloads/qianlier-ca-cert.pem
# 然后
curl -v -x http://127.0.0.1:8080 --proxy-cacert ~/Downloads/qianlier-ca-cert.pem https://httpbin.org/get

# 5. 查看代理返回的证书信息
openssl s_client -proxy 127.0.0.1:8080 -connect httpbin.org:443 -servername httpbin.org 2>&1 | head -30

# 6. 高并发压力测试
for i in $(seq 1 50); do
  curl -s -o /dev/null -w "%{http_code}\n" -x http://127.0.0.1:8080 http://httpbin.org/get &
done
wait
```

---

## 三、实施计划

### Step 1: 创建测试脚本

**文件**：`scripts/verify_proxy.sh`

- 创建上述 Level 1-5 的自动化脚本
- 赋予执行权限 `chmod +x scripts/verify_proxy.sh`
- 支持可配置的 HTTP_PORT 和 HTTPS_PORT 参数

### Step 2: 验证脚本可运行

- 启动 Qianlier 应用并开启代理
- 运行 `./scripts/verify_proxy.sh`
- 观察各层级测试结果
- 根据失败日志定位问题

### Step 3: 定位并修复 HTTPS 失败原因

根据测试结果排查：
- Level 2 失败 → 代理基本转发有问题
- Level 3 失败（`--proxy-insecure` 仍失败）→ CONNECT 隧道/上游 TLS 问题
- Level 3 成功但 Level 3b 失败 → CA 证书签名问题
- Level 1 失败 → 代理未启动或端口错误

### Step 4: 文档化验证流程

- 在 `scripts/verify_proxy.sh` 头部注释说明使用方式
- 记录 CA 证书安装步骤（供用户手动安装）

---

## 四、验证步骤（给执行者的 checklist）

- [ ] Qianlier 应用启动，代理状态为 Running
- [ ] `lsof -iTCP:8080 -sTCP:LISTEN` 确认 8080 端口监听中
- [ ] `lsof -iTCP:8443 -sTCP:LISTEN` 确认 8443 端口监听中
- [ ] `./scripts/verify_proxy.sh` 运行，Level 1-2 全部 PASS
- [ ] `./scripts/verify_proxy.sh` 运行，Level 3 全部 PASS（HTTPS CONNECT 隧道正常）
- [ ] CA 证书 `~/Downloads/qianlier-ca-cert.pem` 存在且有效
- [ ] Level 3b PASS（CA 证书验证通过）
- [ ] Level 5 端到端响应完整且正确
