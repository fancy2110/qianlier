# Qianlier 全量代码审计与修复计划

## 审计时间
2026-06-14

## 审计范围
`src-tauri/`（Rust 后端）、`src/`（Svelte 前端）、`src-tauri/tauri.conf.json`（窗口配置）

---

## 一、总体缺陷分类

| 类别 | 严重程度 | 缺陷数 | 主要影响 |
|------|---------|--------|---------|
| **A. 窗口框架重复** | P0 | 1 | 空白区域大、重复的窗口控制栏（真红绿灯 + CSS 假红绿灯） |
| **B. 选中状态不响应** | P0 | 7 组件 | 列表选中后详情区不更新、Tab 不切换、请求/响应数据不加载 |
| **C. 服务启停不生效** | P0 | 2 函数 | 点击 Start 只更新本地状态，未按模式分派正确 IPC 命令 |
| **D. PCAP/VPN 完全未实现** | P1 | 2 面板 + 5 命令 | 两个面板 100% 静态 mock，后端 5 个命令均为空壳 |
| **E. 设置引擎未实现** | P2 | 3 引擎 | rewrite/breakpoint/map 规则可配置但后端无执行引擎 |
| **F. 其他细节缺陷** | P2 | 3 项 | loadMockData 副作用、死代码、Diff 面板 |

---

## 二、缺陷详情

### A. 窗口框架重复（P0）

**现象**：打开应用后，HTML 内层有一个假 macOS 窗口（圆角、阴影、假红绿灯按钮），Tauri 外层也有原生窗口装饰和真红绿灯。形成"窗口中套窗口"，产生大量空白区域和重复的控制栏。

**根因**：
- `tauri.conf.json` 配置 `titleBarStyle: "Overlay"` + `hiddenTitle: true` → Tauri 提供原生红绿灯 + 原生窗口边框
- `app.css` 中 `.prototype-shell` + `.app-window` → HTML 内模拟了一个假 macOS 窗口（`border-radius: 10px`, `box-shadow`, `padding: 18px`）
- `TitleBar.svelte` 中渲染假红绿灯 `.window-dot.red/.yellow/.green` + 假标题栏 `.titlebar`

**涉及文件**：
- [src/app.css](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/app.css) — `.prototype-shell`, `.app-window`, `.window-dots`, `.window-dot.*`, `.title`（94-174行）
- [src/App.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/App.svelte) — 使用 `.prototype-shell` 和 `.app-window` 作为根容器
- [src/lib/components/TitleBar.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/TitleBar.svelte) — 渲染 `.window-dots` 假红绿灯按钮

**修复方案**：
1. 从 `app.css` 中删除 `.prototype-shell`、`.app-window`、`.window-dots`、`.window-dot.*`、`.title` 等假窗口相关样式
2. 从 `App.svelte` 移除 `<div class="prototype-shell">` 和 `<section class="app-window">` 外层容器，直接以 `<div class="flex flex-col h-screen bg-[var(--color-bg)]">` 为根
3. 从 `TitleBar.svelte` 移除 `.window-dots` 假红绿灯，仅保留标题文字、主题切换按钮、设置按钮，保留 `data-tauri-drag-region`
4. `tauri.conf.json` 保持现有配置不变（`titleBarStyle: "Overlay"`, `hiddenTitle: true`, `trafficLightPosition: { x: 12, y: 12 }`）
5. 全局高度由 Tauri 原生窗口接管，移除 CSS 中的 `height: min(920px, 100vh)` 等限制

---

### B. 选中状态不响应——Zustand 响应式模式错误（P0）

**现象**：点击列表中的 SessionItem 后：
- 右侧 RecordHeader 不更新（始终显示第一条记录）
- ContentTabs 不切换到对应 tab
- Overview/Request/Response/Headers/Diff 面板内容不更新

**根因**：Svelte 5 的 `$derived(trafficStore.getState().selectedId)` 只取 zustand store 的即时快照，不追踪 store 内部变化。`$derived` 仅跟踪 Svelte 原生 `$state`/`$props` 变化。

**受损组件**（7 个）：

