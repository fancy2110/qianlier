# 产品交付路线图

> **目标**：将 Qianlier 打造为对标 Charles Proxy 的专业级桌面代理调试工具。
> **更新规则**：每完成一个 Phase 或关键里程碑后更新状态。
> **上次更新**：2026-04-16

---

## 📊 总览仪表盘

| 阶段          | 目标                | 状态     | 预计工作量 |
| ----------- | ----------------- | ------ | ----- |
| **Phase 0** | 代码健康与 CI 基础设施     | 🟡 进行中 | ~3天   |
| **Phase 1** | 核心功能完善（已完成大部分）    | 🟡 进行中 | ~10天  |
| **Phase 2** | Charles 核心功能对齐    | ⬜ 待开始  | ~25天  |
| **Phase 3** | UI/UX 精细化与设计规范    | ⬜ 待开始  | ~15天  |
| **Phase 4** | 质量保障              | ⬜ 待开始  | ~7天   |
| **Phase 5** | 性能与安全加固           | ⬜ 待开始  | ~5天   |
| **Phase 6** | 产品化与发布            | ⬜ 待开始  | ~5天   |

---

## 🔍 Charles Proxy 功能差距分析

> 以下是 Qianlier 与 Charles Proxy 的主要功能对比。标注 ✅ 的为已实现，⚠️ 为部分实现，❌ 为完全缺失。

### 核心代理能力

| 功能                       | 状态 | 备注                                          |
| ------------------------ | -- | ------------------------------------------- |
| HTTP/1.1 正向代理            | ✅  | `HttpMessageHandler` + `Forwarder`          |
| HTTP/2 正向代理              | ✅  | `ProxyProtocol::Http2`                      |
| HTTP/3 (QUIC)            | ✅  | feature-gated `h3_server.rs`                |
| HTTPS 代理                 | ✅  | TLS listener via `tokio_rustls`             |
| 反向代理 + 负载均衡 + 健康检查       | ✅  | Round Robin / Random / Sticky Cookie        |
| 静态文件服务                   | ✅  | `StaticFileServer`                          |
| URL/Host 过滤（Allow/Block） | ✅  | `ProxyFilter` glob/regex                    |
| **HTTPS MITM（动态证书生成）**   | ❌  | Charles 核心功能，缺少 CONNECT 隧道 + 动态证书铸造         |
| **SOCKS5 代理**            | ❌  | Charles 支持 SOCKS 代理模式                       |
| **透明代理**                 | ❌  | 通过 iptables/pf 实现的透明代理                      |
| **外部代理链（Proxy Chaining）** | ❌  | 代理 → 上游代理                                   |

### 流量操控能力（Charles 的核心竞争力）

| 功能                   | 状态 | 备注                              |
| -------------------- | -- | ------------------------------- |
| **Breakpoints（断点）**  | ❌  | 暂停请求/响应，允许手动编辑后放行               |
| **Rewrite Rules（重写）** | ❌  | URL / Header / Body / Status 修改规则 |
| **Map Local（本地映射）**  | ❌  | 将 URL 映射到本地文件                   |
| **Map Remote（远程映射）** | ❌  | 将 URL 映射到另一个 URL                |
| **Repeat（重放请求）**     | ❌  | 重新发送已捕获的请求                      |
| **Compose（构造请求）**    | ❌  | 手动构建并发送自定义请求                    |
| **Throttle（限速）**     | ❌  | 带宽限制 + 延迟模拟（56k/3G/LTE 等预设）    |
| **DNS Spoofing**     | ❌  | 自定义 DNS 解析                      |
| **No Caching**       | ❌  | 剥离缓存头强制服务器返回新数据                 |
| **Mirror（流量镜像）**     | ❌  | 复制流量到另一个目标                      |

### 数据展示与分析

| 功能               | 状态 | 备注                            |
| ---------------- | -- | ----------------------------- |
| 树状结构视图（按 Host 分组） | ✅  | `TreeState` 按 host → path 分组   |
| 内容类型检测与格式化        | ✅  | JSON / HTML / Hex / Image 预览   |
| Overview 概览       | ✅  | 连接状态 + 元数据网格                  |
| Header 展示         | ✅  | 请求/响应头表格                      |
| **Sequence 视图**   | ❌  | 平铺时间线视图（可排序列表）                |
| **Timing 瀑布图**    | ❌  | DNS / Connect / TLS / TTFB 可视化 |
| **Cookie 查看/编辑器** | ❌  | 解析 Set-Cookie / Cookie 头       |
| **WebSocket 帧查看** | ❌  | WebSocket 消息帧显示                |
| **SSL 证书详情**      | ❌  | 证书链 / Cipher Suite / 协议版本      |
| **Chart 统计图表**    | ❌  | 请求分布 / 时间线柱状图                 |
| **全文搜索**          | ❌  | 跨所有会话搜索 Body / Header 内容      |
| **语法高亮**          | ❌  | JSON / HTML / XML / CSS / JS   |
| **可折叠 JSON 树**    | ❌  | 交互式 JSON/XML 树状查看器            |

### 导入导出

| 功能              | 状态 | 备注                     |
| --------------- | -- | ---------------------- |
| JSON 导出/持久化     | ✅  | `TrafficRecord` 序列化     |
| SQLite 流量存储     | ✅  | `TrafficStorage` 完整实现   |
| **HAR 导出（标准格式）** | ⚠️ | 已有基础版本，缺少 headers/timing |
| **HAR 导入**      | ❌  | 导入 .har 文件回放           |
| **Session 保存/加载** | ⚠️ | 仅元数据，不含 body            |

### 精细化时序数据（Timing Breakdown）

