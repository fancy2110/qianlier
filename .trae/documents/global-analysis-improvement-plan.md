# Qianlier 项目全局分析报告与改进计划

---

## 一、项目概览

**Qianlier** 是一个用 Rust 编写的 HTTP/HTTPS 代理调试与流量分析桌面应用，基于 GPUI v0.2.2 GUI 框架构建，功能定位类似于 Charles/Fiddler。支持 HTTP/HTTPS 代理、pcap 抓包、VPN 三种网络模式，具备完整的流量捕获、记录、分析、存储和可视化能力。

### 技术栈

| 层面 | 技术 |
|------|------|
| 语言 | Rust (edition 2024) |
| GUI | GPUI (Zed 编辑器框架) v0.2.2 |
| 组件库 | gpui-component v0.5.1 |
| 异步运行时 | tokio |
| HTTP 代理 | hyper + rustls |
| 数据存储 | SQLite (rusqlite) |
| 网络抓包 | pcap |
| 反向代理库 | rpxy-lib (已废弃，功能已迁移到 crates/proxy) |

### 项目规模

| 指标 | 数量 |
|------|------|
| Workspace 成员 | 22 个 crate |
| crates/ 目录 crate | 20 个 |
| app/ 目录 crate | 2 个 (qianlier, actions) |
| app/qianlier/src 总文件数 | 42 个 .rs 文件 |
| crates/proxy/src 总模块数 | 34 个模块 |
| 总代码量 (估算) | ~30,000 行 |

---

## 二、代码结构分析

### 2.1 整体分层架构

```
┌─────────────────────────────────────────────────────────┐
│  app/qianlier  (桌面应用层)                              │
│  ┌──────────┬──────────┬──────────────────────────────┐ │
│  │  model/  │ service/ │      ui/                     │ │
│  │ (数据)   │ (业务)   │  content/  settings/  ...    │ │
│  └──────────┴──────────┴──────────────────────────────┘ │
│  home.rs, title_bar.rs, status_bar.rs, boot_tasks.rs   │
├─────────────────────────────────────────────────────────┤
│  crates/proxy  (代理核心库)                              │
│  server / handler / body / record / storage / metrics   │
│  ca / cache / filter / forwarder / rewrite / throttle   │
│  har / mock / repeat / dns_spoof / reverse_proxy  ...   │
├─────────────────────────────────────────────────────────┤
│  基础设施 crates (20+)                                    │
│  settings / fs / rope / text / sum_tree / git / net     │
│  util / paths / clock / icons / fsevent / crashes ...   │
└─────────────────────────────────────────────────────────┘
```

**评价**：分层架构清晰。`crates/` 目录下的 crate 大部分继承自 Zed 编辑器项目，提供了成熟的文件系统、文本编辑、设置管理、Git 等基础设施。`crates/proxy` 是核心业务逻辑，功能模块拆分细致（34 个模块），每个功能都是独立模块。`app/qianlier` 作为 UI 层职责明确。

### 2.2 Crate 依赖关系

```
app/qianlier ──► proxy ──────► hyper, rustls, rusqlite, tokio
   │              │
   ├──► settings ──► settings_json, settings_macros
   │                  └──► fs ──► fsevent, git ──► askpass ──► net
   ├──► task_graph
   ├──► actions
   ├──► util
   └──► gpui, gpui-component (外部)
```

**评价**：依赖方向正确（上层依赖下层），无循环依赖。`proxy` crate 内聚性高，对外暴露清晰的公开 API。

### 2.3 模块划分评价

| 维度 | 评分 | 说明 |
|------|------|------|
| 职责划分 | ⭐⭐⭐⭐⭐ | model/service/ui 分层明确，proxy 内 34 个子模块按功能拆分 |
| 接口设计 | ⭐⭐⭐⭐ | NetAgent trait + inventory 插件注册机制设计优雅 |
| 启动流程 | ⭐⭐⭐⭐⭐ | task_graph 的 DAG 拓扑排序启动优雅，支持并行/串行 |
| 代码复用 | ⭐⭐⭐⭐ | Rc 共享 TrafficRecord，避免跨面板重复拷贝 |

