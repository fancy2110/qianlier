# Qianlier 完整技术实施方案

> 基于 `design-review.html` 视觉原型 + `docs/qianlier-technical-design.md` 技术设计文档

---

## 一、模块拆解

系统拆解为 **6 个独立模块**，每个模块可独立开发、独立验证：

| 模块 | 名称 | 范围 | 当前状态 |
|------|------|------|---------|
| A | **Service 可靠性** | 启动/停止/配置同步的错误传播与状态一致性 | 部分实现 |
| B | **数据架构优化** | 流量摄入解耦、选择权归一、过滤模型、Tree 标识 | 部分实现 |
| C | **PCAP 捕获质量** | 数据包解析、非代理记录详情 | 占位 |
| D | **安全与用户反馈** | 敏感数据脱敏、剪贴板/重放/HAR 结果可见 | 未实现 |
| E | **视觉对齐** | UI 与 design-review.html 的像素级对齐 | 大部分已完成 |
| F | **基础设施** | 持久化策略、广播滞后诊断、自动化测试 | 未实现 |

---

## 二、模块技术设计方案

### 模块 A：Service 可靠性

**目标**：确保启动失败、停止挂死、配置变更对用户可见且状态一致。

**当前问题**：
- `Service::connect_inner` 记录启动错误但不返回，`is_active` 仍设为 true
- PCAP 捕获循环不检查 `capture_running` 标志
- 设置变更后无重启/重配置策略

**技术方案**：

1. **启动结果传播**：
   - 修改 `Service::connect_inner` 返回 `anyhow::Result<()>`
   - `is_active = true` 仅在 `agent.start()` 成功后设置
   - 失败时将错误存入 `Service.last_error: Option<String>`
   - `ToolBar` 和 `StatusBar` 通过 `cx.observe_global::<Service>` 展示失败状态

2. **PCAP 停止语义**：
   - 通过 `Arc<AtomicBool>` 作为取消标志传入捕获循环
   - 每次 `next_packet()` 调用后检查取消标志
   - 使用 pcap timeout（如 500ms）避免 `next_packet()` 无限阻塞
   - `stop()` 设置标志后等待线程 join（带超时）

3. **配置同步**：
   - 在 `DaoSettings` 上实现 `observe_global`
   - `Service` 订阅配置变更，根据设置类型决定是否重启 agent
   - 端口变更 → 重启代理；过滤规则变更 → 热更新 agent filter
   - 显示"需重启"标志对于不可热更新的设置

---

### 模块 B：数据架构优化

**目标**：流量摄入与 UI 生命周期解耦，选择权归一，过滤逻辑可测试。

**当前问题**：
- 流量摄入在 `TrafficPanel::new` 的 `cx.spawn` 中启动（view-scoped）
- `selected_record` 在 `TrafficPanel` 和 `TrafficStore` 中重复维护
- 过滤逻辑散落在 `rebuild_items` 中，无纯函数可测试
- Tree 模式叶节点 ID 基于过滤后的 vector 索引，不稳定

**技术方案**：

1. **摄入解耦**：
   - 在 `Service` 或 `TrafficStore` 初始化时启动独立的摄入任务
   - 摄入任务订阅 `Service` 的 `broadcast::Receiver<TrafficRecord>`
   - 将记录写入 `TrafficStore::add_traffic_record()`
   - 移除 `TrafficPanel` 中的摄入 `traffic_task`
   - 验证：不构造 `TrafficPanel`，确认 `TrafficStore` 仍接收记录

2. **选择权归一**：
   - 选定 `TrafficPanel.selected_record` 为权威选择源
   - 从 `TrafficStore` 移除 `selected_index` 字段
   - `ContentPanel.record` 改为仅通过事件接收
   - 确保 List/Tree 视图切换时保持选择

3. **过滤模型**：
   - 引入 `TrafficFilter` 结构体，包含 status/TLS/host 字段
   - 实现 `TrafficFilter::matches(&TrafficRecord) -> bool` 纯函数
   - List 和 Tree 视图共用一个过滤后的记录列表
   - 添加单元测试覆盖各过滤条件

4. **Tree 标识修复**：
   - 叶节点使用 `proxy::TrafficRecord.id`（UUID）而非向量索引
   - 存储 `id_to_record: HashMap<String, usize>` 映射
   - Tree 选择时通过 UUID 反查记录位置

---

### 模块 C：PCAP 捕获质量

**目标**：PCAP 模式产生有意义的记录，非代理记录详情可查看。

**当前问题**：
- PCAP 记录 `source`/`destination`/`protocol` 字段为空占位
- 非代理记录（PCAP/VPN）在各 Detail Tab 中显示空白 HTTP 字段

**技术方案**：

