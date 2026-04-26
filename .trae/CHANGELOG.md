# 迭代变更记录

> **格式**：日期倒序，按版本分组，标注类型（feat/fix/refactor/docs/chore/test）
> **更新规则**：每次功能迭代完成后，在此文件顶部追加记录。

---

## v0.1.0 (开发中)

### 2026-04-26 — Focus Host + SSL Tab + 交互增强

#### Focus on Host (1.7.2.4)
- **feat**: 工具栏新增 "Focus" 按钮，选中 Session 后点击可筛选同一 Host 的流量
- **feat**: 再次点击取消 Focus，切换式 toggle
- **feat**: `SessionStore` 新增 `focus_host` 字段管理聚焦状态
- **feat**: `matches_focus_host` 过滤函数，与文本搜索 + 状态码快筛组合使用

#### SSL Tab (1.6.4.3)
- **feat**: 新增 `SSL` Tab (`ssl_tab.rs`)，显示 TLS 连接安全详情
- **feat**: 连接安全状态指示器 (TLS Encrypted / Plain HTTP，带颜色标记)
- **feat**: TLS Version / HTTP Version / Server Addr / Client Addr 展示
- **feat**: Certificate 占位区 (MITM proxy 启用后填充证书链/Cipher Suite)
- **feat**: Tab 数量从 4 个扩展到 5 个 (Overview / Payload / Summary / SSL / Notes)

#### 工具栏增强
- **refactor**: `Focus` 按钮集成到 SessionPanel 顶部工具栏
- **refactor**: `cURL` 按钮优化，选中 Session 后生成完整 curl 命令

### 2026-04-26 — Roadmap 重组 + CI/CD + 实用增强

#### Roadmap 重组
- **docs**: ROADMAP.md 全面重写为清晰的表格化可执行任务列表，包含 6 个 Phase、200+ 最小粒度任务，标注优先级和依赖关系

#### Phase 0 完成 (代码健康 + CI)
- **chore**: `cargo fmt --all` + `cargo clippy --fix` 全量自动修复
- **ci**: 创建 `.github/workflows/ci.yml` (check / clippy / fmt / test 四阶段，含 rust-cache 缓存)

#### cURL 复制 (1.7.2.2)
- **feat**: 工具栏新增 "cURL" 按钮，选中 Session 后自动生成 curl 命令（方法/Header/Body）
- 输出到 `~/qianlier_curl.sh`

#### HAR 导出完善 (1.7.3.1)
- **feat**: HAR 1.2 规范导出：headers / queryString / postData / response.content / timings
- 使用 `{key} = value` 命名参数格式化，支持嵌套 JSON 正确转义

#### 快速过滤按钮 (1.7.2.3)
- **feat**: 底部 Filter 栏新增 2xx / 3xx / 4xx / 5xx 状态码快速过滤按钮
- 点击切换激活/取消，与文本搜索组合使用
- 新增 `matches_quick_filter` 过滤逻辑 + `quick_filter` 状态管理

### 2026-04-26 — Phase 1.6 对照设计图补齐 UI 功能

#### SessionList 增强 (1.6.1)
- **feat**: 状态码颜色标识 — 2xx 绿 / 3xx 蓝 / 4xx 橙 / 5xx 红（`session_list_panel.rs`）
- **feat**: Method 颜色标识 — GET 蓝 / POST 绿 / DELETE 红 / CONNECT 紫（使用 ThemeColor API）
- **feat**: 条目显示 Request/Response 大小 — "890B / 2.1K" 格式
- **feat**: SSL/TLS 会话显示锁图标（HTTPS 标识 S）
- **feat**: CONNECT 方法特殊标识 — ↑ 箭头替代方法名
- **feat**: Session 条目 Hover 高亮 + 选中高亮样式
- **feat**: 条目间分割线（border_b_1 + with_alpha 半透明）
- **feat**: 搜索高亮匹配文本 — 筛选后匹配词用 【】 包裹

#### 标题栏增强 (1.6.2)
- **feat**: ContentPanel 标题栏显示 "METHOD path → STATUS" 格式，带 Method/Status 颜色编码（`mod.rs`）
- **feat**: Connection established/failed 指示器