| 指标                     | 状态 | 备注                           |
| ---------------------- | -- | ---------------------------- |
| `start_time` / `end_time` | ✅  | `TimingRecord`               |
| `total_duration_ms`    | ✅  | 计算总耗时                        |
| **DNS Lookup Time**    | ❌  | Charles 显示 DNS 解析耗时          |
| **TCP Connect Time**   | ❌  | TCP 建连耗时                     |
| **TLS Handshake Time** | ❌  | TLS 握手耗时                     |
| **Time to First Byte** | ❌  | 首字节响应时间                      |
| **Content Transfer**   | ❌  | 内容传输耗时                       |

---

## Phase 0 — 代码健康与 CI 基础设施 🏗️

> 优先级最高：为后续所有开发提供自动化质量保障。

### 0.1 代码清理

- [ ] **0.1.1** 运行 `cargo clippy --fix` + `cargo fmt` 全量修复
- [x] **0.1.2** 清理 `main.rs` 中被注释掉的死代码块
- [x] **0.1.3** 移除空文件 `app/qianlier/src/state.rs` 或填充其内容
- [x] **0.1.4** 替换 `status_bar.rs` 硬编码的 `https://www.baidu.com` 为语义化占位符
- [x] **0.1.5** 替换 `main.rs` 中硬编码的 `"session_id".to_string()` 等占位数据
- [x] **0.1.6** 清理未使用的 `use` imports

### 0.2 错误处理加固

- [x] **0.2.1** 审计所有 `.expect()` 调用，替换为 `anyhow::Context` + `?` 或 `.log_err()`
- [x] **0.2.2** 审计所有 `.unwrap()` 调用（特别是 `service/core.rs` 中的 `rx.recv().unwrap()`）
- [x] **0.2.3** 修复所有 `let _ =` 静默丢弃错误的地方

### 0.3 CI/CD Pipeline

- [ ] **0.3.1** 创建 `.github/workflows/ci.yml`
- [ ] **0.3.2** CI Pipeline 步骤：`cargo check` → `cargo clippy` → `cargo fmt --check` → `cargo test`
- [ ] **0.3.3** 配置 CI 缓存 `target/` 目录加速构建
- [ ] **0.3.4** 集成 `cargo-deny` 检查依赖许可证和安全性

---

## Phase 1 — 核心功能完善 🔧

> 已完成大部分，剩余收尾项。

### 1.1 代理功能完善 ✅

- [x] **1.1.1** 实现 pcap 抓包核心逻辑
- [x] **1.1.2** 完善 `CoreService` 的 Connect/Disconnect 流程
- [x] **1.1.3** 实现从 pcap 设备选定到流量捕获的完整链路
- [x] **1.1.4** 支持 HTTP/2 ProxyProtocol
- [x] **1.1.5** 实现代理规则：URL 过滤、Host 白名单/黑名单

### 1.2 Session 管理重构 ✅

- [x] **1.2.1** 创建 `SessionStore` Entity
- [x] **1.2.2** SessionPanel 和 TreeState 统一 observe `SessionStore`
- [x] **1.2.3** 消除双重维护
- [x] **1.2.4** Session 数据持久化

### 1.3 rpxy-lib 整合 ✅

- [x] **1.3.1 ~ 1.3.5** 完成 HTTP/3、负载均衡、缓存模块的迁移

### 1.4 反向代理功能 ✅

- [x] **1.4.1 ~ 1.4.5** 反向代理配置 UI、负载均衡、健康检查、WebServer、默认代理

### 1.5 UI/UX 基础增强 ✅

- [x] **1.5.1 ~ 1.5.8** StatusBar、PayloadTab、SessionPanel 树状视图、主题、内容查看器

### 1.6 对照设计图补齐 UI 功能（进行中）

#### 1.6.1 SessionList 增强
- [x] **1.6.1.1** Session 条目状态码颜色标识（200 绿/3xx 蓝/4xx 橙/5xx 红）
- [x] **1.6.1.2** Method 颜色标识（GET 蓝/POST 绿/DELETE 红/CONNECT 紫等）
- [x] **1.6.1.3** 条目显示 Request/Response 大小（如 "890 B / 260 B"）
- [x] **1.6.1.4** SSL/TLS 会话显示 🔒 锁图标
- [x] **1.6.1.5** CONNECT 方法特殊标识（↑ 箭头）
- [x] **1.6.1.6** Session 条目 Hover 高亮 + 选中高亮样式
- [x] **1.6.1.7** 条目间分割线
- [x] **1.6.1.8** 搜索高亮匹配文本

#### 1.6.2 标题栏增强
- [x] **1.6.2.1** ContentPanel 标题栏显示 "METHOD url → STATUS" 格式
- [x] **1.6.2.2** Connection established/failed 指示器

#### 1.6.3 OverviewTab 完善
- [x] **1.6.3.1** 添加 Failure 信息展示
- [x] **1.6.3.2** 添加 Notes 字段展示
- [x] **1.6.3.3** 添加 Remote Address（IP:Port）
- [x] **1.6.3.4** 添加 Connection 状态指示器
- [x] **1.6.3.5** Method/Status 颜色编码
- [x] **1.6.3.6** Content-Type（Req + Resp）展示

#### 1.6.4 新增 Tabs
- [x] **1.6.4.1** Summary Tab — 请求/响应头摘要（Key-Value 展示）
- [x] **1.6.4.2** Notes Tab — 用户备注占位框架
- [ ] **1.6.4.3** SSL Tab — SSL 证书详情、加密协议、Cipher Suite（未实现）
- [ ] **1.6.4.4** Chart Tab — 请求时间线柱状图（未实现）