| 文件 | 行号 | 受损变量 |
|------|------|---------|
| [RecordHeader.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/proxy/RecordHeader.svelte) | 5-6 | `selectedId`, `records` |
| [ContentTabs.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/proxy/ContentTabs.svelte) | 21-25 | `selectedId`, `records`, `record`, `isWsFrame`, `isGraphQL` |
| [OverviewTab.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/proxy/tabs/OverviewTab.svelte) | 5-7 | `selectedId`, `records`, `record` |
| [ResponseTab.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/proxy/tabs/ResponseTab.svelte) | 6-8 | `selectedId`, `records`, `record` + `$effect` |
| [RequestTab.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/proxy/tabs/RequestTab.svelte) | 6-8 | `selectedId`, `records`, `record` + `$effect` |
| [HeadersTab.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/proxy/tabs/HeadersTab.svelte) | 6-8 | `selectedId`, `records`, `record` + `$effect` |
| [DiffPanel.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/proxy/DiffPanel.svelte) | 6-7 | `diffIds`, `records` + `$effect` |

**修复方案**（统一模式）：
将每个组件中的：
```ts
let selectedId = $derived(trafficStore.getState().selectedId);
let records = $derived(trafficStore.getState().records);
```
替换为订阅模式（参考 [SessionList.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/proxy/SessionList.svelte) 已有的正确实现）：
```ts
let selectedId = $state(trafficStore.getState().selectedId);
let records = $state(trafficStore.getState().records);
let record = $derived(records.find(r => r.id === selectedId));

trafficStore.subscribe((s) => {
    selectedId = s.selectedId;
    records = s.records;
});
```

**额外修复**：
- [ContentTabs.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/proxy/ContentTabs.svelte)：`diffIds` 已有正确订阅（第15-18行），但 `selectedId`/`records` 仍用 `$derived`，需一并修复
- [DiffPanel.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/proxy/DiffPanel.svelte)：`diffIds` 改用 `$state` + `subscribe`

---

### C. 服务启停不生效——IPC 命令未按模式分派（P0）

**现象**：点击 Toolbar 的 Start 按钮后，按钮状态切换但后端代理未实际启动。

**根因**：[serviceStore.ts](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/stores/serviceStore.ts) 的 `start()` 方法始终调用 `invoke('start_proxy')`，`stop()` 始终调用 `invoke('stop_proxy')`。当模式为 `pcap` 或 `vpn` 时，仍调用错误的 IPC 命令。
同时，Pcap/VPN 的 5 个后端 IPC 命令均为空壳（见 D 类缺陷）。

**涉及文件**：
- [src/lib/stores/serviceStore.ts](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/stores/serviceStore.ts) — `start()`/`stop()` 方法（第28-46行）

**修复方案**：
将 `start()` 和 `stop()` 改为根据 `currentMode` 分发到正确的 IPC 命令：
```ts
start: async () => {
    const mode = get().currentMode;
    const cmd = mode === 'proxy' ? 'start_proxy' : mode === 'pcap' ? 'start_capture' : 'start_vpn';
    set({ status: 'Starting', lastError: null });
    await invoke(cmd);
},
stop: async () => {
    const mode = get().currentMode;
    const cmd = mode === 'proxy' ? 'stop_proxy' : mode === 'pcap' ? 'stop_capture' : 'stop_vpn';
    set({ status: 'Stopping' });
    await invoke(cmd);
},
```

---

### D. PCAP/VPN 面板完全未实现（P1）

**现象**：切换到 Pcap 或 VPN 模式后，面板显示的是 design-preview.html 中的静态 mock 画面，所有数据硬编码，无任何后端交互。

**前端缺陷**：

| 文件 | 问题 |
|------|------|
| [PcapPanel.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/pcap/PcapPanel.svelte) | 20 条数据包硬编码；过滤器 input 无 onchange 绑定；底部详情面板固定显示帧 11；点击行只改高亮不改内容 |
| [VpnPanel.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/vpn/VpnPanel.svelte) | 全部指标/隧道/连接/DNS 硬编码；无任何 store 或 API 订阅 |