#### OverviewTab 完善 (1.6.3)
- **feat**: 添加 Failure 信息展示（4xx/5xx 时显示错误详情）
- **feat**: 添加 Notes 字段展示（来自 MetadataRecord.notes）
- **feat**: 添加 Remote Address（IP:Port）
- **feat**: 添加 Connection 状态指示器（Established / Failed）
- **feat**: Method/Status 颜色编码（与 SessionList 一致）
- **feat**: Content-Type（Req + Resp）双端展示

#### 新增 Tabs (1.6.4)
- **feat**: Summary Tab — 请求/响应头 Key-Value 摘要展示（`summary_tab.rs`）
- **feat**: Notes Tab — 用户备注占位框架（`notes_tab.rs`）
- **refactor**: Tab 数量从 2 个扩展到 4 个（Overview / Payload / Summary / Notes）

#### SessionList 底部工具栏 (1.6.5)
- **feat**: Filter 搜索过滤栏 — 底部文本筛选 + 清除按钮
- **feat**: HAR 导出 — Export 按钮 → ~/qianlier_export.har（JSON 格式）

#### ROADMAP 新增
- **plan**: 对比 Charles/Postman/Proxyman/Wireshark 补充 27 项需求（Phase 1.7）

### 2026-04-26 — 智能内容查看器（参考 Zedis）

- **feat**: 新增 `content_viewer` 模块 (`content_viewer.rs`)
  - **自动内容检测**：基于 Content-Type + Magic Bytes（文件幻数）的多层级识别
    - 层1: 优先使用 HTTP Content-Type 头
    - 层2: JSON 识别 (`{`/`[` 开头 + serde_json 验证)
    - 层3: HTML/XML/SVG 识别 (`<` 开头 + 文本特征匹配)
    - 层4: 图片 Magic Bytes 识别 (PNG: `89 50 4E 47`, JPEG: `FF D8 FF`, GIF: `GIF8`, WebP: `RIFF...WEBP`)
    - 层5: ASCII 文本检测 (可打印字符全覆盖)
    - 层6: 兜底 binary
  - **JSON 格式化**: `serde_json::to_string_pretty` 自动美化，解析失败回退 raw text
  - **HTML 预览**: XSS 安全的 HTML 转义展示 (`&lt;` / `&gt;` / `&#39;` 等)
  - **图片预览**: PNG/JPEG/GIF/SVG/WebP/ICO → base64 data URI → `img()` 组件内嵌渲染
  - **Hex 十六进制视图**: 标准 hexdump 格式化 (偏移量 + 16列 hex + ASCII 文本列)，4096 字节分页
  - **文本视图**: monospace 等宽字体 + 滚动容器展示

- **feat**: PayloadTab 新增 **Auto / Raw / Hex 三模式切换** (`payload_tab.rs`)
  - **Auto**: 自动检测并选择最佳视图 (JSON pretty-print / Image / Hex dump / HTML escaped)
  - **Raw**: 显示原始内容 (JSON 原始字符串 / 其他内容原样)
  - **Hex**: 强制十六进制视图
  - 顶部工具栏类型标签 (如 "JSON (128 bytes)" / "PNG Image (4.2 KB)")
  - ghost + compact 样式的模式按钮，激活状态 primary 高亮

- **test**: `content_viewer` 完整单元测试 (11个测试用例)
  - 内容检测: JSON/HTML/PNG/JPEG/GIF/Text/Binary by content-type + magic bytes
  - 格式化: JSON pretty-print, HTML escape, hex dump, empty content

- **deps**: 新增依赖 `base64` (workspace), `image` 0.25

#### 1.4.1 反向代理配置UI
- **feat**: DaoSettings 新增反向代理相关配置字段（`dao_settings.rs`）
  - `reverse_proxy_enabled`: 启用/禁用反向代理模式
  - `upstream_servers`: 上游服务器列表（host:port 格式）
  - `load_balance_strategy`: 负载均衡策略
  - `sticky_cookie_name`: 粘性会话 Cookie 名称
  - `routing_rules`: 路径路由规则列表
  - `health_check_interval_secs`: 健康检查间隔
  - `health_check_path`: 健康检查路径
  - `static_file_server_enabled`: 静态文件服务器开关
  - `static_file_root`: 静态文件根目录
  - `default_internet_proxy_enabled`: 默认互联网代理开关
