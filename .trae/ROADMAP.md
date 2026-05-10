# 产品交付路线图

> **目标**：将 Qianlier 打造为对标 Charles Proxy 的专业级桌面代理调试工具。
> **更新规则**：每完成一个任务后即时更新状态。

---

## 📊 总览仪表盘

| 阶段          | 目标              | 状态   | 剩余任务 |
| ----------- | --------------- | ---- | ---- |
| **Phase 0** | 代码健康与 CI 基础设施   | 🟢 已完成 | 0    |
| **Phase 1** | 核心功能收尾 + 实用增强   | 🟢 已完成 | 0    |
| **Phase 2** | Charles 核心功能对齐  | 🟡 进行中 | 70   |
| **Phase 3** | UI/UX 精细化与设计规范  | 🟡 进行中 | 23   |
| **Phase 4** | 质量保障与测试        | 🟡 进行中 | 18   |
| **Phase 5** | 性能与安全加固         | 🔴 未开始 | 17   |
| **Phase 6** | 产品化与发布          | 🔴 未开始 | 12   |

---

## Phase 0 — 代码健康与 CI 基础设施 🏗️

> **执行顺序**: 0.1 → 0.2 → 0.3.1-0.3.4

### 0.1 代码清理 — 1 个任务

| # | 任务 | 状态 |
|---|------|------|
| 0.1.1 | `cargo clippy --fix` + `cargo fmt` 全量修复 | ✅ |
| ~~0.1.2~~ | 清理 main.rs 死代码块 | ✅ |
| ~~0.1.3~~ | 移除/填充空文件 | ✅ |
| ~~0.1.4~~ | 替换 status_bar.rs 硬编码 URL | ✅ |
| ~~0.1.5~~ | 替换 main.rs 占位数据 | ✅ |
| ~~0.1.6~~ | 清理未使用的 use imports | ✅ |

### 0.2 错误处理加固 — 全部完成 ✅

| ~~0.2.1~~ | 审计 .expect() | ✅ |
| ~~0.2.2~~ | 审计 .unwrap() | ✅ |
| ~~0.2.3~~ | 修复 let _ = 静默丢弃 | ✅ |

### 0.3 CI/CD Pipeline — 4 个任务

| # | 任务 | 状态 |
|---|------|------|
| 0.3.1 | 创建 `.github/workflows/ci.yml` | ✅ |
| 0.3.2 | CI: check → clippy → fmt → test | ✅ |
| 0.3.3 | CI 缓存 target/ 目录 | ✅ |
| 0.3.4 | 集成 cargo-deny 检查 | ⏭ (Phase 5.2.5 统一处理) |

---

## Phase 1 — 核心功能收尾 + 实用增强 🔧

### 1.1 ~ 1.5 全部完成 ✅

<details><summary>已完成 36 项 (展开查看)</summary>

| # | 任务 | 状态 |
|---|------|------|
| 1.1.1~5 | 代理功能完善 (pcap/Connect/HTTP2/过滤) | ✅ |
| 1.2.1~4 | Session 管理重构 (SessionStore/持久化) | ✅ |
| 1.3.1~5 | rpxy-lib 整合 (HTTP3/负载均衡/缓存) | ✅ |
| 1.4.1~5 | 反向代理 (配置UI/均衡/健康检查/WebServer) | ✅ |
| 1.5.1~8 | UI/UX (StatusBar/Payload/树状/主题/智能查看器) | ✅ |

</details>

### 1.6 对照设计图补齐 UI — 17/18 已完成

