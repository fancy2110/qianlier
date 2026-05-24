# Tasks

- [x] Task 1: 简化 Title Bar — 重构 title_bar.rs，仅保留窗口控制点 + App 标题 + 设置齿轮按钮，移除所有功能开关（断点/NoCache/限速/SSL/模式选择器/字体大小）
  - [x] 删除 `ServiceSwitch`, `BreakpointSwitch`, `NoCacheSwitch`, `ThrottleSwitch`, `SslIndicator`, `NetworkModeSelector`, `FontSizeSelector` 子组件
  - [x] 保留窗口标题 "Qianlier — Network Inspector" 和设置按钮
  - [x] 保留 `SelectNetworkMode` action dispatch（迁移到 Toolbar）

- [x] Task 2: 新建 Toolbar 组件 — 在 ui/ 目录下新建 toolbar.rs，实现独立工具栏
  - [x] 代理状态指示器：绿色/灰色圆点 + 模式名称 + 端口号
  - [x] Start/Pause/Clear 操作按钮，绑定到 Service 的 connect/disconnect
  - [x] 网络模式选择器 (Proxy/PCAP/VPN)，从原 title_bar.rs 迁移 `NetworkModeSelector`
  - [x] 搜索过滤输入框：从 session_list_panel.rs 迁移搜索逻辑到 Toolbar → 通过事件通知 TrafficPanel 过滤
  - [x] 导出 `Toolbar` Entity 并在 home.rs 中集成

- [x] Task 3: Tab 结构重构 — 将 Payload Tab 拆为 Request Tab + Response Tab，重命名 Summary→Headers，Chart→Timing
  - [x] 新建 `request_tab.rs`：复用 ContentViewer 渲染请求 Body，保留 Auto/Raw/Hex 模式 + HTML WebView
  - [x] 新建 `response_tab.rs`：复用 ContentViewer 渲染响应 Body，保留 Auto/Raw/Hex 模式 + HTML WebView
  - [x] 将现有 `summary_tab.rs` 重定向为 HeadersTab（功能不变，仅修改对外名称/标签）
  - [x] 将现有 `chart_tab.rs` 重定向为 TimingTab（功能不变，仅修改对外名称/标签）
  - [x] 更新 `content/mod.rs` 中的 Tab 列表：`["Overview","Request","Response","Headers","Cookies","SSL","Timing","Notes"]`
  - [x] 更新 `ContentPanel` 的字段和 `set_record` 分发逻辑

- [x] Task 4: Overview Tab Grid 重构 — 双列卡片网格 + 时序柱状图 + Headers/Body 内嵌
  - [x] 顶部左侧：General Info 卡片（Request URL, Method, Status Code, Remote Address, Protocol）
  - [x] 顶部右侧：Timing Breakdown 卡片（DNS/TCP/TLS/Request/TTFB/Download 柱状图 + 数值）
  - [x] 下方左侧：Request Headers 卡片（前 6-8 条 Key-Value）
  - [x] 下方右侧：Response Headers 卡片
  - [x] 底部全宽：Request Body 预览（JSON/文本截断显示，~500 字符）
  - [x] 底部全宽：Response Body 预览

- [x] Task 5: Content Header 重构 — 紧凑布局 + Copy as cURL / Replay 按钮
  - [x] 修改 `ContentPanel::render_record_header` 为设计稿布局
  - [x] 添加 "Copy as cURL" 按钮：生成 cURL 命令并写入剪贴板（使用 `util::clipboard`）
  - [x] 添加 "Replay" 按钮：调用 proxy crate 的 repeat 功能重新发送请求

- [x] Task 6: Status Bar 简化 — 仅展示核心指标
  - [x] 运行状态圆点 + "Running"
  - [x] 代理地址（模式 + 端口）
  - [x] 请求计数
  - [x] 总流量大小
  - [x] 平均响应延迟
  - [x] 移除原有的功能开关徽章

- [x] Task 7: Sidebar Filter Chips — 芯片式过滤按钮
  - [x] 将 `session_list_panel.rs` 中的状态码下拉过滤器替换为芯片组
  - [x] 芯片项：All / 2xx / 3xx / 4xx / 5xx / HTTPS
  - [x] 点击芯片切换过滤状态，活跃芯片高亮
  - [x] 侧边栏底部 footer 显示代理地址 + 请求计数 + 总流量

- [x] Task 8: 移除无效代码 — 清理占位和冗余组件
  - [x] 删除 `ui/content/http_request_content.rs`
  - [x] 删除 `content/mod.rs` 中对该文件的引用

- [x] Task 9: 集成布线 — 在 home.rs 中组装所有新组件
  - [x] 集成新建的 Toolbar 到 layout 中（title_bar 下方）
  - [x] 确保 Toolbar 搜索与 TrafficPanel 过滤联动
  - [x] 确保点击会话列表项能正确分发到所有重构后的 Tab
  - [x] 验证 Title Bar、Toolbar、Sidebar、ContentPanel、Status Bar 的垂直布局

- [x] Task 10: 编译验证 — 确保重构后代码编译通过，无 warning 回归
  - [x] `cargo build` 零错误
  - [x] 确认无新增 warning

# Task Dependencies
- Task 3 依赖 Task 1, Task 2（Tab 组件内部引用 Toolbar 的模式状态/事件类型）
- Task 4 依赖 Task 3（Overview 内嵌的 Body 预览需引用 Request/Response 数据路径）
- Task 9 依赖 Task 1-8 全部
- Task 10 依赖 Task 1-9 全部
- Task 1, Task 2, Task 5, Task 6, Task 7, Task 8 可以并行执行
