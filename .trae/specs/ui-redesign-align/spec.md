# UI Redesign: Align to design-review.html Spec

## Why
当前 UI 实现与 design-review.html 视觉设计方案在多处存在偏差：工具栏/Tab 结构/Overview 布局均未对齐设计稿。需要严格按照设计稿重构 UI 布局，移除无效组件，确保重构后功能可用。

## What Changes
- 重构 Title Bar：仅保留窗口控制点和设置齿轮按钮
- 新增独立 Toolbar 层：代理指示器、Start/Pause/Clear 按钮、模式选择器、搜索框
- 重命名 Tab：Payload→Request+Response、Summary→Headers、Chart→Timing
- 删除 Payload 双面板布局，拆为独立的 Request Tab 和 Response Tab
- 重构 Overview Tab：卡片网格布局 + 时序柱状图 + 请求/响应 Headers + Body 预览
- 重构 Content Header：紧凑布局 + Copy as cURL / Replay 按钮
- 简化 Status Bar：运行指示/代理地址/请求计数/总流量/平均延迟
- 重构 Sidebar：方法过滤芯片替代下拉选择器，会话项样式对齐设计
- 移除无效占位组件：`http_request_content.rs`
- **BREAKING**: Tab 名称变更（Payload→Request+Response, Summary→Headers, Chart→Timing）

## Impact
- Affected specs: 无
- Affected code: `app/qianlier/src/home.rs`, `title_bar.rs`, `ui/content/mod.rs`, `ui/content/overview_tab.rs`, `ui/content/payload_tab.rs`, `ui/content/summary_tab.rs`, `ui/content/chart_tab.rs`, `ui/session_list_panel.rs`, `ui/status_bar.rs`, `ui/content/http_request_content.rs`

## ADDED Requirements

### Requirement: New Toolbar Layer
系统 SHALL 在 Title Bar 和主内容区之间渲染一个独立的 Toolbar 层（高度 44px），包含代理状态指示器、Start/Pause/Clear 操作按钮、网络模式选择器（Proxy/PCAP/VPN）、以及搜索过滤输入框。

#### Scenario: Toolbar 显示代理状态
- **WHEN** 代理服务已启动
- **THEN** Toolbar 左侧显示绿色圆点 + "Proxy HTTP/HTTPS" 文本 + 端口号
- **AND** Start 按钮变为不可用或 Pause 状态

#### Scenario: Toolbar 模式切换
- **WHEN** 用户点击 PCAP 模式选项
- **THEN** 代理指示器更新为 PCAP 相关状态
- **AND** 当前活跃模式高亮显示

#### Scenario: Toolbar 搜索过滤
- **WHEN** 用户在搜索框中输入 host 关键字
- **THEN** 左侧会话列表实时过滤匹配的请求记录

### Requirement: Tab 结构重命名
系统 SHALL 将内容面板的 Tab 从现有结构（Overview/Payload/Summary/SSL/Cookies/Notes/Chart）重构为设计稿定义的结构（Overview/Request/Response/Headers/Cookies/SSL/Timing/Notes）。

#### Scenario: 原 Payload Tab 拆分为 Request 和 Response
- **WHEN** 用户选中一条流量记录并切换到 Request Tab
- **THEN** 系统 SHALL 展示该记录的请求 Body 内容（保留 Auto/Raw/Hex 模式切换 + HTML WebView 渲染）
- **WHEN** 用户切换到 Response Tab
- **THEN** 系统 SHALL 展示该记录的响应 Body 内容

#### Scenario: 原 Summary Tab 重命名为 Headers
- **WHEN** 用户切换到 Headers Tab
- **THEN** 系统 SHALL 展示请求 Headers 和响应 Headers 的键值对列表（与原 Summary 功能一致）

#### Scenario: 原 Chart Tab 重命名为 Timing
- **WHEN** 用户切换到 Timing Tab
- **THEN** 系统 SHALL 展示请求时序瀑布图（与原 Chart 功能一致）

### Requirement: Overview Tab Grid 重构
系统的 Overview Tab SHALL 使用双列卡片网格布局展示请求综合信息，包含以下卡片：General Info、Timing Breakdown（含时序柱状图）、Request Headers、Response Headers，以及下方全宽的 Request Body 和 Response Body 预览。

#### Scenario: General Info 卡片
- **WHEN** 用户选中一条流量记录并查看 Overview Tab
- **THEN** 顶部左侧卡片展示 Request URL、Request Method、Status Code、Remote Address、Protocol 等关键字段

#### Scenario: Timing Breakdown 卡片含柱状图
- **WHEN** 用户选中一条有完整时序数据的记录
- **THEN** 顶部右侧卡片展示 DNS Lookup / TCP Connect / TLS Handshake / Request Sent / TTFB / Content Download 各阶段的耗时柱状图和数值

#### Scenario: Overview 中内嵌 Headers 和 Body 预览
- **WHEN** 用户查看 Overview Tab
- **THEN** 下方左侧展示 Request Headers 卡片（前几条关键 Header）
- **AND** 下方右侧展示 Response Headers 卡片
- **AND** 底部分别展示 Request Body 和 Response Body 的 JSON/文本预览（截断显示）

### Requirement: Content Header Redesign
系统的内容区顶部 Header SHALL 以紧凑样式展示：HTTP 方法彩色标签、完整 URL（等宽字体）、状态码彩色徽章、TLS 锁定图标、请求耗时，以及右侧的 "Copy as cURL" 和 "Replay" 操作按钮。

#### Scenario: Copy as cURL 按钮
- **WHEN** 用户点击 "Copy as cURL" 按钮
- **THEN** 系统 SHALL 将当前请求生成为 cURL 命令并复制到系统剪贴板

#### Scenario: Replay 按钮
- **WHEN** 用户点击 "Replay" 按钮
- **THEN** 系统 SHALL 触发当前请求的重新发送（如 proxy::repeat 模块已支持）

### Requirement: Status Bar 简化
系统的 Status Bar SHALL 仅展示：运行状态圆点、代理地址、请求计数、总流量大小、平均响应延迟。

### Requirement: Sidebar Filter Chips
系统的侧边栏会话列表 SHALL 使用芯片式（chip）过滤按钮替代当前的下拉选择器，包含 All / 2xx / 3xx / 4xx / 5xx / HTTPS 筛选项。

#### Scenario: 点击过滤芯片
- **WHEN** 用户点击 "4xx" 过滤芯片
- **THEN** 会话列表仅显示状态码为 4xx 的记录
- **AND** 被点击的芯片高亮显示

## REMOVED Requirements

### Requirement: 移除旧 Payload 双面板布局
**Reason**: 设计稿将 Payload 拆为独立的 Request Tab 和 Response Tab，不再使用上下分栏的 Request/Response 双面板布局。
**Migration**: 将 PayloadPanel 的逻辑拆分为两个独立 Tab 面板，或复用 ContentViewer 渲染。

### Requirement: 移除 http_request_content.rs 占位组件
**Reason**: 该文件仅为占位代码（渲染 "hello, world"），无实际功能。
**Migration**: 直接删除文件及 mod.rs 中的引用。

## MODIFIED Requirements

### Requirement: Title Bar 简化
系统 SHALL 将 Title Bar 从当前包含多种功能开关（断点、NoCache、限速、SSL 指示器、模式选择器、字体大小）的复杂组件，简化为仅包含窗口控制点和设置按钮的极简标题栏。原有功能开关全部迁移至 Toolbar。