- **feat**: ProxyConfig 新增 `ReverseProxyConfig` 结构体（`config.rs`）
- **feat**: 设置页面新增反向代理、路由规则、静态文件服务器、默认代理等配置分组（`settings/proxy.rs`）
  - 上游服务器列表输入（逗号分隔）
  - 负载均衡策略下拉选择（Round Robin / Random / Sticky Cookie）
  - 健康检查配置（间隔 + 路径）
  - 路由规则配置（path_prefix -> upstream_index 格式）
  - 静态文件服务器开关 + 根目录配置
  - 默认互联网代理开关

#### 1.4.2 负载均衡器（Round Robin / Sticky Cookie）
- **feat**: `LoadBalanceStrategy` 新增 `StickyCookie` 变体（`load_balance.rs`）
- **feat**: 实现 Sticky Cookie 会话亲和性逻辑（`reverse_proxy.rs`）
  - 基于 Cookie 的会话粘性路由
  - 自动维护 client -> upstream 映射表
  - 健康检查失败时自动切换
- **feat**: 支持路径级路由规则（`RoutingRule`）
  - 根据 path_prefix 将请求路由到指定 upstream
  - 支持多级路由规则配置

#### 1.4.3 上游健康检查
- **feat**: `UpstreamHealth` 结构体跟踪每个 upstream 的健康状态（`reverse_proxy.rs`）
  - `healthy`: 当前健康状态
  - `last_check`: 最后检查时间
  - `response_time_ms`: 响应时间
  - `consecutive_failures`: 连续失败次数
- **feat**: 定时健康检查任务自动启动（`start_health_checks`）
  - 向每个 upstream 发送 GET /health 请求
  - 根据响应状态码更新健康状态
  - 可配置检查间隔和路径
- **feat**: 路由时自动跳过不健康的 upstream

#### 1.4.4 简单 WebServer 模式（静态文件服务）
- **feat**: `StaticFileServer` 实现静态文件服务（`reverse_proxy.rs`）
  - 根据文件扩展名自动推断 Content-Type
  - 支持 HTML/CSS/JS/JSON/图片等常见格式
  - 自动处理 / 请求为 index.html
  - 文件不存在时返回 404

#### 1.4.5 默认代理（无上游时直接访问互联网）
- **feat**: `default_internet_proxy` 配置项（`config.rs`）
- **feat**: 当未配置上游服务器且启用默认代理时，直接转发请求到目标 URI
- **feat**: 反向代理处理器根据配置动态选择目标上游

#### 配置持久化
- **feat**: 所有反向代理配置通过 DaoSettings 自动序列化到 JSON
- **feat**: 应用重启后配置自动恢复

### 2026-04-25 — Phase 1.5 UI/UX 增强

#### 1.5.1 完善 StatusBar
- **feat**: StatusBar 实时显示会话数量、代理运行状态（`status_bar.rs`）
- **feat**: 通过 `observe_global::<SessionStore>` 自动响应会话变化
- **feat**: 代理运行状态通过 `ProxyService::is_running()` 动态获取，绿点=Recording / 灰点=Idle

#### 1.5.2 PayloadTab — Body 格式化展示
- **feat**: PayloadPanel 重写，接入选中的 Session，展示请求/响应 Body（`payload_tab.rs`）
- **feat**: JSON 自动美化（`serde_json::to_string_pretty`）
- **feat**: HTML/JS/CSS 源码展示（带字节计数）
- **feat**: 响应状态码颜色标识（成功绿/失败红）

#### 1.5.3 SessionPanel — 会话计数显示
- **feat**: SessionPanel 工具栏显示当前会话总数

#### 1.5.4 SessionPanel — 清空功能
- **feat**: Clear 按钮调用 `SessionStore::clear()` 清除所有会话

#### 1.5.5 OverviewTab — 会话详情概览
- **feat**: OverviewPanel 重写，使用 `DescriptionList` 展示结构化会话信息（`overview_tab.rs`）
- **feat**: 展示字段：Method、Status、Version、Host、Duration、Path、Size、TLS、Client、URI、Content-Type、Tags
- **feat**: 文件大小自动格式化（B/KB/MB）