**后端缺陷**：

| 文件 | 缺陷 |
|------|------|
| [src-tauri/src/commands/pcap.rs](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src-tauri/src/commands/pcap.rs) | `start_capture`/`stop_capture` 为空壳 `// TODO`；`list_devices` 返回硬编码 `["en0", "lo0"]` |
| [src-tauri/src/commands/vpn.rs](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src-tauri/src/commands/vpn.rs) | `start_vpn`/`stop_vpn` 均为空壳 `// TODO` |
| [src-tauri/src/service/mod.rs](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src-tauri/src/service/mod.rs) | `Service.connect()` 对 Pcap/Vpn 模式的逻辑直接设 `status = Running` 返回，不创建实际 agent |

**修复方案**：

#### D1. Pcap 后端实现（P1）
1. **`list_devices`**：使用 `pcap` crate 的 `Device::list()` 枚举真实网络设备，返回 `Vec<{name, description}>`
2. **`start_capture`**：创建 `PcapService` 实现 `NetAgent` trait：
   - `start()`: 打开设备、设置 BPF 过滤器、进入捕获循环
   - 每捕获一个包，转换为 `TrafficRecord`（`sourceType: "pcap"`），写入 `traffic_tx` broadcast
   - `stop()`: 关闭捕获句柄
   - 事件通过已有 relay 链路自动转发到前端（`traffic-record` 事件）

#### D2. VPN 后端实现（P1）
1. **`start_vpn`**：使用系统命令检测 VPN 状态：
   - macOS: `scutil --nc list` 检测 VPN 配置
   - 检测 `/dev/utun*` 接口状态
2. **VPN 指标采集**：读取 utun 接口流量统计（上行/下行字节数），计算速率
3. **连接追踪**：从 `netstat` 或 `/proc` 获取通过 VPN 接口的连接信息
4. **DNS 泄露检测**：对比 DNS 请求是否通过 VPN 接口发出

#### D3. Pcap 前端连接（P1）
1. 在 PcapPanel 中连接 `trafficStore`，订阅 `traffic-record` 事件
2. 过滤器 input 绑定 `oninput`，调用 `invoke('start_capture', { device, filter })`
3. 点击行时更新详情面板（packet tree + hex dump）为选中包的数据
4. 底部面板高度保持 220px

#### D4. VPN 前端连接（P1）
1. 创建 `vpnStore` 存储 VPN 状态/指标/连接/DNS 数据
2. VpnPanel 订阅 `vpnStore`，用真实数据替换硬编码值
3. 启用定时轮询（每 1s）或事件驱动更新

---

### E. 设置引擎未实现（P2）

**现象**：SettingsPage 中可以配置 rewrite/breakpoint/map 规则并持久化到 `DaoSettings`，但后端没有执行这些规则的引擎。

**涉及代码**（在 [SettingsPage.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/SettingsPage.svelte) 中有 3 个 TODO 注释，第 208/223/239 行）

**修复方案**（后端实现，P2 优先级）：
1. **Rewrite 引擎**：在 `ProxyService` 的响应处理流程中注入规则检查 → 匹配 URL/host → 修改请求/响应
2. **Breakpoint 引擎**：在匹配的请求/响应前暂停处理，等待用户通过 `breakpoint_respond` 命令手动响应
3. **Map 引擎**：Map Local → 从本地文件返回响应；Map Remote → 将请求重定向到不同目标 URL

---

### F. 其他细节缺陷（P2）

| # | 文件 | 问题 | 修复 |
|---|------|------|------|
| F1 | [Toolbar.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/Toolbar.svelte) | `selectMode()` 中调用 `trafficStore.getState().loadMockData()` 切换模式时强制重置为 mock 数据 | 改为调用 `loadRecords()` 从后端加载，Pcap/VPN 模式暂时维持 mock |
| F2 | [SessionList.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/proxy/SessionList.svelte) | 第 37-39 行 `select(id)` 函数定义但从未在模板中调用（死代码） | 删除该函数 |
| F3 | [ViewToggle.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/proxy/ViewToggle.svelte) | 使用 `$derived(trafficStore.getState().viewMode)` 而非订阅模式 | 改用 `$state` + `subscribe`（当前无实际 bug，但为了一致性） |