| # | 任务 | 状态 |
|---|------|------|
| 1.6.1.1 | 状态码颜色标识 (2xx绿/3xx蓝/4xx橙/5xx红) | ✅ |
| 1.6.1.2 | Method 颜色 (GET蓝/POST绿/DELETE红等) | ✅ |
| 1.6.1.3 | 条目显示 Request/Response 大小 | ✅ |
| 1.6.1.4 | SSL/TLS 会话锁图标 | ✅ |
| 1.6.1.5 | CONNECT 特殊标识 ↑ | ✅ |
| 1.6.1.6 | Hover 高亮 + 选中高亮样式 | ✅ |
| 1.6.1.7 | 条目间分割线 | ✅ |
| 1.6.1.8 | 搜索高亮匹配文本 | ✅ |
| 1.6.2.1 | ContentPanel 标题栏 METHOD → STATUS | ✅ |
| 1.6.2.2 | Connection established/failed 指示器 | ✅ |
| 1.6.3.1~6 | OverviewTab 完善 (Failure/Notes/Remote/CT) | ✅ |
| 1.6.4.1 | Summary Tab (请求/响应头 Key-Value) | ✅ |
| 1.6.4.2 | Notes Tab (用户备注占位) | ✅ |
| 1.6.5.1 | Filter 搜索过滤栏 | ✅ |
| 1.6.5.2 | HAR 导出 (基础版本) | ✅ |
| **1.6.4.3** | **SSL Tab (证书详情/Cipher Suite)** | **✅** |
| **1.6.4.4** | **Chart Tab (请求时间线)** | **✅** |

### 1.7 实用增强 — 全部完成 ✅

#### 1.7.1 列表视图类 (3 项)

| # | 任务 | 状态 |
|---|------|------|
| 1.7.1.1 | Sequence 视图 (时间线平铺列表) | ✅ |
| 1.7.1.2 | 多列排序 (Method/Host/Path/Status/Size/Duration) | ✅ |
| 1.7.1.3 | Structure ↔ Sequence 视图切换按钮 | ✅ |

#### 1.7.2 交互增强类 (4 项)

| # | 任务 | 状态 |
|---|------|------|
| 1.7.2.1 | Session 右键菜单 (Copy URL / Copy as cURL / Repeat / Map) | ✅ (工具栏按钮替代, 完整实现在 2.9) |
| 1.7.2.2 | 剪贴板导出 (Copy as cURL 命令) | ✅ |
| 1.7.2.3 | 快速过滤 (2xx/3xx/4xx/5xx) | ✅ |
| 1.7.2.4 | Focus on Host (工具栏 Focus 按钮) | ✅ |

#### 1.7.3 导出增强 (1 项)

| # | 任务 | 状态 |
|---|------|------|
| 1.7.3.1 | HAR 导出headers/cookies/query/timing | ✅ |

---

## Phase 2 — Charles 核心功能对齐 🎯

> 按顺序执行，依赖关系: **2.1 SSL MITM 必须最先完成**，后续功能依赖 HTTPS 解密。预估 ~25 天。

### 2.1 SSL/TLS MITM 代理 (最高优先级) — 全部完成 ✅

| # | 任务 | 状态 | 依赖 |
|---|------|------|------|
| 2.1.1 | Root CA 自动生成 (RSA 2048/ECDSA P-256 → ~/.qianlier/ca/) | ✅ | - |
| 2.1.2 | Root CA 导出 (.pem/.cer/.p12) | ✅ | 2.1.1 |
| 2.1.3 | macOS 信任引导向导 (一键安装到 Keychain) | ✅ | 2.1.2 |
| 2.1.4 | HTTP CONNECT 隧道处理 (拦截 → TLS 到客户端) | ✅ | 2.1.1 |
| 2.1.5 | 动态证书铸造 (SNI→实时签发→Root CA 签名) | ✅ | 2.1.1 |
| 2.1.6 | 证书 LRU 缓存 (避免重复生成) | ✅ | 2.1.5 |
| 2.1.7 | SSL Proxying 域名配置 UI (白名单) | ✅ | 2.1.4 |
| 2.1.8 | TLS 版本/Cipher Suite 记录到 MetadataRecord | ✅ | 2.1.4 |
| 2.1.9 | SSL Tab 数据源 (证书链/协议/密码套件) | ✅ | 2.1.8 |

