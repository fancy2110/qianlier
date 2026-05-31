# Qianlier 产品需求文档 (PRD) — 下一阶段功能规划

> 版本: v1.0 | 日期: 2026-05-31 | 作者: AI + Human Review
>
> 基于当前 codebase 深度审计 + Charles/Proxyman/mitmproxy 竞品分析

---

## 1. 当前能力基线

Qianlier 已具备的核心能力 (vs Charles/Proxyman):

| 能力 | Qianlier | Charles | Proxyman |
|------|----------|---------|----------|
| HTTP/1.1 MITM 代理 | ✅ | ✅ | ✅ |
| HTTPS 解密 (CA 证书) | ✅ | ✅ | ✅ |
| 请求/响应查看 | ✅ | ✅ | ✅ |
| JSON/HTML/Hex 多视图 | ✅ | ❌ | ✅ |
| HAR 导入导出 | ✅ | ✅ | ✅ |
| 敏感数据脱敏 | ✅ | 部分 | ✅ |
| DNS 欺骗 | ✅ | ✅ | ❌ |
| 反向代理+负载均衡 | ✅ | ✅ | ❌ |
| 断点(Breakpoint) | ✅ | ✅ | ✅ |
| 限速(Throttle) | ✅ | ✅ | ✅ |
| PCAP 抓包 | ✅ | ❌ | ❌ |
| 持久化 (摘要+body) | ✅ | ✅ | ✅ |
| HTTP/2 | ❌ | ✅ | ✅ |
| WebSocket 帧查看 | ❌ | 基础 | 丰富 |
| Map Remote | ❌ | ✅ | ✅ |
| Map Local | ❌ | ✅ | ✅ |
| GraphQL 内省 | ❌ | ❌ | ✅ |
| Diff 比较 | ❌ | ❌ | ✅ |
| 插件/脚本系统 | ❌ | ❌ | ✅ (JS) |

---

## 2. 功能差距分析

### P0 — 核心协议支持

#### 2.1 HTTP/2 代理支持 (CRITICAL)

**为何是 P0**: HTTP/2 占全球 Web 流量 35%+ (Cloudflare Radar 2025),
无法解密 HTTP/2 意味着大量 HTTPS 流量对 Qianlier 不可见。

**技术路线**: 
Qianlier 已具备所有基础设施:
- `hyper 1.x` (http2 feature 未开启)
- `hyper-rustls` (ALPN h2 协商能力)
- `rustls` (TLS 1.2/1.3)

**改动清单**:

1. **Cargo.toml** — 开启 `http2` features:
   ```
   hyper = { features = ["http1", "http2", "server", "client"] }
   hyper-util = { features = ["http1", "http2", "server"] }
   hyper-rustls = { features = ["http1", "http2", "tls12"] }
   ```

2. **Server 端** — 替换手动 `http1` 连接处理为 `auto::Builder`:
   ```rust
   use hyper_util::server::conn::auto::Builder;
   let builder = Builder::new(TokioExecutor::new());
   let conn = builder.serve_connection_with_upgrades(tls_stream, service);
   ```

3. **Client 端** — 上游连接启用 HTTP/2:
   ```rust
   HttpsConnectorBuilder::new()
       .enable_all_versions()  // 自动协商 HTTP/1.1 和 HTTP/2
       .build()
   ```

4. **TLS Acceptor** — ALPN 声明 h2:
   ```rust
   server_config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
   ```

**工作量**: 约 3-5 天 (主要是配置改动 + 回归测试)

**风险**: HTTP/2 的伪头 (`:authority`, `:method`, `:path`, `:scheme`) 与 HTTP/1.1 的 Host 头有区别，代理转发层需确保正确转换。

---

### P1 — 高级调试功能

#### 2.2 WebSocket 帧可视化

**Why**: WebSocket 是实时应用 (聊天、协作编辑、实时数据推送) 的基础协议。Charles 仅能查看 upgrade 握手，Proxyman 提供了完整的帧级查看能力。

**技术路线**: Qianlier 已有 `async-tungstenite` 依赖，其底层 `tungstenite` crate 提供了 `FrameHeader::parse()` 用于帧级解析。

**实现方案** (TCP Tunnel + Frame Parser):

```
客户端 ──TCP──▶ Qianlier代理 ──TCP──▶ 目标服务器
                     │
          WebSocket Upgrade 握手检测
          (HTTP 101 Switching Protocols)
                     │
          TCP 双向隧道 + tungstenite::FrameHeader::parse()
          (非阻塞帧解析，不干扰透传)
                     │
          Frame 缓存 → UI 帧列表展示
                     │
          支持: Text帧 / Binary帧 / Ping/Pong/Close
```

**UI 组件设计**:
- **第一层**: WebSocket 连接列表 (活跃连接数、消息计数)
- **第二层**: 帧时间线 (↑绿色发送 | ↓白色接收 | 序号 | OpCode图标 | 内容预览 | 长度 | 时间戳)
- **第三层**: 帧详情面板 (JSON Tree | HEX Dump | Raw Text | Frame Header Info)
- **筛选器**: All / Sent / Received / 按 OpCode 类型