---

## 三、功能模块详情

### 3.1 Proxy Core 功能矩阵

| 功能 | 模块 | 实现状态 | 评价 |
|------|------|---------|------|
| HTTP/HTTPS 代理 | server, handler | ✅ 完整 | 支持 HTTP/1.1，HTTPS 中间人解密 |
| HTTP/3 (QUIC) | h3_server | ✅ 基本 | 基于 quinn + h3-quinn |
| 流量记录 | record | ✅ 完整 | 丰富的结构体，支持 JSON 序列化 |
| SQLite 持久化 | storage | ✅ 完整 | 动态 SQL 查询，参数化防注入 |
| 请求/响应重写 | rewrite | ✅ 完整 | 基于规则引擎 |
| 断点调试 | breakpoint | ✅ 完整 | 请求/响应阶段中断 |
| Mock 响应 | mock | ✅ 完整 | 返回模拟数据 |
| DNS 欺骗 | dns_spoof | ✅ 完整 | 规则匹配 |
| 限速 | throttle | ✅ 完整 | 上行/下行分别限速 |
| 反向代理 | reverse_proxy | ✅ 基本 | 含健康检查、上游轮询 |
| 负载均衡 | load_balance | ✅ 完整 | 轮询/随机/权重/粘性 Cookie |
| 重复请求 | repeat | ✅ 完整 | 请求重放 |
| 响应缓存 | cache | ✅ 基本 | LRU + SHA2 缓存 |
| HAR 导入导出 | har | ✅ 完整 | 标准 HAR 格式 |
| 过滤器 | filter, filter_model | ✅ 完整 | URL/Host 黑白名单+高级过滤 |
| 瀑布图 | waterfall | ✅ 基本 | 时序分析 |
| 证书管理 | ca | ✅ 完整 | 根 CA 生成 + 动态域名证书 |

### 3.2 App UI 功能矩阵

| 功能 | 文件 | 实现状态 | 评价 |
|------|------|---------|------|
| 流量列表 | session_list_panel.rs | ✅ 完整 | 双视图(Structure/Sequence)、过滤、排序、右键菜单 |
| 请求概览 | overview_tab.rs | ✅ 完整 | Method/Status/TLS 等元信息 |
| Payload 查看 | payload_tab.rs | ✅ 完整 | Auto/Raw/Hex 模式，HTML WebView 渲染 |
| Headers 查看 | summary_tab.rs | ✅ 完整 | 请求/响应 Headers + Query Parameters |
| SSL 信息 | ssl_tab.rs | ✅ 完整 | TLS 版本、密码套件、证书详述 |
| Cookie 查看 | cookie_tab.rs | ✅ 完整 | Request + Set-Cookie 解析 |
| 时间线 | chart_tab.rs | ✅ 基本 | 瀑布图 + 阶段分解 |
| 笔记 | notes_tab.rs | ⚠️ 占位 | 仅显示 "Notes will be available here" |
| 设置 | settings/ | ✅ 完整 | 通用、代理、更新、关于 |
| DNS 欺骗 | dns_spoof_panel.rs | ✅ 完整 | 规则管理 |
| Pcap 抓包 | service/pcap.rs | ✅ 基本 | 实时/离线抓包 |
| VPN 模式 | service/vpn.rs | ⚠️ 占位 | 仅标记 running=true |

### 3.3 数据流

```
网络流量
  → proxy::server (HTTP/HTTPS/CONNECT)
    → proxy::handler (管线处理: 断点→重写→DNS→转发→限速→捕获)
      → Arc<HttpMessageHandler>
        → mpsc::UnboundedSender<TrafficRecord>
          → proxy::storage (SQLite 持久化)
          → broadcast::Sender → Service 桥接
            → TrafficStore::add_traffic_record()
              → cx.observe_global → TrafficPanel 重绘
                → TrafficPanelEvent::Selected(Rc<TrafficRecord>)
                  → ContentPanel → 7 个 Tab 面板
```

---

## 四、代码可维护性评估

### 4.1 问题清单