#### 1.5.6 深色/浅色主题切换
- **feat**: SessionPanel 工具栏新增 Theme 切换按钮
- **feat**: 通过 `dispatch_action(SwitchThemeMode)` 一键切换 Light/Dark 模式
- **feat**: 按钮文字根据当前主题显示 "Theme"

#### 1.5.7 SessionPanel 树状聚合展示
- **feat**: SessionPanel 按 host 聚合会话为分组展示（`build_tree_items`）
- **feat**: 每个 host 显示为分组标题 + 会话数量统计
- **feat**: 单个 host 时返回扁平列表，多个 host 时按域名分组

#### Mock 数据扩充
- **feat**: mock.rs 5 条 → 25 条，覆盖 8 个域名（example.com/api/cdn/shop/backend/search/blocked/ws）
- **feat**: 多种 HTTP Method（GET/POST/DELETE）、状态码（101-422）、内容类型（JSON/HTML/CSS/JS/plain）
- **feat**: 标签覆盖：h3/quic、cache-hit/blocked/websocket/internal/error/round-robin

### 2026-04-25 — Phase 1.3 rpxy-lib 整合

#### 1.3.1 评估迁移模块
- **docs**: 完成 rpxy-lib → crates/proxy 迁移评估，确定三个模块：HTTP/3 QUIC、负载均衡、响应缓存

#### 1.3.2 HTTP/3 (QUIC) 支持
- **feat**: 新增 `h3_server` 模块（`crates/proxy/src/h3_server.rs`）— 基于 quinn + h3 的 HTTP/3 服务器
  - QUIC UDP 端点（`quinn::Endpoint`），支持 TLS 1.3 + SNI 证书解析
  - H3 连接循环 + 请求流处理（`h3::server::Connection`）
  - H3 请求流自动转换为 HTTP Request，委托给 `HttpMessageHandler`
  - 响应流式回写（send_response → send_data → send_trailers → finish）
  - 优雅关闭（`CancellationToken` + `endpoint.wait_idle()`）
  - `H3ServerBuilder` 构造器模式
- **feat**: 新增 `http3` feature flag（`quinn` + `h3` + `h3-quinn` + `socket2`）
- **feat**: `ProxyConfig` 新增 `h3_port: Option<u16>`，默认 `443`
- **feat**: `ProxyServer::start()` — 自动检测 H3 端口配置，spawn H3 监听器
- **feat**: 新增 `DEFAULT_H3_PORT` 常量（`constants.rs`）
- **feat**: `ProxyConfigBuilder` 新增 `h3_port()` 方法
- **chore**: proxy crate 添加 `quinn`/`h3`/`h3-quinn`/`socket2` 可选依赖

#### 1.3.3 负载均衡模块
- **feat**: 新增 `load_balance` 模块（`crates/proxy/src/load_balance.rs`）
  - `Upstream` 结构体（host/port/weight/id）+ `UpstreamConfig` 配置容器
  - `LoadBalanceStrategy` 枚举（FixToFirst / RoundRobin / Random）
  - `LoadBalance` 枚举分发器（`select()` 方法）
  - `RoundRobin` — `AtomicUsize` 无锁轮询指针
  - `RandomBalance` — `rand::rng()` 随机选择
  - `LoadBalanceStrategy::from_str()` 字符串解析
- **test**: 8 个单元测试覆盖：Upstream 创建、RoundRobin 循环、Random 范围、LB 选择、策略解析、配置

#### 1.3.4 缓存模块
- **feat**: 新增 `cache` 模块（`crates/proxy/src/cache.rs`）
  - `CacheConfig` 配置（enabled/max_entries/ttl/max_body_size）
  - `CacheEntry` 缓存条目（status/headers/body/timestamp/ttl），自动过期检测
  - `InMemoryCache` — 支持 LRU（`lru` crate）和 HashMap 双模式
  - `put()`/`get()`/`evict()`/`clear()`/`len()` 操作
  - `build_cache_key()` — 基于 Method + URI 的缓存键
  - `is_cacheable()` — 可缓存状态码判断（200/304/301/308）
  - `extract_response_entry()` — 从 HTTP Response 提取缓存条目
- **feat**: `HttpMessageHandler` 集成缓存 — 转发前检查缓存命中（`feature = "cache"`）
  - 缓存命中直接返回 `ResponseBody`，跳过上游转发
  - 缓存自动从 `CacheConfig` 构建