#### 1.6.5 SessionList 底部工具栏
- [x] **1.6.5.1** Filter 搜索过滤栏（底部文本筛选 + 清除按钮）
- [x] **1.6.5.2** 导出会话为 HAR 文件（Export 按钮 → ~/qianlier_export.har）

### 1.7 对比成熟抓包工具补充需求

> 对比 Charles Proxy / Postman / Proxyman / Wireshark 分析补充需求

#### 1.7.1 Charles Proxy 对标特性
- [ ] **1.7.1.1** Breakpoints — 请求/响应断点拦截修改（Charles 核心特性）
- [ ] **1.7.1.2** Map Remote — URL 重写映射到远程服务器
- [ ] **1.7.1.3** Map Local — 将请求映射到本地文件
- [ ] **1.7.1.4** Rewrite — 正则替换请求/响应内容
- [ ] **1.7.1.5** Repeat / Advanced Repeat — 重放请求
- [ ] **1.7.1.6** Bandwidth Throttle — 模拟慢网络
- [ ] **1.7.1.7** DNS Spoofing — DNS 欺骗
- [ ] **1.7.1.8** Auto Save — 自动保存会话到文件

#### 1.7.2 Postman 对标特性
- [ ] **1.7.2.1** Collections — 请求集合管理
- [ ] **1.7.2.2** Environment Variables — 环境变量支持
- [ ] **1.7.2.3** Pre-request / Post-response Scripts — 脚本化请求处理
- [ ] **1.7.2.4** Test Assertions — 响应断言测试
- [ ] **1.7.2.5** Code Generation — 代码片段生成（curl/Python/JS等）

#### 1.7.3 Proxyman 对标特性
- [ ] **1.7.3.1** SSL Proxying 白名单 — 选择性启用 HTTPS 解密
- [ ] **1.7.3.2** GraphQL 请求解析
- [ ] **1.7.3.3** WebSocket 消息展示
- [ ] **1.7.3.4** Diff View — 请求/响应对比
- [ ] **1.7.3.5** Custom Previewer — 自定义 Body 渲染器

#### 1.7.4 Wireshark 对标特性
- [ ] **1.7.4.1** 协议层级树 — 分层协议解析展示
- [ ] **1.7.4.2** Packet Bytes — 原始数据包十六进制视图
- [ ] **1.7.4.3** Display Filters — 高级过滤表达式
- [ ] **1.7.4.4** Follow Stream — TCP/UDP 流追踪
- [ ] **1.7.4.5** Protocol Dissectors — 可扩展协议解析器

#### 1.7.5 通用增强开发特性
- [ ] **1.7.5.1** 语法高亮 — JSON/HTML/XML/JS 等代码着色
- [ ] **1.7.5.2** 内容搜索 — Body 内全文搜索
- [ ] **1.7.5.3** 多窗口/多 Tab — 同时查看多个 Session
- [ ] **1.7.5.4** System Proxy PAC — 代理自动配置脚本
- [ ] **1.7.5.5** Clipboard Export — curl 命令复制
- [ ] **1.7.5.6** 会话对比 — 两个请求/响应的 Diff 对比

---

## Phase 2 — Charles 核心功能对齐 🎯

> 本阶段聚焦实现 Charles Proxy 最核心的流量操控与分析能力，是从"流量查看器"升级为"流量调试器"的关键。

### 2.1 SSL/TLS MITM 代理（最高优先级）

> Charles 的核心卖点。实现 HTTPS 请求的解密查看与修改。

- [ ] **2.1.1** 实现 Root CA 证书自动生成 — 首次启动时生成 RSA 2048 / ECDSA P-256 根证书并持久化到 `~/.qianlier/ca/`
- [ ] **2.1.2** 实现 Root CA 证书导出 — 提供 `.pem` / `.cer` / `.p12` 格式导出，供用户安装到系统信任存储
- [ ] **2.1.3** macOS 信任引导向导 — 检测是否已信任 CA，提供一键安装到 Keychain 的引导 UI
- [ ] **2.1.4** 实现 HTTP CONNECT 隧道处理 — 拦截 CONNECT 请求，建立到客户端的 TLS 连接（而非直接隧道）
- [ ] **2.1.5** 实现动态证书铸造 — 根据 SNI/Host 实时签发服务器证书，使用 Root CA 签名
- [ ] **2.1.6** 证书缓存 — LRU 缓存已签发的证书，避免重复生成
- [ ] **2.1.7** SSL Proxying 域名配置 — UI 上添加 SSL Proxying Settings（域名白名单列表），只解密指定域名
- [ ] **2.1.8** TLS 版本/Cipher Suite 记录 — 在 `MetadataRecord` 中填充真实的 TLS 握手参数
- [ ] **2.1.9** SSL Tab 数据源 — 将证书链、协议版本、Cipher Suite 数据传递到 UI 层

### 2.2 Breakpoints（断点调试）

> 暂停请求/响应流，允许开发者在发送前手动检查和修改。

- [ ] **2.2.1** 设计断点拦截管道 — 在 `HttpMessageHandler` 的请求/响应处理流中插入中间件 hook
- [ ] **2.2.2** 断点规则模型 — `BreakpointRule { url_pattern, method, phase: Request|Response|Both, enabled }`
- [ ] **2.2.3** 断点规则匹配引擎 — 请求 URL/Method 与规则列表匹配
- [ ] **2.2.4** 断点暂停机制 — 匹配时使用 `tokio::sync::oneshot` 暂停代理管道，等待用户操作
- [ ] **2.2.5** 断点编辑 UI — 弹出编辑窗口显示请求/响应内容（URL、Headers、Body），提供「Execute / Abort / Edit & Execute」操作
- [ ] **2.2.6** 断点规则管理 UI — 断点列表面板（新增/编辑/删除/启用/禁用），支持 glob 和 regex 模式
- [ ] **2.2.7** 工具栏断点总开关 — TitleBar 添加 Breakpoints 启用/禁用切换按钮
- [ ] **2.2.8** 断点命中指示 — Session 列表中标记被断点暂停的请求（⏸ 图标 + 颜色高亮）