| # | 严重度 | 问题 | 位置 | 说明 |
|---|--------|------|------|------|
| M1 | 🔴 高 | `std::sync::Mutex` 在异步上下文中毒风险 | [handler.rs:L63-347](file:///Users/xiaocy/Documents/fancy2110/Qianlier/crates/proxy/src/handler.rs#L63) | 每个请求获取 6 次 `Mutex` 锁并使用 `unwrap()`，若 Mutex 毒化则整个代理崩溃 |
| M2 | 🔴 高 | `Rc` 在全局状态中非 `Send` | [traffic.rs:L211](file:///Users/xiaocy/Documents/fancy2110/Qianlier/app/qianlier/src/model/traffic.rs#L211) | `TrafficStore.records: Vec<Rc<TrafficRecord>>` 实现 `Global` trait 但 `Rc` 不是 `Send`，限制跨线程使用 |
| M3 | 🟡 中 | `config.rs` 重复 `#[derive(Default)]` | [config.rs:L6-7](file:///Users/xiaocy/Documents/fancy2110/Qianlier/crates/proxy/src/config.rs#L6-L7), [L345-346](file:///Users/xiaocy/Documents/fancy2110/Qianlier/crates/proxy/src/config.rs#L345-L346) | 语法冗余，虽然 Rust 编译器允许，但影响可读性 |
| M4 | 🟡 中 | `StorageConfig.max_records` 未落地 | [config.rs:L198-207](file:///Users/xiaocy/Documents/fancy2110/Qianlier/crates/proxy/src/config.rs#L198-L207) | 字段定义了但存储层无对应的清理逻辑 |
| M5 | 🟡 中 | `anyhow` 依赖未使用 | [Cargo.toml](file:///Users/xiaocy/Documents/fancy2110/Qianlier/crates/proxy/Cargo.toml) | proxy crate 声明依赖 `anyhow` 但代码中未使用 |
| M6 | 🟡 中 | Service 线程桥接累积 | [service/mod.rs:L149-165](file:///Users/xiaocy/Documents/fancy2110/Qianlier/app/qianlier/src/service/mod.rs#L149-L165) | 每次连接创建 2 个 `std::thread::spawn`，频繁重连会累积线程 |
| M7 | 🟡 中 | 硬编码文件路径 | [themes.rs:L7](file:///Users/xiaocy/Documents/fancy2110/Qianlier/app/qianlier/src/themes.rs#L7) | `const STATE_FILE: &str = "target/state.json"` 工作目录敏感 |
| M8 | 🟡 中 | `TrafficPanel` 体积过大 | [session_list_panel.rs](file:///Users/xiaocy/Documents/fancy2110/Qianlier/app/qianlier/src/ui/session_list_panel.rs) | 777 行单一文件，包含多种渲染视图 |
| M9 | 🟢 低 | `ContentPanel.set_record()` 冗余分发 | [content/mod.rs:L92-109](file:///Users/xiaocy/Documents/fancy2110/Qianlier/app/qianlier/src/ui/content/mod.rs#L92-L109) | 每次选中都向 7 个面板分发，即使用户只看一个 Tab |
| M10 | 🟢 低 | 重复 `#[derive]` 风格不统一 | 多处 | 部分 struct 使用 `#[derive(Debug, Clone, Serialize, Deserialize)]` 分多行，部分一行写多个 |
| M11 | 🟢 低 | `http_request_content.rs` 占位未清理 | [http_request_content.rs](file:///Users/xiaocy/Documents/fancy2110/Qianlier/app/qianlier/src/ui/content/http_request_content.rs) | 仅渲染 "hello, world"，无实际功能 |
| M12 | 🟢 低 | 日志级别过于宽松 | [log.rs](file:///Users/xiaocy/Documents/fancy2110/Qianlier/app/qianlier/src/log.rs) | `unwrap_or(tracing::Level::TRACE)` 生产环境输出过量 |

### 4.2 架构亮点

- ✅ **NetAgent trait + inventory 插件注册**：优雅的多模式支持
- ✅ **task_graph DAG 启动**：声明式依赖管理，支持并行
- ✅ **broadcast::channel 发布订阅**：数据生产与消费解耦
- ✅ **Global trait 全局状态管理**：`AppState` / `TrafficStore` / `Service` / `DaoSettings`
- ✅ **EventEmitter + cx.subscribe**：组件间松耦合事件通信
- ✅ **34 个 proxy 子模块**：功能高度模块化，职责清晰

---

## 五、性能评估

### 5.1 问题清单

| # | 严重度 | 问题 | 位置 | 影响 |
|---|--------|------|------|------|
| P1 | 🔴 高 | `mpsc::unbounded_channel` 导致无界内存增长 | [server.rs:L58](file:///Users/xiaocy/Documents/fancy2110/Qianlier/crates/proxy/src/server.rs#L58) | 消费者慢时可致 OOM |
| P2 | 🔴 高 | `records.insert(0, ...)` O(n) 头部插入 | [traffic.rs:L317](file:///Users/xiaocy/Documents/fancy2110/Qianlier/app/qianlier/src/model/traffic.rs#L317) | 5000 条记录时每条新记录需移动全部元素 |
| P3 | 🔴 高 | body 捕获双重/三重内存分配 | [handler.rs:L410-416](file:///Users/xiaocy/Documents/fancy2110/Qianlier/crates/proxy/src/handler.rs#L410-L416) | 1MB body 会分配 3 次完整副本 |
| P4 | 🟡 中 | 单 SQLite 连接瓶颈 | [storage.rs:L10](file:///Users/xiaocy/Documents/fancy2110/Qianlier/crates/proxy/src/storage.rs#L10) | tokio::sync::Mutex + 单连接 = 序列化所有 DB 操作 |
| P5 | 🟡 中 | `rebuild_items` 在 UI 线程同步执行 O(n log n) | [session_list_panel.rs:L422-447](file:///Users/xiaocy/Documents/fancy2110/Qianlier/app/qianlier/src/ui/session_list_panel.rs#L422-L447) | 5000 条记录排序 + 过滤 + clone 可能卡 UI |
| P6 | 🟡 中 | `std::thread::spawn` + `block_on` 桥接 | [service/mod.rs:L150](file:///Users/xiaocy/Documents/fancy2110/Qianlier/app/qianlier/src/service/mod.rs#L150) | 每条连接创建专用线程，线程累积 |
| P7 | 🟡 中 | WebView 创建在渲染路径同步执行 | [payload_tab.rs:L164-169](file:///Users/xiaocy/Documents/fancy2110/Qianlier/app/qianlier/src/ui/content/payload_tab.rs#L164-L169) | 创建 WebView 可能卡顿数十到数百毫秒 |
| P8 | 🟡 中 | 定时器循环无退出机制 | [reverse_proxy.rs:L106](file:///Users/xiaocy/Documents/fancy2110/Qianlier/crates/proxy/src/reverse_proxy.rs#L106) | 永不退出的健康检查 loop |
| P9 | 🟢 低 | headers 重复 clone | [handler.rs:L212,296](file:///Users/xiaocy/Documents/fancy2110/Qianlier/crates/proxy/src/handler.rs#L212) | 每个请求克隆 HeaderMap 两次 |
| P10 | 🟢 低 | TrafficPanel 数据三重副本 | [session_list_panel.rs:L82-93](file:///Users/xiaocy/Documents/fancy2110/Qianlier/app/qianlier/src/ui/session_list_panel.rs#L82-L93) | 初始化时 to_vec() 3 次 |
| P11 | 🟢 低 | broadcast channel 容量小 | [service/mod.rs:L45](file:///Users/xiaocy/Documents/fancy2110/Qianlier/app/qianlier/src/service/mod.rs#L45) | 流量记录仅 64 容量，高流量下可能丢数据 |
| P12 | 🟢 低 | `method().clone()` 不必要 | [handler.rs:L207](file:///Users/xiaocy/Documents/fancy2110/Qianlier/crates/proxy/src/handler.rs#L207) | `http::Method` 是 `Copy` 类型 |

---

## 六、改进计划

### 6.1 第一阶段：高危问题修复（预计 2-3 天）

| 优先级 | 任务 | 说明 |
|--------|------|------|
| P0.1 | 替换 `mpsc::unbounded_channel` 为有界 channel | 使用 `mpsc::channel(4096)` 或 `tokio::sync::mpsc::channel` 设置合理容量，防止无界内存增长 |
| P0.2 | Mutex lock 错误处理 | 将 `std::sync::Mutex` 的 `.lock().unwrap()` 替换为 `.lock().map_err(|e| ProxyError::Internal(e.to_string()))?` |
| P0.3 | `records.insert(0, ...)` 改为 `VecDeque` | 使用 `VecDeque::push_front()` O(1) 插入，替代 O(n) 的 `Vec::insert(0, ...)` |
| P0.4 | `Rc` → `Arc` 迁移 | 将 `TrafficStore.records: Vec<Rc<TrafficRecord>>` 改为 `Vec<Arc<TrafficRecord>>`，消除 `Send` 安全隐患 |

### 6.2 第二阶段：性能优化（预计 2-3 天）

| 优先级 | 任务 | 说明 |
|--------|------|------|
| P1.1 | body 捕获减少内存分配 | 使用 `Bytes::slice()` 零拷贝截断替代 `to_vec()` + 再次分配 |
| P1.2 | `rebuild_items` 去抖动 | 添加防抖逻辑，连续过滤操作合并为一次重建 |
| P1.3 | WebView 延迟创建 | 使用 `cx.spawn` 异步创建 WebView，避免阻塞 UI 渲染 |
| P1.4 | SQLite 批量写入 | 使用事务批量 `INSERT`，减少锁竞争 |

### 6.3 第三阶段：可维护性改进（预计 2-3 天）

| 优先级 | 任务 | 说明 |
|--------|------|------|
| P2.1 | Service 线程管理重构 | 使用统一的 tokio runtime 管理所有转发任务，避免线程累积 |
| P2.2 | `TrafficPanel` 拆分 | 将 777 行的 `session_list_panel.rs` 拆分为 StructureView / SequenceView / FilterBar 独立组件 |
| P2.3 | 清理冗余代码 | 删除未使用的 `anyhow` 依赖、`http_request_content.rs` 占位文件 |
| P2.4 | `config.rs` 重复 derive 修复 | 合并为 `#[derive(Debug, Clone, Default)]` |
| P2.5 | `StorageConfig.max_records` 落地 | 在存储层添加定时清理逻辑 |
| P2.6 | 硬编码路径修正 | `themes.rs` 的 `target/state.json` 改为使用 `paths::config_dir()` |

### 6.4 第四阶段：功能补全（可选）

| 优先级 | 任务 | 说明 |
|--------|------|------|
| P3.1 | notes_tab 实现 | 补全笔记功能 |
| P3.2 | VPN 模式实现 | 补全 VPN 流量捕获 |
| P3.3 | Pcap 抓包 IP 解析 | 当前 source/destination 字段为空占位 |

---

## 七、总结

### 整体评分

| 维度 | 评分 | 评价 |
|------|------|------|
| 架构设计 | ⭐⭐⭐⭐⭐ | 分层清晰，模块化程度高，插件体系优雅 |
| 功能完整度 | ⭐⭐⭐⭐ | 代理核心功能完备，部分 UI 组件和 VPN 为占位 |
| 代码可维护性 | ⭐⭐⭐⭐ | 统一命名规范，但有少量冗余和未清理代码 |
| 错误处理 | ⭐⭐⭐ | 有 thiserror 体系，但大量 `unwrap()` 存在崩溃风险 |
| 性能 | ⭐⭐⭐ | 有 O(n) 插入、三重内存分配、UI 线程阻塞等问题 |
| 安全性 | ⭐⭐⭐⭐ | SQL 参数化查询，bincode 层输入验证，WebView 已做安全限制 |

### 当前状态

项目处于**功能可用的早期阶段**，代理核心功能完备且架构优良。主要短板集中在：
1. **稳定性**（Mutex 毒化崩溃风险）
2. **性能**（O(n) 插入、内存分配效率、UI 阻塞）
3. **代码清理**（少量冗余、占位代码）

建议按上述优先级分阶段推进改进，优先解决 P0 高危问题以确保生产环境的稳定性。