- **feat**: 简化 `ProxyConfig` — 统一使用 `cache::CacheConfig`，移除旧的 feature-gated `config::CacheConfig`
- **test**: 5 个单元测试覆盖：增删查、过期、缓存键生成、可缓存判断

#### 1.3.5 rpxy-lib 降级
- **chore**: `rpxy-lib/Cargo.toml` 标记 `[DEPRECATED - migrated to crates/proxy]`
- **chore**: `rpxy-lib/src/lib.rs` 添加弃用文档注释，声明模块已迁移至 `crates/proxy`
- **feat**: `mock` 模块生成 8 条模拟流量记录（H3/HTTP2/cache-hit/lb/blocked/websocket/422 等场景）用于 UI 验证
- **feat**: 新增 `TASK_MOCK_DATA` 启动任务 — 自动加载 mock 数据到 SessionStore
- **test**: mock 模块 4 个单元测试覆盖：记录数量、H3 版本标签、403 阻塞、304 缓存命中

### 2026-04-24 — Phase 1.1 代理功能完善

#### 1.1.1 pcap 抓包核心逻辑
- **feat**: 完善 `CaptureSource` 枚举 — `Proxy` 变体新增 `ProxySource { addr: SocketAddr }`，`File` 变体新增 `FileSource { path: String }`（`service/capture_source.rs`）
- **feat**: 完善 `CaptureContext::from_source` — 实现 File 源（`Capture::from_file` + `with_context` 错误处理），Proxy 源返回语义化错误提示（`service/capture_context.rs`）
- **feat**: `Offline` 结构体暴露 `next_packet()` 方法，支持离线 pcap 文件包读取

#### 1.1.2 CoreService Connect/Disconnect
- **feat**: `CoreService::connect()` — 完整实现连接流程：按 `CaptureSource` 类型分支创建 `CaptureContext`，对 Device/File 源启动独立抓包线程，对 Proxy 源记录日志（数据由 `ProxyService` 管理）
- **feat**: `CoreService::disconnect()` — 完整实现断开流程：设置 `AtomicBool` 停止标记，等待抓包线程 join，防止资源泄漏
- **feat**: Worker 线程消息分发 — `Message::Connect` 和 `Message::Disconnect` 正确委托到 `connect()`/`disconnect()`
- **refactor**: `CoreService` 新增 `capture_running: AtomicBool` 和 `capture_handle: Mutex<Option<JoinHandle>>` 管理抓包生命周期

#### 1.1.3 完整捕获链路
- **feat**: 实时抓包循环 `capture_loop_live` — 循环读取 pcap 包（处理 `TimeoutExpired` 自动 continue、其他错误 break）
- **feat**: 离线文件循环 `capture_loop_offline` — 循环读取 pcap 文件包（处理 `NoMorePackets` 正常结束、统计包数量）
- **fix**: `Service::send()` — 修复被注释的消息通道，正确委托到 `CoreService::send()`
- **refactor**: 清理 `mod.rs` 未使用的 imports（`Mutex`、`ProxyService`）

#### 1.1.4 HTTP/2 ProxyProtocol
- **feat**: 新增 `ProxyProtocol` 枚举 — `Http1`/`Http2`/`Auto` 三种模式（`crates/proxy/src/config.rs`）
- **feat**: `ProxyConfig` 新增 `proxy_protocol` 字段 + Builder 方法 + Default 为 `Auto`
- **feat**: `DaoSettings` 新增 `proxy_protocol: String` 字段（"http1"/"http2"/"auto"），默认 "auto"
- **feat**: `ProxyServer::build_connection_builder` — 根据 `proxy_protocol` 条件启用 `http1()`/`http2()` 连接器
- **refactor**: 清理 proxy 和 forwarder 中未使用的 imports