### 2.3 Rewrite Rules（重写规则）

> 自动修改经过代理的请求/响应。

- [ ] **2.3.1** 重写规则模型 — `RewriteRule { name, enabled, match_url, match_method, actions: Vec<RewriteAction> }`
- [ ] **2.3.2** 重写动作类型 — 枚举 `RewriteAction`:
  - `ModifyHeader { phase, name, value, operation: Add|Modify|Remove }`
  - `ModifyUrl { match_regex, replace_with }`
  - `ModifyBody { phase, match_regex, replace_with }`
  - `ModifyStatus { new_status }`
  - `ModifyQueryParam { name, value, operation }`
- [ ] **2.3.3** 重写引擎 — 在 handler 管道中，断点之后、转发之前（request phase）和收到响应之后（response phase）应用规则
- [ ] **2.3.4** 重写规则管理 UI — 规则列表 + 规则编辑表单（匹配条件 + 动作列表）
- [ ] **2.3.5** 重写规则持久化 — 保存到 `~/.qianlier/rewrite_rules.json`
- [ ] **2.3.6** 被重写的请求标记 — Session 列表中标记被重写过的请求（✏️ 图标）

### 2.4 Map Local / Map Remote（本地映射 / 远程映射）

> 将请求重定向到本地文件或另一个 URL。

- [ ] **2.4.1** Map Local 规则模型 — `MapLocalRule { url_pattern, local_path, enabled, preserve_headers }`
- [ ] **2.4.2** Map Local 引擎 — 匹配请求 URL 时，从本地文件系统读取内容作为响应体，自动推断 Content-Type
- [ ] **2.4.3** Map Remote 规则模型 — `MapRemoteRule { from_url, to_url, enabled, preserve_host_header }`
- [ ] **2.4.4** Map Remote 引擎 — 匹配请求 URL 时，将请求转发到目标 URL
- [ ] **2.4.5** Map Local 管理 UI — 规则列表 + 添加/编辑/删除，支持文件选择器选取本地文件
- [ ] **2.4.6** Map Remote 管理 UI — 规则列表 + 添加/编辑/删除
- [ ] **2.4.7** 映射规则持久化 — 保存到配置文件
- [ ] **2.4.8** 右键快捷操作 — Session 右键 → "Map Local" / "Map Remote" 自动填充当前 URL

### 2.5 Repeat & Compose（重放 & 构造请求）

> 重新发送已捕获的请求，或手动构建自定义请求。

- [ ] **2.5.1** Repeat 请求 — 选中一个 Session 后，克隆其 `RequestRecord` 并通过 `Forwarder` 重新发送
- [ ] **2.5.2** Advanced Repeat — 支持设置迭代次数、间隔时间、并发数
- [ ] **2.5.3** Compose 请求 UI — 独立的请求构建窗口：Method / URL / Headers / Body 编辑器 + 发送按钮
- [ ] **2.5.4** Compose 请求执行 — 构建 `hyper::Request` 并通过 `Forwarder` 发送，结果显示在 Session 列表中
- [ ] **2.5.5** 右键快捷操作 — Session 右键 → "Repeat" / "Edit & Resend" / "Copy as cURL"

### 2.6 Bandwidth Throttling（带宽限速）

> 模拟弱网环境。

- [ ] **2.6.1** 限速引擎 — 使用 token bucket 算法实现字节级速率限制（读/写分别限速）
- [ ] **2.6.2** 延迟注入 — 在连接建立和首字节之间插入可配置的延迟
- [ ] **2.6.3** 预设 Profiles — 56k Modem / ISDN 128k / 3G / 4G LTE / WiFi（参考 Charles 预设值）
- [ ] **2.6.4** 自定义 Profile — 用户自定义上行/下行带宽、延迟、丢包率
- [ ] **2.6.5** Per-host 限速 — 支持针对特定域名启用限速
- [ ] **2.6.6** 限速管理 UI — 限速设置面板 + TitleBar 总开关
- [ ] **2.6.7** 限速状态指示 — StatusBar 显示 "Throttling" 标识

### 2.7 DNS Spoofing

> 将域名解析到自定义 IP 地址。

- [ ] **2.7.1** DNS 规则模型 — `DnsSpoofRule { hostname, target_address, enabled }`
- [ ] **2.7.2** DNS 解析 hook — 在 `Forwarder` 建立连接前，检查 DNS 规则并替换目标地址
- [ ] **2.7.3** DNS Spoofing 管理 UI — 域名 → IP 映射表 + 启用/禁用开关
- [ ] **2.7.4** DNS Spoofing 持久化

### 2.8 精细化 Timing 采集

> 补全 Charles 级别的时序数据。

- [ ] **2.8.1** 扩展 `TimingRecord` 结构 — 新增 `dns_start`, `dns_end`, `connect_start`, `connect_end`, `tls_start`, `tls_end`, `first_byte_time` 字段
- [ ] **2.8.2** DNS 耗时打点 — 在自定义 DNS resolver 中记录解析开始/结束时间
- [ ] **2.8.3** TCP 连接耗时打点 — 在 `TcpStream::connect` 前后记录时间
- [ ] **2.8.4** TLS 握手耗时打点 — 在 `TlsConnector::connect` 前后记录时间
- [ ] **2.8.5** TTFB 打点 — 记录发送请求完成到收到第一个响应字节的时间
- [ ] **2.8.6** Content Transfer 打点 — 记录响应体传输开始到结束的时间
- [ ] **2.8.7** 传递到 UI — 在 OverviewTab 的 Timing 折叠组中渲染瀑布条