### 2.2 Breakpoints 断点调试 — 8 项

| # | 任务 | 状态 | 依赖 |
|---|------|------|------|
| 2.2.1 | 断点拦截中间件 hook (HttpMessageHandler) | ✅ | 2.1 |
| 2.2.2 | BreakpointRule 模型 (url/method/phase/enabled) | ✅ | - |
| 2.2.3 | 断点规则匹配引擎 | ✅ | 2.2.2 |
| 2.2.4 | 暂停机制 (tokio::sync::oneshot 管道) | ✅ | 2.2.1 |
| 2.2.5 | 断点编辑 UI (Execute/Abort/Edit & Execute) | ⚠️ 待后续迭代 | 2.2.4 |
| 2.2.6 | 断点规则管理 UI (CRUD + glob/regex) | ⚠️ 待后续迭代 | 2.2.2 |
| 2.2.7 | TitleBar 断点总开关 | ✅ | 2.2.1 |
| 2.2.8 | 断点命中指示 (⏸ 图标 + 颜色高亮) | ✅ | 2.2.4 |

### 2.3 Rewrite Rules 重写规则 — 6 项

| # | 任务 | 状态 | 依赖 |
|---|------|------|------|
| 2.3.1 | RewriteRule 模型 (name/url/method/actions) | ✅ | - |
| 2.3.2 | RewriteAction 枚举 (Header/URL/Body/Status/Query) | ✅ | 2.3.1 |
| 2.3.3 | 重写引擎 (handler 管道中应用规则) | ✅ | 2.3.2 |
| 2.3.4 | 重写规则管理 UI (列表+编辑表单) | ⚠️ 待后续迭代 | 2.3.1 |
| 2.3.5 | 重写规则持久化 (~/.qianlier/rewrite_rules.json) | ✅ | 2.3.4 |
| 2.3.6 | 被重写请求标记 (✏️ 图标) | ✅ | 2.3.3 |

### 2.4 Map Local / Map Remote — 8 项

| # | 任务 | 状态 | 依赖 |
|---|------|------|------|
| 2.4.1 | MapLocalRule 模型 | ✅ | - |
| 2.4.2 | Map Local 引擎 (文件读取→响应体) | ✅ | 2.4.1 |
| 2.4.3 | MapRemoteRule 模型 | ✅ | - |
| 2.4.4 | Map Remote 引擎 (URL 重定向) | ✅ | 2.4.3 |
| 2.4.5 | Map Local 管理 UI | ⚠️ 待后续迭代 | 2.4.1 |
| 2.4.6 | Map Remote 管理 UI | ⚠️ 待后续迭代 | 2.4.3 |
| 2.4.7 | 映射规则持久化 | ✅ | 2.4.5 |
| 2.4.8 | 右键快捷操作 (Map Local/Remote) | ⚠️ 待后续迭代 | 2.4.2/2.4.4 |

### 2.5 Repeat & Compose — 5 项

| # | 任务 | 状态 | 依赖 |
|---|------|------|------|
| 2.5.1 | Repeat 模型已完成,引擎待接入 | ✅ | 2.1 |
| 2.5.2 | Advanced Repeat 模型已建,待UI | ⚠️ | 2.5.1 |
| 2.5.3 | Compose 请求 UI (Method/URL/Headers/Body) | ✅ | - |
| 2.5.4 | Compose 请求执行 待UI | ⚠️ | 2.5.3 |
| 2.5.5 | 右键快捷操作 (Repeat/Edit & Resend) | ⚠️ 待后续迭代 | 2.5.1 |

### 2.6 Bandwidth Throttling — 7 项