#### 1.1.5 代理规则 — URL 过滤 + Host 白名单/黑名单
- **feat**: 新增 `ProxyFilter` 模块（`crates/proxy/src/filter.rs`）— 支持 URL 允许/阻止列表、Host 允许/阻止列表
- **feat**: 模式匹配语法 — 斜杠包裹正则 `/pattern/`、glob 通配符 `*`、纯字符串子串匹配
- **feat**: `ProxyConfig` 新增 `filter: ProxyFilter` 字段 + Builder 方法
- **feat**: `DaoSettings` 新增 `url_allowlist`/`url_blocklist`/`host_allowlist`/`host_blocklist` 四个 `Vec<String>` 字段
- **feat**: `HttpMessageHandler::handle_request_inner` — 转发前执行过滤器检查，被阻止返回 `403 Forbidden`
- **feat**: 新增 `ProxyError::RequestBlocked` 错误变体，映射到 HTTP 403
- **chore**: 为 proxy crate 添加 `regex` workspace 依赖
- **test**: `ProxyFilter` 7 个单元测试覆盖：空过滤器、Host 允许/阻止、URL 允许/阻止、正则模式、通配符模式、优先级规则

### 2026-04-24 — Phase 1.2 Session 管理重构

- **feat**: 创建 `SessionStore` Global — 统一的会话状态管理，单一真相源（`model/session_store.rs`）
  - `Vec<Rc<Session>>` 会话集合 + `Option<usize>` 选中索引
  - `add_traffic_record()` / `select()` / `clear()` / `clear_selection()` 操作
  - `sessions()` / `len()` / `get()` / `selected_session()` 只读查询
  - `cx.observe_global` 自动触发 TreeState 重建 + JSON 持久化
- **feat**: Session 数据持久化 — 应用重启后恢复历史会话（`session_store.json`）
  - `PersistedSession` 摘要结构（id/method/host/path/status/tls/start_time）
  - `observe_global` 钩子每次变更时自动序列化并写入磁盘
  - 加载时解析恢复（当前恢复空列表，完整记录来自 live traffic 或 storage 查询）
- **refactor**: 消除 `SessionPanel.sessions` 和 `tree_state.items` 的双重维护
  - `SessionPanel` 不再持有 `sessions: Vec<Rc<Session>>` 和 `selected_session: Option<Rc<Session>>`
  - 流量接收逻辑移至 `SessionPanel.start_traffic_receiver()`，推入 `SessionStore::global_mut(cx).add_traffic_record()`
  - TreeState 重建通过 `cx.observe_global::<SessionStore>` 自动触发
  - 点击选中事件同时调用 `SessionStore::global_mut(cx).select(ix)` + 发射 `SessionPanelEvent::Selected`
- **refactor**: `SessionPanel` 结构体成员从 5 减至 4（移除 `sessions` 和 `selected_session`，新增 `_subscriptions`）
- **chore**: 新增 `TASK_SESSION_STORE` 启动任务（依赖 `TASK_SETTINGS`）
- **chore**: `app/qianlier` 添加 `paths` workspace 依赖（`config_dir()` 路径解析）

### 2026-04-24 — Phase 0.1 代码清理 + Phase 0.2 错误处理加固

- **refactor**: 清理 `main.rs` — 移除注释死代码块、未使用的 watch channel、`println!` 替换为 `eprintln!`
- **fix**: 替换 `main.rs` 硬编码占位数据 — `session_id`/`0.0.0`/`zed` 改为语义化值（APP_NAME/CARGO_PKG_VERSION）
- **chore**: 删除空文件 `app/qianlier/src/state.rs`
- **fix**: 替换 `status_bar.rs` 硬编码 `https://www.baidu.com` 为语义化状态文本 "Ready"
- **fix**: 清理多个文件中未使用的 `use` imports（`AppContext`、`Edges`、`std::path::Display`、`SettingsStore`、`ResultExt`）
- **fix**: `service/core.rs` — `rx.recv().unwrap()` 替换为 `while let Ok(cmd) = rx.recv()`，`println!` 替换为 `debug!`
- **fix**: `service/proxy/mod.rs` — `.expect("Failed to build tokio runtime")` 替换为 `match` + `error!`，`tokio_runtime` 改为 `Option<Arc<Runtime>>` 优雅处理
- **fix**: `lib.rs` — `.expect("failed to open/update window")` 替换为 `match` + `error!` 日志；`let _ = window.update(...)` 替换为 `.ok()`
- **fix**: `boot_tasks.rs` — `.expect("failed to create http client")` 替换为 `match` + `error!`
- **fix**: `log.rs` — `.expect("Failed to create log directory/open log file")` 替换为 `match` + 回退到 stdio 日志；移除 `println!` 和注释代码块
- **fix**: `themes.rs` — `let _ = std::fs::write(...)` 替换为 `if let Err(err)` + `warn!` 日志
- **fix**: `dao_settings.rs` — `let _ = std::fs::create_dir_all(...)` 替换为 `if let Err(err)` + `warn!` 日志
- **fix**: `capture_context.rs` — `todo!()` panic 替换为 `anyhow::bail!` 错误返回