### 2.9 Session 右键菜单

> Charles 大量操作通过右键菜单触发。

- [ ] **2.9.1** 右键菜单框架 — 在 Session 条目上注册 `on_secondary_mouse_down` 弹出 `PopoverMenu`
- [ ] **2.9.2** 基础操作项 — Copy URL / Copy as cURL / Copy Response Body
- [ ] **2.9.3** 调试操作项 — Repeat / Edit & Resend / Breakpoint on this URL
- [ ] **2.9.4** 映射操作项 — Map Local / Map Remote / Add Rewrite Rule
- [ ] **2.9.5** 过滤操作项 — Focus on Host / Block Host / Allow Only This Host
- [ ] **2.9.6** 导出操作项 — Save Response / Export as HAR

### 2.10 Sequence 视图（时间线平铺视图）

> Charles 的两大视图之一，与 Structure（树状）视图互补。

- [ ] **2.10.1** Sequence 视图数据模型 — 按时间排序的扁平 Session 列表
- [ ] **2.10.2** 可排序列表表头 — Method / Host / Path / Status / Size / Duration / Time 列
- [ ] **2.10.3** 列宽可调整 — 拖拽调整列宽
- [ ] **2.10.4** Structure / Sequence 视图切换按钮 — SessionPanel 顶部工具栏添加切换 toggle

### 2.11 No Caching（禁止缓存）

- [ ] **2.11.1** No Caching 引擎 — 移除请求中的 `If-Modified-Since` / `If-None-Match`，移除响应中的 `Cache-Control` / `Expires` / `Last-Modified` / `ETag`
- [ ] **2.11.2** 工具栏开关 — TitleBar 添加 "No Caching" 切换按钮

### 2.12 HAR 标准化导入导出

- [ ] **2.12.1** HAR 导出完善 — 补全 headers、cookies、queryString、postData、timing、response.content 字段（完整 HAR 1.2 规范）
- [ ] **2.12.2** HAR 导入解析 — 解析 `.har` 文件，转换为 `TrafficRecord` 列表并加载到 `SessionStore`
- [ ] **2.12.3** 导入/导出 UI — 菜单栏 File → Import / Export，支持文件选择器

---

## Phase 3 — UI/UX 精细化与设计规范 🎨

> 本阶段聚焦视觉一致性、交互细节与设计系统建设。

### 3.0 设计语言 & 样式基础规范

> 以下定义 Qianlier 的基础设计 Token，所有 UI 组件应统一遵循。

#### 3.0.1 色彩体系

**语义色（Semantic Colors）**

| Token 名称           | 用途             | Light 模式参考值              | Dark 模式参考值               |
| ------------------ | -------------- | ----------------------- | ------------------------ |
| `color.success`    | 2xx 状态码、连接成功   | `#22C55E` (green-500)   | `#4ADE80` (green-400)    |
| `color.info`       | 3xx 重定向、信息指示   | `#3B82F6` (blue-500)    | `#60A5FA` (blue-400)     |
| `color.warning`    | 4xx 客户端错误      | `#F59E0B` (amber-500)   | `#FBBF24` (amber-400)    |
| `color.error`      | 5xx 服务器错误、连接失败 | `#EF4444` (red-500)     | `#F87171` (red-400)      |
| `color.muted`      | 未完成、CONNECT 等  | `#9CA3AF` (gray-400)    | `#6B7280` (gray-500)     |
| `color.accent`     | 选中态、主操作       | `#6366F1` (indigo-500)  | `#818CF8` (indigo-400)   |
| `color.breakpoint` | 断点命中          | `#EC4899` (pink-500)    | `#F472B6` (pink-400)     |
| `color.rewritten`  | 被重写的请求        | `#8B5CF6` (violet-500)  | `#A78BFA` (violet-400)   |
| `color.throttled`  | 被限速的请求        | `#F97316` (orange-500)  | `#FB923C` (orange-400)   |

**HTTP Method 色板**

| Method    | 颜色      | 参考值                  |
| --------- | ------- | -------------------- |
| GET       | Blue    | `#3B82F6` / `#60A5FA` |
| POST      | Green   | `#22C55E` / `#4ADE80` |
| PUT       | Orange  | `#F59E0B` / `#FBBF24` |
| PATCH     | Teal    | `#14B8A6` / `#2DD4BF` |
| DELETE    | Red     | `#EF4444` / `#F87171` |
| OPTIONS   | Gray    | `#9CA3AF` / `#6B7280` |
| HEAD      | Gray    | `#9CA3AF` / `#6B7280` |
| CONNECT   | Purple  | `#8B5CF6` / `#A78BFA` |

#### 3.0.2 排版 (Typography)

| Token               | 值                                     | 用途              |
| ------------------- | ------------------------------------- | --------------- |
| `font.family.mono`  | `"Berkeley Mono", "SF Mono", "Menlo"` | 代码、Header 值、Body |
| `font.family.ui`    | `"Inter", system-ui, sans-serif`      | UI 文本、标签、按钮     |
| `font.size.xs`      | `11px`                                | 辅助信息、时间戳        |
| `font.size.sm`      | `12px`                                | Session 条目、Header 名 |
| `font.size.base`    | `13px`                                | 正文、输入框          |
| `font.size.md`      | `14px`                                | Tab 标题、Section 标题 |
| `font.size.lg`      | `16px`                                | 面板标题            |
| `font.weight.normal`| `400`                                 | 正文              |
| `font.weight.medium`| `500`                                 | 标签、Tab          |
| `font.weight.bold`  | `600`                                 | Section 标题、Method |