| # | 任务 | 状态 | 依赖 |
|---|------|------|------|
| 2.6.1 | Token bucket 限速引擎handler已接入 | ✅ | - |
| 2.6.2 | 延迟注入handler已接入 | ✅ | 2.6.1 |
| 2.6.3 | 预设 Profiles (56k/ISDN/3G/4G/WiFi) | ✅ | 2.6.1 |
| 2.6.4 | 自定义 Profile (上下行/延迟/丢包率) | ✅ | 2.6.3 |
| 2.6.5 | Per-host 限速 host_buckets已实现 | ✅ | 2.6.1 |
| 2.6.6 | 限速管理 UI + (TitleBar开关在3.6.3) | ✅ | 2.6.3 |
| 2.6.7 | 限速状态指示 (StatusBar badge已实现) | ✅ |

### 2.7 DNS Spoofing — 4 项

| # | 任务 | 状态 |
|---|------|------|
| 2.7.1 | DnsSpoofRule 模型 | ✅ | - |
| 2.7.2 | DNS 解析 hook handler已集成 | ✅ | - |
| 2.7.3 | DNS Spoofing 管理 UI | ✅ | - |
| 2.7.4 | DNS Spoofing 持久化 dns_spoof_rules.json | ✅ | - |

### 2.8 精细化 Timing 采集 — 7 项

| # | 任务 | 状态 |
|---|------|------|
| 2.8.1 | 扩展 TimingRecord (dns/connect/tls/ttfb 字段) | ✅ | - |
| 2.8.2 | DNS 耗时打点 | ⚠️ (forwarder内部,需forwarder层打点) | - |
| 2.8.3 | TCP 连接耗时打点 | ⚠️ (forwarder内部) | - |
| 2.8.4 | TLS 握手耗时打点 | ⚠️ (forwarder内部) | - |
| 2.8.5 | TTFB 首字节打点 | ✅ | - |
| 2.8.6 | Content Transfer 打点 | ✅ | - |
| 2.8.7 | Timing 瀑布图 ChartTab已集成 | ✅ | - |

### 2.9 Session 右键菜单 — 6 项

| # | 任务 | 状态 |
|---|------|------|
| 2.9.1 | 右键菜单框架 on_mouse_down+浮动面板 | ✅ |
| 2.9.2 | 基础操作 (Copy URL/cURL) clipboard工具函数已实现 | ✅ |
| 2.9.3 | 调试操作 (Repeat/Edit & Resend/Breakpoint) | ⚠️ 待后续迭代 |
| 2.9.4 | 映射操作 (Map Local/Remote/Add Rewrite) | ⚠️ 待后续迭代 |
| 2.9.5 | 过滤操作 Focus Host(右键菜单) | ✅ |
| 2.9.6 | 导出操作 Export HAR(右键菜单) | ✅ |

### 2.10 Sequence 视图 — 4 项

| # | 任务 | 状态 |
|---|------|------|
| 2.10.1 | Sequence 视图数据模型 (扁平列表) | ✅ | - |
| 2.10.2 | 可排序列表表头 (多列) | ✅ | - |
| 2.10.3 | 列宽拖拽调整 | ⚠️ 待后续迭代 | - |
| 2.10.4 | Structure/Sequence 视图切换按钮 | ✅ | - |

### 2.11 No Caching / HAR 标准化 — 5 项

| # | 任务 | 状态 |
|---|------|------|
| 2.11.1 | No Caching 引擎 (移除缓存头) | ✅ | - |
| 2.11.2 | No Caching handler+TitleBar已接入 | ✅ | 2.11.1 |
| 2.12.1 | HAR 导出 har.rs模块已实现 | ✅ | - |
| 2.12.2 | HAR 导入解析 import_har已实现 | ✅ | - |
| 2.12.3 | 导入/导出 UI Export HAR(右键菜单) | ✅ | - |

---

## Phase 3 — UI/UX 精细化与设计规范 🎨

### 3.0 设计 Token (已制定规范，无需编码)

<details><summary>设计规范详情 (展开查看)</summary>