1. **数据包解析**：
   - 引入 `pnet` 或 `etherparse` crate 解析以太网/IP/TCP/UDP 层
   - 提取源/目标 IP、端口、协议、传输层载荷大小
   - 填充 `RawTraffic` 的所有字段
   - 解析失败时记录日志但不中断捕获

2. **非代理记录详情**：
   - `OverviewPanel` 检测 `TrafficRecord::Pcap`/`Vpn` 变体
   - 展示 source、destination、protocol、timestamp、size 及 raw metadata 表
   - Request/Response/Headers Tab 在非代理记录时显示 "No HTTP data available for non-proxy traffic"
   - 不 panic、不显示空白

---

### 模块 D：安全与用户反馈

**目标**：默认脱敏敏感数据，用户操作结果可见。

**当前问题**：
- Authorization/Cookie/Set-Cookie/password/token 等头部未脱敏
- 剪贴板/HAR/Replay 操作静默忽略失败
- HAR 导出无红化处理
- Copy as cURL 可能包含敏感头部

**技术方案**：

1. **敏感数据脱敏**：
   - 在 `util` crate 中实现 `redact_header(key: &str, value: &str) -> String`
   - 匹配敏感 key：`authorization`, `cookie`, `set-cookie`, `password`, `token`, `secret`
   - 脱敏策略：保留前 4 字符 + `...`（如 `Bearer eyJh...`）
   - 应用于 Overview、Request、Response、Headers 卡片的 header 展示
   - HAR 导出和 Copy cURL 应用相同的脱敏逻辑

2. **用户反馈**：
   - `clipboard::copy_url` 和 `copy_as_curl` 返回 `Result<()>`
   - 使用 GPUI notification 层展示成功/失败
   - Replay 按钮：若 proxy::repeat 可用则调用，否则显示 "Replay not yet supported"
   - HAR 导出：选择可预测的应用导出路径（如 `paths::config_dir()/exports/`）

---

### 模块 E：视觉对齐

**目标**：GPUI 实现与 `design-review.html` 的像素级对齐。

**已完成项**（通过 `ui-redesign-align` + `session-panel-align` spec）：
- ✅ Title Bar 简化（标题 + 齿轮）
- ✅ Toolbar 独立层（状态指示器、Start/Pause/Clear、模式选择器、搜索）
- ✅ Tab 重命名（8 tabs: Overview/Request/Response/Headers/Cookies/SSL/Timing/Notes）
- ✅ Overview Grid 重构（General/Timing/Headers/Body 卡片）
- ✅ Content Header 紧凑布局（方法标签 + URL + 状态 + TLS + 耗时 + Copy cURL/Replay）
- ✅ Status Bar 简化
- ✅ Sidebar 过滤芯片 + footer
- ✅ List View 双行紧凑会话项布局
- ✅ Tree View 路径逐级聚合 + 样式对齐

**剩余项**：
- ViewToggle 样式：需对齐 design 中的 `☰ List` / `🌳 Tree` 带图标的 segmented 按钮
- Tree 模式默认初始视图（design 中 Tree 可见、List 隐藏）
- 极小窗口（480×320）下的文本截断验证

---

### 模块 F：基础设施

**目标**：持久化策略明确，系统诊断可见，核心交互有回归保护。

**技术方案**：

1. **持久化策略**：
   - 当前摘要持久化作为默认行为保持不变
   - 添加 `DaoSettings.full_persistence: bool` 标志（默认 false）
   - 若启用：body 单独存储（SQLite BLOB 或文件系统），应用大小上限
   - 文档化保留策略和脱敏行为

2. **广播滞后诊断**：
   - 在接收端处理 `broadcast::error::RecvError::Lagged(n)` 
   - 递增 `TrafficStore.dropped_events: AtomicU64`
   - Status Bar 展示丢失计数（如 "⚠ 12 dropped"）

3. **自动化回归**：
   - 为 `TrafficFilter::matches` 添加纯函数单元测试
   - 为 `build_items_from_records` 添加 Tree 构建单元测试
   - 使用 `./script/clippy` 作为 CI 检查
   - `design-review.html` 作为人工评审对照物，非自动化真值源

---

## 三、任务拆解

### 模块 A：Service 可靠性

- [ ] **Task A1**: Service Start Result Propagation
  - [ ] `Service::connect_inner` 返回 `anyhow::Result<()>`
  - [ ] `is_active = true` 仅在成功时设置
  - [ ] 存储 `last_error: Option<String>` 用于 UI
  - [ ] Toolbar/StatusBar 通过 `observe_global::<Service>` 展示失败状态
  - [ ] 验证：占用端口启动 → 确认不显示 Running → 确认错误可见

- [ ] **Task A2**: PCAP Stop Semantics
  - [ ] 引入 `Arc<AtomicBool>` 取消标志
  - [ ] 捕获循环每次迭代检查标志
  - [ ] pcap timeout 设为 500ms
  - [ ] `stop()` 等待线程 join（带超时）
  - [ ] 验证：反复启动/停止不挂死