#### 3.0.3 间距 & 尺寸 (Spacing)

| Token           | 值     | 用途                |
| --------------- | ----- | ----------------- |
| `spacing.xs`    | `2px` | 图标与文本之间            |
| `spacing.sm`    | `4px` | 紧凑行内间距             |
| `spacing.md`    | `8px` | 组件内边距、列表项 padding   |
| `spacing.lg`    | `12px`| 区域间距、Section 间距      |
| `spacing.xl`    | `16px`| 面板内边距               |
| `spacing.2xl`   | `24px`| 大区块间距               |
| `row.height`    | `28px`| Session 列表行高        |
| `header.height` | `36px`| 面板标题栏高度            |
| `tab.height`    | `32px`| Tab 栏高度             |
| `statusbar.height` | `24px` | 底部状态栏高度         |

#### 3.0.4 圆角 & 边框 (Border & Radius)

| Token               | 值     | 用途            |
| ------------------- | ----- | ------------- |
| `radius.sm`         | `4px` | Badge、Tag      |
| `radius.md`         | `6px` | 按钮、输入框        |
| `radius.lg`         | `8px` | 卡片、弹窗         |
| `border.width`      | `1px` | 分割线、输入框边框     |
| `border.color.default`| 主题值  | 默认边框色         |
| `border.color.focus` | `color.accent` | 聚焦态边框   |

#### 3.0.5 状态码 Badge 样式

```
┌──────┐
│ 200  │  背景: success/10%, 文字: success, 圆角: radius.sm, padding: 2px 6px
└──────┘
┌──────┐
│ 301  │  背景: info/10%, 文字: info
└──────┘
┌──────┐
│ 404  │  背景: warning/10%, 文字: warning
└──────┘
┌──────┐
│ 500  │  背景: error/10%, 文字: error
└──────┘
```

#### 3.0.6 Method Badge 样式

```
┌──────┐
│ GET  │  背景: method-color/15%, 文字: method-color, font-weight: bold, 圆角: radius.sm, 等宽字体
└──────┘
```

所有 Method Badge 宽度统一为 `56px`，确保左侧对齐整齐。

#### 3.0.7 Session 列表行布局

```
┌─ 行高 28px ──────────────────────────────────────────────────────────┐
│ [🔒] [GET ] /api/users?page=1             890 B / 1.2 KB  [200] │
│  ↑     ↑     ↑                                ↑            ↑     │
│ SSL  Method  Path (truncated, mono font)    Sizes    Status Badge │
└──────────────────────────────────────────────────────────────────────┘

- 选中态: 背景 accent/10%, 左边框 2px accent
- Hover: 背景 foreground/5%
- 断点暂停: 背景 breakpoint/8%, ⏸ 图标
- 被重写: ✏️ 图标在 Method 前
```

#### 3.0.8 空状态 & 加载态

| 场景           | 展示                           |
| ------------ | ---------------------------- |
| 无 Session     | 居中: 图标 + "No sessions captured" + 引导文本 |
| 未选中 Session   | 居中: "Select a session to view details"  |
| 代理未启动        | 居中: 图标 + "Proxy is not running" + 启动按钮 |
| 加载中          | `Indicator` 旋转动画 + "Loading..." |
| 内容为空         | 灰色斜体 "No content"             |

#### 3.0.9 图标规范

| 用途           | 图标           | 尺寸     |
| ------------ | ------------ | ------ |
| SSL 锁        | `IconName::Lock` | `14px` |
| 断点暂停        | `IconName::Pause` | `14px` |
| 被重写          | `IconName::Pencil` | `12px` |
| 树展开          | `IconName::ChevronRight` | `12px` |
| 树收起          | `IconName::ChevronDown` | `12px` |
| 文件夹（Host 节点） | `IconName::Folder` | `14px` |
| 搜索           | `IconName::Search` | `14px` |
| 清空           | `IconName::Trash` | `14px` |
| 导出           | `IconName::Download` | `14px` |
| 录制           | `IconName::Circle` (filled) | `10px` |
| 设置           | `IconName::Settings` | `16px` |

### 3.1 视图框架增强

- [ ] **3.1.1** Structure / Sequence 视图切换 — SessionPanel 顶部 SegmentedControl，切换树状视图 ↔ 列表视图
- [ ] **3.1.2** Sequence 列表表头 — 可点击排序（Method / Host / Path / Status / Size / Duration / Time）
- [ ] **3.1.3** 列宽拖拽调整 — 表头列之间的分割线可拖拽
- [ ] **3.1.4** Focus 模式 — 双击 Host 节点或右键 "Focus on Host" 仅显示该 Host 的流量，面板顶部显示 Focus 条件 + ✕ 清除按钮

### 3.2 高级过滤

- [ ] **3.2.1** 过滤器模型 — `SessionFilter { text, status_range, methods, content_types, min_size, max_size, min_duration, max_duration, regex_enabled, negate }`
- [ ] **3.2.2** 高级过滤面板 — 展开式过滤面板，包含上述所有筛选条件
- [ ] **3.2.3** 过滤器预设 — 保存/加载常用过滤条件
- [ ] **3.2.4** 快速过滤 Bar — 底部搜索框旁增加状态码快筛按钮（2xx / 3xx / 4xx / 5xx）

### 3.3 Content 面板增强