---

## 三、实施计划（按优先级排序）

### 第一阶段：关键修复（P0，阻塞用户体验）

| 步骤 | 类别 | 任务 | 涉及文件数 |
|------|------|------|-----------|
| 1 | **A** | 删除 HTML 假窗口框架 | [app.css](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/app.css), [App.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/App.svelte), [TitleBar.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/TitleBar.svelte) |
| 2 | **B** | 修复 7 个组件的 Zustand 响应式模式 | [RecordHeader.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/proxy/RecordHeader.svelte), [ContentTabs.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/proxy/ContentTabs.svelte), [OverviewTab.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/proxy/tabs/OverviewTab.svelte), [ResponseTab.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/proxy/tabs/ResponseTab.svelte), [RequestTab.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/proxy/tabs/RequestTab.svelte), [HeadersTab.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/proxy/tabs/HeadersTab.svelte), [DiffPanel.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/proxy/DiffPanel.svelte) |
| 3 | **C** | 修复 serviceStore 启停命令按模式分派 + 修复 Toolbar | [serviceStore.ts](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/stores/serviceStore.ts), [Toolbar.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/Toolbar.svelte) |

### 第二阶段：功能实现（P1，核心功能缺失）

| 步骤 | 类别 | 任务 | 涉及文件数 |
|------|------|------|-----------|
| 4 | **D1** | 实现 Pcap 后端（list_devices/start_capture/stop_capture） | [pcap.rs](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src-tauri/src/commands/pcap.rs), [service/pcap.rs](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src-tauri/src/service/pcap.rs) |
| 5 | **D3** | 连接 PcapPanel 到 trafficStore + 实现交互 | [PcapPanel.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/pcap/PcapPanel.svelte) |
| 6 | **D2** | 实现 VPN 后端（start_vpn/stop_vpn + 指标采集） | [vpn.rs](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src-tauri/src/commands/vpn.rs), [service/vpn.rs](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src-tauri/src/service/vpn.rs) |
| 7 | **D4** | 创建 vpnStore + 连接 VpnPanel 到真实数据 | 新建 `vpnStore.ts`, [VpnPanel.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/vpn/VpnPanel.svelte) |

### 第三阶段：增强完善（P2，非阻塞）

| 步骤 | 类别 | 任务 | 涉及文件数 |
|------|------|------|-----------|
| 8 | **F** | 修复 Toolbar 模式切换数据重置、清理死代码、统一 ViewToggle 模式 | [Toolbar.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/Toolbar.svelte), [SessionList.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/proxy/SessionList.svelte), [ViewToggle.svelte](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src/lib/components/proxy/ViewToggle.svelte) |
| 9 | **E** | 实现 rewrite/breakpoint/map 后端引擎 | [service/proxy.rs](file:///Users/xiaocy/Documents/fancy2110/Qianlier/src-tauri/src/service/proxy.rs) 及新增引擎模块 |

---

## 四、验证方法

每阶段完成后执行：

1. **Rust 编译**：`cargo check --lib -p qianlier`（0 错误）
2. **前端构建**：`pnpm build`（0 错误）
3. **集成测试**：`cargo tauri dev`
   - 阶段一完成后：窗口无重复框架，选中 SessionItem 后详情区实时更新
   - 阶段二完成后：Proxy/Pcap/VPN 三模式 Start/Stop 正常工作
4. **手动验证清单**：
   - [ ] 应用打开后只有一个窗口框架（无嵌套）
   - [ ] Tree/List 模式切换正常
   - [ ] 点击 SessionItem → RecordHeader 更新 → Tab 切换 → 内容加载
   - [ ] Proxy 模式 Start 启动代理 → 流量捕获 → 列表刷新
   - [ ] Pcap 模式 Start 开始抓包 → 表格实时刷新
   - [ ] VPN 模式显示真实接口/连接/DNS 数据
   - [ ] 设置页修改后 Backend 生效