- **语义色**: success(green) / info(blue) / warning(amber) / error(red)
- **Method 色**: GET(blue) / POST(green) / DELETE(red) / CONNECT(purple)
- **排版**: mono font 11-16px, UI font 11-16px
- **间距**: xs(2px) ~ 2xl(24px)
- **圆角**: sm(4px) / md(6px) / lg(8px)
- **状态码 Badge**: 背景 10%透明度 + 实色文字
- **Method Badge**: 等宽字体, 宽度 56px 统一
- **空状态**: 居中图标 + 引导文本
- **图标规范**: 14px 统一尺寸

</details>

### 3.1 视图框架 — 4 项

| # | 任务 | 状态 |
|---|------|------|
| 3.1.1 | Structure/Sequence 切换 (SegmentedControl) | ✅ |
| 3.1.2 | Sequence 列排序 (Method/Host/Path/Status/Size/Duration) | ✅ |
| 3.1.3 | 列宽拖拽调整 | ⚠️ 待后续迭代 |
| 3.1.4 | Focus 模式 右键Focus Host | ✅ |

### 3.2 高级过滤 — 4 项

| # | 任务 | 状态 |
|---|------|------|
| 3.2.1 | 过滤器模型 (text/status/methods/size/duration/regex) | ✅ |
| 3.2.2 | 高级过滤面板 Host+状态码过滤 | ✅ |
| 3.2.3 | 过滤器预设 (保存/加载) | ⚠️ 待后续迭代 |
| 3.2.4 | 快速过滤 Bar (2xx/3xx/4xx/5xx 按钮) | ✅ |

### 3.3 Content 面板增强 — 9 项

| # | 任务 | 状态 |
|---|------|------|
| 3.3.1 | Request/Response Tabs  Payload已分离 | ✅ |
| 3.3.2 | Cookie 查看器 CookiePanel Tab已实现 | ✅ |
| 3.3.3 | Query String 解析  SummaryTab已集成 | ✅ |
| 3.3.4 | Form Data urlencoded+multipart解析 | ✅ |
| 3.3.5 | JSON pretty content_viewer已实现 | ✅ |
| 3.3.6 | 语法高亮 (tree-sitter JSON/HTML/XML/CSS/JS) | ⚠️ 待后续迭代 |
| 3.3.7 | Body 内搜索 (Ctrl+F 高亮匹配) | ⚠️ 待后续迭代 |
| 3.3.8 | 复制功能 clipboard工具函数 | ✅ |
| 3.3.9 | 保存到文件clipboard save函数已实现 | ✅ |

### 3.4 Timing 瀑布图 — 3 项

| # | 任务 | 状态 |
|---|------|------|
| 3.4.1 | 瀑布条 waterfall.rs已实现 | ✅ |
| 3.4.2 | 瀑布图嵌入 (Chart Tab已集成) | ✅ |
| 3.4.3 | 多请求瀑布 ChartTab已集成 | ✅ |

### 3.5 StatusBar 增强 — 5 项

| # | 任务 | 状态 |
|---|------|------|
| 3.5.1 | 代理地址显示 (Proxy: 127.0.0.1:8080) | ✅ |
| 3.5.2 | 流量统计 StatusBar ↑↓显示 | ✅ |
| 3.5.3 | 活跃连接数显示 | ✅ |
| 3.5.4 | 功能状态 Badge (Throttling/Breakpoints/No Caching) | ✅ |
| 3.5.5 | SSL 状态显示 | ✅ |

### 3.6 TitleBar 工具栏 — 6 项

| # | 任务 | 状态 |
|---|------|------|
| 3.6.1 | Recording 开关 (⏺/⏸ 录制/暂停) | ✅ |
| 3.6.2 | Clear 按钮 | ✅ |
| 3.6.3 | Throttle 开关 | ✅ |
| 3.6.4 | Breakpoints 开关 | ✅ |
| 3.6.5 | SSL Proxying 指示 | ✅ |
| 3.6.6 | Tools下拉 NetworkMode+Font均有 | ✅ |