- [ ] **3.3.1** Request / Response 分离 Tabs — ContentPanel 顶部增加 "Request" / "Response" Tab，各自包含 Headers / Body / Cookies / Query String 子 Tab
- [ ] **3.3.2** Cookie 查看器 — 解析 `Cookie` / `Set-Cookie` 头，显示为表格（Name / Value / Domain / Path / Expires / HttpOnly / Secure）
- [ ] **3.3.3** Query String 解析 — 将 URL query 参数解析为 name-value 表格
- [ ] **3.3.4** Form Data 解析 — 解析 `application/x-www-form-urlencoded` 和 `multipart/form-data` 为 name-value 表格
- [ ] **3.3.5** 可折叠 JSON 树 — 交互式 JSON 树查看器，支持展开/收起/复制路径/复制值
- [ ] **3.3.6** 语法高亮 — 基于 `tree-sitter` 对 JSON / HTML / XML / CSS / JavaScript 进行语法着色
- [ ] **3.3.7** Body 内搜索 — Ctrl+F 在 Body 内容中搜索关键词，高亮匹配
- [ ] **3.3.8** 复制功能 — 每个 Section 右上角 Copy 按钮（Copy Headers / Copy Body / Copy URL / Copy as cURL）
- [ ] **3.3.9** 保存到文件 — Response Body "Save to File" 按钮

### 3.4 Timing 瀑布图

- [ ] **3.4.1** 瀑布条组件 — 自定义 GPUI Element 渲染水平色条（DNS=蓝 / Connect=橙 / TLS=紫 / TTFB=绿 / Transfer=灰），每段宽度按耗时比例
- [ ] **3.4.2** 瀑布图嵌入 OverviewTab — Timing 折叠组展开后显示瀑布条 + 各阶段毫秒数
- [ ] **3.4.3** 多请求瀑布图 — Chart Tab 中显示多个请求的并排时间线（类似 Chrome DevTools Network waterfall）

### 3.5 StatusBar 增强

- [ ] **3.5.1** 代理地址显示 — 显示 "Proxy: 127.0.0.1:8080" 或 "Proxy: OFF"
- [ ] **3.5.2** 流量统计 — 显示 "↑ 1.2 MB / ↓ 3.4 MB" 实时上行/下行统计
- [ ] **3.5.3** 活跃连接数 — 显示 "5 active connections"
- [ ] **3.5.4** 功能状态指示 — 当 Throttling / Breakpoints / No Caching / SSL Proxying 启用时在 StatusBar 显示对应 Badge
- [ ] **3.5.5** SSL 状态 — 显示 SSL Proxying 开启/关闭状态

### 3.6 TitleBar 工具栏增强

- [ ] **3.6.1** Recording 开关 — 录制/暂停流量捕获（⏺ / ⏸ 按钮）
- [ ] **3.6.2** Clear 按钮 — 一键清空所有 Session
- [ ] **3.6.3** Throttle 开关 — 启用/禁用带宽限速
- [ ] **3.6.4** Breakpoints 开关 — 启用/禁用断点
- [ ] **3.6.5** SSL Proxying 指示 — 显示 SSL 拦截状态
- [ ] **3.6.6** Tools 下拉菜单 — Map Local / Map Remote / Rewrite / DNS Spoofing / No Caching / Compose 入口

### 3.7 全文搜索

- [ ] **3.7.1** 搜索引擎 — 在 SQLite 层实现 request/response body + header 的全文搜索（FTS5）
- [ ] **3.7.2** 搜索 UI — Cmd+Shift+F 打开全局搜索面板，显示命中的 Session 列表 + 匹配上下文预览
- [ ] **3.7.3** 搜索结果导航 — 点击搜索结果跳转到对应 Session 并高亮匹配位置

---

## Phase 4 — 质量保障 🛡️

> 建立完善的测试体系和质量门禁。

### 4.1 单元测试

- [ ] **4.1.1** `model::Session` 测试 — 各变体的 title/protocol/status_code 方法
- [ ] **4.1.2** `service::proxy::ProxyService` 测试 — 启动/停止/流量中转
- [ ] **4.1.3** `service::core::CoreService` 测试 — 设备管理/Connect/Disconnect
- [ ] **4.1.4** `ui::session_list_panel` 测试 — 流量接收/列表更新/事件发射
- [ ] **4.1.5** `ui::content::ContentPanel` 测试 — Tab 切换/会话详情展示
- [ ] **4.1.6** `crates/settings::DaoSettings` 测试 — 序列化/反序列化/默认值
- [ ] **4.1.7** `crates/task_graph::TaskGraph` 测试 — DAG 排序/循环依赖检测
- [ ] **4.1.8** `BreakpointRule` 匹配引擎测试 — URL glob/regex 匹配、Method 过滤
- [ ] **4.1.9** `RewriteRule` 应用测试 — Header 增删改、URL 替换、Body 替换
- [ ] **4.1.10** `MapLocal` / `MapRemote` 引擎测试 — 路径匹配、文件读取、URL 重定向
- [ ] **4.1.11** 动态证书生成测试 — CA 签发、证书链验证、缓存命中
- [ ] **4.1.12** Throttling 引擎测试 — Token bucket 精度、延迟注入准确性

### 4.2 集成测试

- [ ] **4.2.1** 代理启动 → 流量记录 → UI 展示 端到端测试
- [ ] **4.2.2** 设置修改 → 自动保存 → 重启加载 持久化测试
- [ ] **4.2.3** HTTPS MITM 全链路测试 — CA 生成 → CONNECT → 动态证书 → 解密 → 记录
- [ ] **4.2.4** Breakpoint 全链路测试 — 规则匹配 → 暂停 → 编辑 → 放行 → 验证修改
- [ ] **4.2.5** Rewrite 全链路测试 — 规则配置 → 请求通过 → 验证修改后的内容
- [ ] **4.2.6** HAR 导入导出回环测试 — 导出 → 导入 → 对比一致性

### 4.3 代码质量