**工作量**: 约 10-15 天

---

#### 2.3 Map Remote (远程映射)

**Why**: 前端开发中最常见的需求——将生产环境 API 调用透明重定向到开发环境，无需改代码重新打包。

**技术路线**: 在 Qianlier 的 Rewrite 模块之上，新增 URL 重定向逻辑。

**需求规格**:

```
Map From:                          Map To:
  Protocol: [http|https]             Protocol: [http|https]
  Host:     [api.example.com]        Host:     [localhost]
  Port:     [443]                    Port:     [3000]
  Path:     [/v2/*]                  Path:     [/api/*]
  Query:    [可选]                   Query:    [可选]

选项: [✓] Preserve Host Header
```

**与 Rewrite 的关系**:
- Rewrite 修改请求/响应**内容** (正则替换文本)
- Map Remote 修改请求**路由** (URL 重定向)
- 管道顺序: Map Remote → Map Local → Rewrite

**工作量**: 约 5-7 天

---

#### 2.4 Map Local (本地映射)

**Why**: Mock 未就绪的后端 API、调试本地修改的静态资源。

**技术路线**: 在代理管道中插入"短路返回"分支。

**两种模式**:

| 模式 | 行为 |
|------|------|
| **File** | 匹配的请求返回指定本地文件 (自定义状态码+响应头+体) |
| **Directory** | 将 URL 路径映射到本地目录 (自动解析文件，不存在时回退) |

```
匹配规则 → 查找本地文件
              ├─ 文件存在 → 构造 HTTP 响应 → 返回客户端 (不发远程请求)
              └─ 文件不存在 → [可选] 回退到真实服务器
```

**工作量**: 约 7-10 天

---

### P2 — 差异化能力

#### 2.5 GraphQL 内省

**Why**: Proxyman 的差异化功能——按 Query/Mutation 名称分组展示 GraphQL 请求，方便调试。

**技术路线**: 检测请求体中的 `operationName` / `query` 字段，在 Sidebar Tree 中按操作名分组。

**工作量**: 约 5-7 天

#### 2.6 Diff 比较

**Why**: 比较两个请求/响应的差异 (类似于 git diff)，常用于调试配置变更前后的 API 行为差异。

**技术路线**: 使用 `similar` crate 实现 JSON/Text diff，在 Detail Panel 中显示 side-by-side 比较视图。

**工作量**: 约 3-5 天

---

## 3. 实施路线图

```
Phase 1 (Week 1-2) — P0 核心协议:
  ├── HTTP/2 代理支持 (3-5天)
  └── 回归测试 + 文档更新 (2天)

Phase 2 (Week 3-5) — P1 高级调试:
  ├── WebSocket 帧可视化 (10-15天)
  ├── Map Remote (5-7天)
  └── Map Local (7-10天) [可与 Map Remote 并行开发]

Phase 3 (Week 6-7) — P2 差异化:
  ├── GraphQL 内省 (5-7天)
  └── Diff 比较 (3-5天)

Phase 4 (Week 8) — 打磨:
  ├── 性能优化 (大流量场景)
  ├── UI 细节打磨
  └── 文档完善
```

---

## 4. 技术债务清理 (非功能需求)

| 项目 | 优先级 | 工作量 |
|------|--------|--------|
| body_summary UTF-8 安全截断 | ✅ 已修复 | — |
| persist() 静默丢弃 I/O 错误 | ✅ 已修复 | — |
| Replay 按钮无实际功能 | P1 | 3-5天 |
| cURL 复制失败时无错误反馈 | P2 | 0.5天 |
| full_persistence 不响应运行时配置变更 | P2 | 1天 |
| persist() 主线程全量同步 I/O | P2 | 2天 |

---

## 5. 依赖项分析

### 已具备的依赖 (可用于新功能):
- `hyper 1.x` — HTTP/2 核心
- `hyper-rustls` — HTTP/2 over TLS
- `rustls` — ALPN 协商
- `async-tungstenite` / `tungstenite` — WebSocket 帧解析
- `rcgen` — 动态证书 (MITM)
- `serde_json` — JSON 解析
- `tokio` — 异步运行时

### 可能需要新增的依赖:
- `similar` — Diff 比较 (P2)
- `graphql-parser` — GraphQL 解析 (P2, 可选)

---

## 6. 风险评估

| 风险 | 影响 | 缓解措施 |
|------|------|----------|
| HTTP/2 伪头处理不当 | 代理转发失败 | 在 Service 层添加 header 清洗逻辑 |
| WebSocket 帧分片重组 | 消息不完整 | 使用 tungstenite 内置分片重组或手动缓存 |
| Map Local 目录遍历安全 | 任意文件读取 | 限制映射路径白名单 |
| 性能退化 (帧解析开销) | 高并发下延迟增加 | 帧解析在后台任务中执行，不阻塞透传 |
