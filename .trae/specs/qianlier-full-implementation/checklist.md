# Checklist

## Phase 1: 基础设施与安全基线

### Task F1: Persistence Policy
- [ ] `full_persistence` 设置标志已添加到 `DaoSettings`（默认 false）
- [ ] body 独立存储路径已实现（仅 full_persistence 启用时）
- [ ] body 大小上限已应用
- [ ] 重启后摘要记录加载正常
- [ ] 默认模式下 body 不持久化

### Task F2: Broadcast Lag Diagnostics
- [ ] `RecvError::Lagged(n)` 已被处理
- [ ] `dropped_events` 计数器在 `TrafficStore` 或 `Service` 中递增
- [ ] Status Bar 显示丢失计数（当 > 0 时）
- [ ] 高流量场景下 UI 保持响应

### Task F3: Automated Regression Guards
- [ ] `TrafficFilter::matches` 有单元测试覆盖所有过滤条件
- [ ] `build_items_from_records` 有 Tree 构建单元测试
- [ ] `cargo test` 通过
- [ ] `./script/clippy` 无新增 warning

### Task D1: Sensitive Data Redaction
- [ ] `redact_header()` 工具函数已实现
- [ ] 匹配 key: authorization, cookie, set-cookie, password, token, secret
- [ ] Overview/Request/Response/Headers 展示中敏感值已脱敏
- [ ] HAR 导出中敏感值已脱敏
- [ ] Copy cURL 中敏感头部已脱敏

## Phase 2: Service 可靠性

### Task A1: Service Start Result Propagation
- [ ] `connect_inner` 返回 `Result<()>`
- [ ] `is_active = true` 仅在成功时设置
- [ ] `last_error` 字段存储失败信息
- [ ] Toolbar/StatusBar 通过 `observe_global::<Service>` 展示失败状态
- [ ] 占用端口启动不显示 Running

### Task A2: PCAP Stop Semantics
- [ ] `Arc<AtomicBool>` 取消标志传入捕获循环
- [ ] 每次迭代检查取消标志
- [ ] pcap timeout 已设置
- [ ] 反复启动/停止不挂死

### Task A3: Settings to Runtime Sync
- [ ] `Service` 订阅 `DaoSettings` 变更
- [ ] 端口变更触发重启
- [ ] 过滤规则变更热更新
- [ ] 不可热更新项显示 "需重启" 指示

## Phase 3: 数据架构核心

### Task B1: Move Ingestion Out of TrafficPanel
- [ ] 摄入任务在 Service/Store 初始化时启动
- [ ] `TrafficPanel` 中 `_traffic_task` 已移除
- [ ] 不挂载 TrafficPanel 时 Store 仍接收记录
- [ ] 重连后无重复记录

### Task B2: Normalize Selection Ownership
- [ ] 选择权威为 `TrafficPanel.selected_record`
- [ ] `TrafficStore.selected_index` 已移除
- [ ] List/Tree 切换保持选择
- [ ] 清空记录时选择正确清除

### Task B3: Filter Model Consolidation
- [ ] `TrafficFilter` 结构体已定义
- [ ] `matches()` 纯函数已实现
- [ ] List 和 Tree 共用过滤列表
- [ ] 单元测试覆盖所有过滤条件

### Task B4: Tree Identity Fix
- [ ] 叶节点使用 UUID 而非向量索引
- [ ] `id_to_index` 查找表已构建
- [ ] Tree 选择通过 UUID 反查
- [ ] 过滤变更后选择仍正确

## Phase 4: 功能补全与体验

### Task C1: PCAP Record Parsing
- [ ] 以太网/IP/TCP/UDP 解析已实现
- [ ] source/destination/protocol/size 已正确填充
- [ ] 解析失败不中断捕获

### Task C2: Non-Proxy Detail Tabs
- [ ] OverviewPanel 支持 PCAP/VPN 变体
- [ ] HTTP-only Tab 显示非代理空状态
- [ ] 不 panic、不显示空白

### Task D2: User Feedback for Actions
- [ ] Clipboard 函数返回 `Result`
- [ ] GPUI notification 展示成功/失败
- [ ] Replay 按钮有明确状态
- [ ] HAR 导出路径可预测

### Task E1: Final Visual Polish
- [ ] ViewToggle 使用带图标按钮（☰/🌳）
- [ ] Tree 默认初始视图
- [ ] 480×320 窗口下无文本重叠
- [ ] 对照 design-review.html 逐区验证通过