- [ ] **4.3.1** 所有 `pub` API 添加 `///` 文档注释
- [ ] **4.3.2** 所有模块添加 `//!` 顶层文档注释
- [ ] **4.3.3** 消除所有 clippy warning
- [ ] **4.3.4** 代码审查所有 `#[allow(...)]` 属性，移除不必要的

---

## Phase 5 — 性能与安全加固 ⚡

> 确保生产环境下的稳定性和安全性。

### 5.1 性能优化

- [ ] **5.1.1** Session 列表虚拟滚动 — 避免 5000+ 条记录时的卡顿
- [ ] **5.1.2** 流量记录内存管理 — 确认 MAX_SESSIONS=5000 的内存占用
- [ ] **5.1.3** SQLite 存储性能 — 批量写入优化、WAL 模式
- [ ] **5.1.4** 代理吞吐量测试 — 确认 1000 并发连接下的表现
- [ ] **5.1.5** 使用 `cargo bench` 建立关键路径性能基准
- [ ] **5.1.6** Body 大文件处理 — 流式读取而非全量加载到内存
- [ ] **5.1.7** 证书缓存命中率监控 — 确保热点域名不重复签发

### 5.2 安全加固

- [ ] **5.2.1** CA 证书安全存储 — 私钥文件权限 600，加密存储（可选）
- [ ] **5.2.2** 敏感信息保护 — Authorization/Cookie 等 Header 的日志脱敏
- [ ] **5.2.3** 配置文件权限检查 — dao_settings.json 不应全局可读
- [ ] **5.2.4** 安全审计 — 检查所有 `unsafe` 代码块
- [ ] **5.2.5** 依赖安全扫描 — 使用 `cargo audit` 检查已知漏洞
- [ ] **5.2.6** Proxy 绑定地址限制 — 默认只监听 127.0.0.1，提供 UI 选项允许 0.0.0.0

### 5.3 稳定性

- [ ] **5.3.1** 代理 panic recovery — 代理崩溃不应导致整个应用退出
- [ ] **5.3.2** 配置热更新 — 修改代理端口等设置时无需重启应用
- [ ] **5.3.3** 崩溃报告 — 完善 crash handler 的上报逻辑
- [ ] **5.3.4** 日志轮转 — 防止日志文件无限增长

---

## Phase 6 — 产品化与发布 🚀

> 将项目打包为可发布的桌面应用。

### 6.1 打包与分发

- [ ] **6.1.1** macOS 应用打包（.app bundle + DMG）
- [ ] **6.1.2** Windows 应用打包（MSI/NSIS installer）
- [ ] **6.1.3** Linux 应用打包（AppImage / deb / flatpak）
- [ ] **6.1.4** 应用签名（macOS 公证 / Windows 代码签名）
- [ ] **6.1.5** 自动更新机制

### 6.2 国际化完善

- [ ] **6.2.1** 完善中文 UI 翻译（YAML locales）
- [ ] **6.2.2** 添加英文 UI 翻译
- [ ] **6.2.3** 语言切换无需重启

### 6.3 用户文档

- [ ] **6.3.1** 编写用户使用手册
- [ ] **6.3.2** 编写开发者贡献指南
- [ ] **6.3.3** 编写 Release Notes 模板
- [ ] **6.3.4** 录制功能演示视频

---

## ⚠️ 风险与依赖

| 风险                    | 影响           | 缓解策略                   |
| --------------------- | ------------ | ---------------------- |
| HTTPS MITM 实现复杂度高     | 核心功能延期       | 参考 `mitmproxy` / `rcgen` 实现 |
| pcap 在不同 OS 上的兼容性问题   | 抓包功能不可用      | 分层抽象 + 各平台测试           |
| GPUI 框架 API 不稳定性      | 升级时大量 API 适配 | 锁定版本 + 定期跟踪上游          |
| hyper/tokio 大版本升级     | 代理核心需要适配     | 定期运行 dep update 测试     |
| TLS 证书管理复杂性           | 安全漏洞         | 使用 `rcgen` + `rustls` 最佳实践 |
| 跨平台打包碎片化              | 发布延迟         | 优先 macOS，逐步适配          |
| Token bucket 限速精度     | 弱网模拟不准确      | 参考 `governor` crate    |
| Breakpoint 暂停导致代理超时   | 上游服务器断开      | 可配置最大暂停时间 + 超时自动放行     |

---

## 📝 迭代执行策略

1. **每个 Phase 完成后更新本文件的状态**
2. **每周检查进度，调整优先级**
3. **新发现的 bug/需求动态插入对应 Phase**
4. **Phase 2 是核心价值阶段** — SSL MITM 和 Breakpoints 优先实现
5. **Phase 3 与 Phase 2 可部分并行** — 设计规范可先行落地到已有组件
6. **Phase 6 最后执行** — 功能未完善前不提前打包

### 推荐执行顺序（Phase 2 内部）

```
2.1 SSL MITM → 2.2 Breakpoints → 2.8 Timing → 2.3 Rewrite → 2.4 Map Local/Remote
    → 2.5 Repeat/Compose → 2.6 Throttling → 2.9 右键菜单 → 2.10 Sequence 视图
    → 2.7 DNS Spoofing → 2.11 No Caching → 2.12 HAR
```

### 关键依赖项（Crate 推荐）

| 功能          | 推荐 Crate                         |
| ----------- | -------------------------------- |
| 动态证书生成      | `rcgen` (X.509 证书生成)             |
| CA 证书存储     | `rustls-pemfile` + 文件系统           |
| Token bucket | `governor` 或自实现                  |
| HAR 格式      | `serde_json` 手动实现 HAR 1.2 spec   |
| 全文搜索        | SQLite FTS5                      |
| 语法高亮        | `tree-sitter` (已有依赖)             |
| DNS 解析 hook | `hickory-dns` (替换系统 resolver)     |