- [ ] **Task A3**: Settings to Runtime Sync
  - [ ] `Service` 订阅 `DaoSettings` 变更
  - [ ] 端口变更 → 重启 agent
  - [ ] 过滤规则变更 → 热更新
  - [ ] 不可热更新项显示 "需重启"
  - [ ] 验证：运行中修改端口 → 确认重启策略执行

### 模块 B：数据架构优化

- [ ] **Task B1**: Move Ingestion out of TrafficPanel
  - [ ] 在 Service/Store 初始化时创建摄入任务
  - [ ] 从 TrafficPanel 移除 `_traffic_task`
  - [ ] 验证：不挂载 TrafficPanel → Store 仍收记录 → 无重复

- [ ] **Task B2**: Normalize Selection Ownership
  - [ ] 选择 `TrafficPanel.selected_record` 为权威
  - [ ] 移除 `TrafficStore.selected_index`
  - [ ] 确保 List/Tree 切换保持选择
  - [ ] 验证：List 选择 → 切 Tree → 选同一记录 → 清空记录 → 选择清除

- [ ] **Task B3**: Filter Model Consolidation
  - [ ] 引入 `TrafficFilter` 结构体
  - [ ] 实现 `TrafficFilter::matches()` 纯函数
  - [ ] List 和 Tree 共用过滤列表
  - [ ] 单元测试：All/2xx/3xx/4xx/5xx/HTTPS/host search

- [ ] **Task B4**: Tree Identity Fix
  - [ ] 叶节点使用 `TrafficRecord.id`（UUID）
  - [ ] 构建 `id_to_index` 查找表
  - [ ] Tree 选择通过 UUID 反查
  - [ ] 验证：过滤 → 选择叶 → 移除过滤 → 确认选择仍指向同一记录

### 模块 C：PCAP 捕获质量

- [ ] **Task C1**: PCAP Record Parsing
  - [ ] 引入 `etherparse` 或 `pnet` crate
  - [ ] 解析 Ethernet/IP/TCP/UDP 层
  - [ ] 填充 source、destination、protocol、size、metadata
  - [ ] 验证：捕获 TCP/UDP → 确认 UI 显示 correct source/dest/protocol

- [ ] **Task C2**: Non-Proxy Detail Tabs
  - [ ] OverviewPanel 处理 PCAP/VPN 变体
  - [ ] 展示 source、dest、protocol、timestamp、size、raw metadata
  - [ ] HTTP-only Tab 显示 "No HTTP data for non-proxy traffic"
  - [ ] 验证：选 PCAP 记录 → 确认各 Tab 不 panic 不空白

### 模块 D：安全与用户反馈

- [ ] **Task D1**: Sensitive Data Redaction
  - [ ] 实现 `redact_header()` 工具函数
  - [ ] 应用到 Overview、Request、Response、Headers 展示
  - [ ] HAR 导出和 Copy cURL 同步脱敏
  - [ ] 验证：加载含 Authorization/Cookie 记录 → 确认脱敏 → 确认导出脱敏

- [ ] **Task D2**: User Feedback for Actions
  - [ ] Clipboard 函数返回 `Result`
  - [ ] 使用 GPUI notification 展示成功/失败
  - [ ] Replay 按钮显示状态或 "not yet supported"
  - [ ] HAR 导出使用固定导出路径
  - [ ] 验证：Copy URL → 成功提示 → 模拟失败 → 错误提示

### 模块 E：视觉对齐

- [ ] **Task E1**: Final Visual Polish
  - [ ] ViewToggle 使用 `☰ List` / `🌳 Tree` 带图标按钮
  - [ ] Tree 模式默认初始可见
  - [ ] 480×320 窗口下验证无文本重叠
  - [ ] 验证：对照 design-review.html 逐区对比

### 模块 F：基础设施

- [ ] **Task F1**: Persistence Policy
  - [ ] 添加 `full_persistence` 设置标志（默认 false）
  - [ ] 若启用：body 独立存储 + 大小限制
  - [ ] 文档化行为
  - [ ] 验证：捕获 → 重启 → 确认摘要加载 → 确认 body 不持久化（默认）

- [ ] **Task F2**: Broadcast Lag Diagnostics
  - [ ] 处理 `RecvError::Lagged(n)`
  - [ ] 递增 `dropped_events` 计数器
  - [ ] Status Bar 展示丢失计数
  - [ ] 验证：高流量 → 模拟滞后 → 确认计数递增

- [ ] **Task F3**: Automated Regression Guards
  - [ ] `TrafficFilter::matches` 单元测试
  - [ ] `build_items_from_records` Tree 构建测试
  - [ ] `./script/clippy` 加入检查流
  - [ ] 验证：`cargo test` 通过 → `./script/clippy` 通过