### 2026-04-24 — AI Code 工程化配置完善

- **chore**: 重写 `.trae/config.yaml`，新增 commands/rules/skills/changelog/roadmap 完整配置段
- **docs**: 新建 `.trae/project_rules.md` — AI 编码上下文文件（架构/数据流/编码约定/反模式）
- **docs**: 新建 `.trae/skills/` 目录及 4 个技能参考文件：
  - `rust.md` — Rust 编码模式、错误处理、GPUI 类型速查
  - `gpui.md` — GPUI 组件构建、Tree/TabBar/Settings 使用、主题样式
  - `network.md` — 代理架构、TLS 处理、pcap 抓包、安全实践
  - `async.md` — tokio Runtime 管理、mpsc 管道、CancellationToken、Task 生命周期
- **docs**: 新建 `.trae/CHANGELOG.md` — 迭代变更记录（本文件）
- **docs**: 新建 `.trae/ROADMAP.md` — 产品级交付路线图与任务分解

### 2026-01～2026-04 — 核心功能开发

- **feat**: 实现 `ProxyService` — 代理启动/停止/流量中转（`service/proxy/mod.rs`）
- **feat**: 实现 `DaoSettings` — 代理配置持久化 + observe 自动保存（`crates/settings/dao_settings.rs`）
- **feat**: 实现 `SessionPanel` — 流量会话列表 + TreeState 展示（`ui/session_list_panel.rs`）
- **feat**: 实现 `ContentPanel` — 详情面板 + Overview/Payload Tab 切换（`ui/content/`）
- **feat**: 实现 `StatusBar` — 底部状态栏（`ui/status_bar.rs`）
- **feat**: 实现 `SettingsWindow` — 设置窗口 + General/Proxy/Update/About 页面（`ui/settings/`）
- **feat**: 实现 `DevicePanel` — 网卡设备列表（`ui/device_list.rs`）
- **feat**: 完善 `Home` 主页面布局 — h_resizable 分栏 + 事件订阅（`home.rs`）
- **feat**: 完善 `AppTitleBar` — 连接/断开事件发射（`title_bar.rs`）
- **feat**: 实现 `crates/proxy` — HTTP/HTTPS 代理核心库（server/handler/forwarder/storage/record）
- **feat**: 实现 `crates/task_graph` — 启动任务 DAG 调度器 + `define_boot_task!` 宏
- **refactor**: 项目名称变更为 Qianlier（首字母大写）
- **feat**: 实现 `CoreService` — pcap 设备管理 + 独立线程（`service/core.rs`）
- **feat**: 引入 `rpxy-lib` — 参考代理库（HTTP3/QUIC/负载均衡/缓存）

### 2025-12-25 — 项目基础搭建

- **feat**: 完成全局菜单配置，打通菜单基础框架（`app_menus.rs`）
- **feat**: 基于 gpui v0.2.2 + gpui-component v0.5 初始化桌面应用骨架
- **feat**: 增加全局 app 配置文件（`config.rs`）
- **chore**: 建立 Rust workspace 结构（`crates/` + `app/` + `rpxy-lib/`）
- **docs**: 编写 Trae 初始配置计划
- **docs**: 编写工程规范文档（`engineering-specs.md`）
- **docs**: 编写 GPUI 框架规则文档（`gpui-framework-rules.md`）
- **docs**: 编写 Rust 最佳实践文档（`rust-best-practices.md`）

---

## 变更类型说明

| 标记 | 含义 |
|------|------|
| `feat` | 新功能 |
| `fix` | 缺陷修复 |
| `refactor` | 代码重构（不改变功能） |
| `docs` | 文档变更 |
| `chore` | 构建/配置/工具链变更 |
| `test` | 测试变更 |
| `perf` | 性能优化 |