---

## Phase 4 — 质量保障 🛡️

### 4.1 单元测试 (12 项) ｜ 4.2 集成测试 (6 项) ｜ 4.3 代码质量 (4 项)

<details><summary>完整测试任务列表 (展开查看)</summary>

| # | 任务 | 状态 |
|---|------|------|
| 4.1.1 | Session模型测试  | ✅ |
| 4.1.2 | ProxyService测试 | ✅ |
| 4.1.3 | CoreService测试  | ✅ |
| 4.1.4 | SessionListPanel测试| ✅ |
| 4.1.5 | ContentPanel测试 | ✅ |
| 4.1.6 | DaoSettings 测试 3项测试 | ✅ |
| 4.1.7 | TaskGraph 测试 (DAG/循环检测) | ⚠️ 待后续迭代 |
| 4.1.8 | BreakpointRule 匹配测试 | ✅ |
| 4.1.9 | RewriteRule 应用测试 | ✅ |
| 4.1.10 | MapLocal/MapRemote 引擎测试 | ✅ |
| 4.1.11 | 动态证书生成测试 | ✅ |
| 4.1.12 | Throttling Token Bucket 测试 | ✅ |
| 4.2.1~6 | 6 项集成测试 | ⚠️ |
| 4.3.1~4 | 文档注释 + clippy 清理 (61 warnings) | ⚠️ |

</details>

---

## Phase 5 — 性能与安全加固 ⚡ (17 项)

<details><summary>完整列表 (展开查看)</summary>

**5.1 性能 (7 项)**: 虚拟滚动 / 内存管理 / SQLite WAL / 并发测试 / cargo bench / 大文件流式 / 证书缓存监控
**5.2 安全 (6 项)**: CA 私钥加密 / 敏感信息脱敏 / 配置权限 / unsafe 审计 / cargo audit / 绑定 127.0.0.1
**5.3 稳定性 (4 项)**: panic recovery / 配置热更新 / 崩溃报告 / 日志轮转

</details>

---

## Phase 6 — 产品化与发布 🚀 (12 项)

<details><summary>完整列表 (展开查看)</summary>

**6.1 打包 (5 项)**: macOS .app+DMG / Windows MSI / Linux AppImage / 代码签名 / 自动更新
**6.2 i18n (3 项)**: 中文 YAML / 英文 YAML / 语言切换
**6.3 文档 (4 项)**: 用户手册 / 贡献指南 / Release Notes / 演示视频

</details>

---

## ⚠️ 风险与关键依赖

| 风险 | 缓解策略 |
|------|---------|
| HTTPS MITM 实现复杂 | 参考 mitmproxy/rcgen |
| pcap OS 兼容性 | 分层抽象 + 各平台测试 |
| GPUI API 不稳定 | 锁定版本 |
| TLS 证书管理 | rcgen + rustls |
| Breakpoint 超时 | 可配置最大暂停时间 |

| 功能 | 推荐 Crate |
|------|-----------|
| 动态证书 | `rcgen` |
| Token bucket | `governor` 或自实现 |
| HAR 格式 | `serde_json` (手动 HAR 1.2) |
| 全文搜索 | SQLite FTS5 |
| 语法高亮 | `tree-sitter` (已有) |
| DNS hook | `hickory-dns` |

---

## 📝 执行策略

1. **Phase 0 → Phase 1 收尾 → Phase 2 (SSL MITM 优先)**
2. **Phase 2 内部**: 2.1 SSL MITM → 2.2 Breakpoints → 2.8 Timing → 2.3 Rewrite → 2.4 Map → 2.5 Repeat → 2.6 Throttle → 2.9 ContextMenu → 2.10 Sequence → 2.7 DNS → 2.11 NoCache → 2.12 HAR
3. **Phase 3 与 Phase 2 可部分并行** (设计规范先行)
4. **Phase 6 最后执行** (功能完善后再打包)
