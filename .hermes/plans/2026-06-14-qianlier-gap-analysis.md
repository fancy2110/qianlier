# Qianlier 功能差距分析与迭代计划 (Tauri + Svelte 版)

> **For Hermes:** Use subagent-driven-development skill to implement this plan task-by-task.

**Goal:** 基于 Tauri v2 + Svelte 5 新架构，对照 docs/ 需求文档，识别当前交互功能缺失和功能不足，拆分为可执行任务推进迭代。

**Architecture:** 前端 Svelte 5 + Zustand stores + Tailwind CSS；后端 Tauri v2 Rust commands + AppState 全局状态；代理引擎复用 `crates/proxy/`。前后端通过 Tauri `invoke()` + events 通信（当前未连通）。

**Tech Stack:** Svelte 5, TypeScript, Tailwind CSS 4, Zustand 5, Tauri 2, Rust, tokio, hyper 1.x

---

## 1. 审计结论

### 1.1 架构评估

```
┌─────────────────────────────────────────────────┐
│  Svelte 前端 (src/)                               │
│  ├── stores (Zustand) — 纯本地 mock 数据          │
│  │   ├── trafficStore.ts — mock records only     │
│  │   ├── serviceStore.ts — 本地状态，无后端调用    │
│  │   └── settingsStore.ts — 本地状态，字段不全     │
│  └── components — UI 骨架完整                     │
├─────────────────────────────────────────────────┤
│  Tauri Bridge (未连通)                            │
│  ├── invoke() — stores 中均为注释 //TODO          │
│  └── events — 后台 broadcast channel 存在但前端未监听│
├─────────────────────────────────────────────────┤
│  Rust 后端 (src-tauri/)                           │
│  ├── commands/ — 14 个 Tauri commands             │
│  ├── state.rs — AppState (Mutex 包裹)             │
│  ├── model/traffic.rs — TrafficStore 完整         │
│  └── service/mod.rs — Service.connect() 是空壳    │
├─────────────────────────────────────────────────┤
│  代理引擎 (crates/proxy/) — 模型完备               │
│  ├── handler.rs — Rewrite/Breakpoint/Map 只打标签 │
│  ├── rewrite/breakpoint/map/reverse_proxy — 模型存在│
│  └── websocket.rs — 帧解析完备，管道未接入         │
└─────────────────────────────────────────────────┘
```

**核心问题**：前后端桥接层完全未连通。前端全是 mock 数据，后端 Service 是空壳，Tauri commands 定义了但 stores 从未调用。

### 1.2 分层差距清单

#### A. 前后端桥接（CRITICAL — 阻塞所有功能）

| 问题 | 严重度 |
|------|--------|
| trafficStore 只用 mock 数据，从未 `invoke('get_traffic_records')` | 🔴 |
| serviceStore.start/stop 只设本地状态，未调用 `invoke('start_proxy')` | 🔴 |
| settingsStore 字段不到后端 DaoSettings 的 30% | 🔴 |
| 前端未监听 Tauri events 接收实时流量数据 | 🔴 |
| Service.connect() 不启动代理，只改状态标志 | 🔴 |

#### B. 前端 UI 缺失（P1）

| 组件 | 状态 |
|------|------|
| ContentTabs — Request/Response/Headers/Cookies/SSL/Timing/Notes 7 tabs | 🔴 全是 "Content placeholder" |
| RecordHeader — cURL 按钮 | 🔴 无 onclick |
| RecordHeader — Replay 按钮 | 🔴 无 onclick |
| TitleBar — Theme toggle | 🔴 只装饰，不切换 |
| SettingsPage — 缺少 Rewrite/Breakpoint/Map/Reverse Proxy 管理 | 🔴 只 4 个 section |
| 右键菜单 | 🔴 未实现 |
| StatusBar — 流量统计 | 🔴 硬编码 "0B" |
| VPN Panel | 🟡 只有 mock 静态数据 |

#### C. 后端管道接入（P1 — 从 crates/proxy 继承）

| 功能 | 当前行为 |
|------|---------|
| Rewrite | handler 只打标签不执行 |
| Breakpoint | handler 只打标签不暂停 |
| Map Local/Remote | handler 完全不调用 |
| Reverse Proxy/LB | handler 完全不接入 |
| WebSocket 帧捕获 | 隧道只做字节中继 |
| Replay | repeat.rs 模型存在，无调用 |

#### D. 新功能完全缺失（P2）

| 功能 | PRD 引用 |
|------|---------|
| GraphQL 内省 | PRD §2.5 |
| Diff 比较 | PRD §2.6 |

#### E. 技术债务

| 项目 | 状态 |
|------|------|
| Settings 序列化/反序列化 | ✅ 完整 |
| TrafficStore 持久化 | ✅ 完整 |
| full_persistence runtime sync | ✅ set_full_persistence() 已实现 |
| CA 证书复制到 Downloads | 🔴 TODO placeholder |

---

## 2. 迭代计划

### Phase 1: 前后端连通（P0，CRITICAL）

> **目标**: 端到端连通 — 前端能启动代理、接收流量、显示真实数据。
> **预计**: 3-4 天

#### Task 1.1: 前端 stores 接入 Tauri invoke ✅

**Files:**
- `src/lib/stores/serviceStore.ts`
- `src/lib/stores/trafficStore.ts`
- `src/lib/stores/settingsStore.ts`

**操作:**
- serviceStore: `start()` → `invoke('start_proxy')`, `stop()` → `invoke('stop_proxy')`, `setMode()` → `invoke('update_settings', {network_mode})`
- trafficStore: `loadRecords()` → `invoke('get_traffic_records')`, 监听 Tauri `traffic-record` event
- settingsStore: `loadSettings()` → `invoke('get_settings')`, `updateSettings()` → `invoke('update_settings', {...})`

#### Task 1.2: 后端 Service.connect() 实际启动代理 ✅

**Files:**
- `src-tauri/src/service/mod.rs`
- `src-tauri/src/service/proxy.rs`

**操作:**
- Service.connect() 调用 ProxyService.start()，创建 tokio runtime + ProxyRuntime
- 将 traffic channel 连接到 AppState.traffic_tx
- 通过 Tauri events 向前端推送 TrafficRecord

#### Task 1.3: 建立前后端实时流量事件流 ✅

**Files:**
- `src-tauri/src/setup.rs` — 在 init 时启动事件监听
- `src/lib/stores/trafficStore.ts` — 添加 Tauri event listener

**操作:**
- 后端捕获到 TrafficRecord 后 `app_handle.emit("traffic-record", payload)`
- 前端 `listen("traffic-record", ...)` 推入 trafficStore

#### Task 1.4: Settings 前端模型对齐后端 ✅

**Files:**
- `src/lib/types/settings.ts` — 补全字段到 30+ 个
- `src/lib/components/SettingsPage.svelte` — 增加缺失的 section

---

### Phase 2: 前端交互功能补全（P1）

> **目标**: 所有 UI 按钮有实际行为，所有 tab 有内容。
> **预计**: 5-7 天

#### Task 2.1: ContentTabs 全部 7 个 tab 实现内容 ✅

**Files:**
- `src/lib/components/proxy/ContentTabs.svelte`
- 新建/补全: tabs/RequestTab.svelte, ResponseTab.svelte, HeadersTab.svelte, CookiesTab.svelte, SslTab.svelte, TimingTab.svelte, NotesTab.svelte

#### Task 2.2: RecordHeader 按钮功能 ✅

**Files:**
- `src/lib/components/proxy/RecordHeader.svelte`

**操作:**
- cURL 按钮 → `invoke('copy_curl', {id})` + 系统剪贴板 + toast
- Replay 按钮 → `invoke('replay_request', {id})` + toast

#### Task 2.3: Theme 切换功能 ✅

**Files:**
- `src/lib/components/TitleBar.svelte`
- `src/app.css`

**操作:**
- 添加 `data-theme="light|dark"` 属性切换
- 定义 `[data-theme="light"]` CSS 变量覆盖

#### Task 2.4: 右键菜单 ✅

**Files:**
- 新建 `src/lib/components/proxy/ContextMenu.svelte`

菜单项: Copy URL / Copy cURL / Focus Host / Export HAR

#### Task 2.5: StatusBar 动态流量统计 ✅

**Files:**
- `src/lib/components/StatusBar.svelte`

从 trafficStore 计算 ↑↓ 流量和平均延迟

#### Task 2.6: Settings 增加 Rewrite/Breakpoint/Map 管理页 ✅

**Files:**
- `src/lib/components/SettingsPage.svelte` (扩展 sections)
- 新建: `src/lib/components/settings/RewriteSettings.svelte` 等

---

### Phase 3: 代理引擎功能接入（P1）

> **目标**: Rewrite/Breakpoint/Map/Reverse Proxy 从"打标签"变"真正工作"。
> **预计**: 4-6 天

#### Task 3.1: Rewrite 管道接入 ✅

**Files:**
- `crates/proxy/src/handler.rs`
- `crates/proxy/src/rewrite.rs`

在 handle_request_inner 中调用 rewrite_engine.apply_to_request() 修改 method/url/headers/body

#### Task 3.2: Breakpoint 管道接入 ✅

**Files:**
- `crates/proxy/src/handler.rs`
- `src-tauri/src/commands/proxy.rs` (新增 breakpoint_respond command)

在 handler 中通过 oneshot channel 等待前端响应

#### Task 3.3: Map Local/Remote 管道接入 ✅

**Files:**
- `crates/proxy/src/handler.rs`

Map Local: 匹配后读取文件直接返回 Response
Map Remote: 匹配后替换 target_uri

#### Task 3.4: WebSocket 帧捕获 ✅

**Files:**
- `crates/proxy/src/tunnel.rs` (mitm_relay 中检测 upgrade)
- 新建前端 `src/lib/components/proxy/tabs/WsTab.svelte`

---

### Phase 4: 差异化功能（P2）

> **预计**: 4-6 天

#### Task 4.1: GraphQL 内省 ✅
#### Task 4.2: Diff 比较 ✅
#### Task 4.3: CA 证书安装指引 + 下载 ✅

---

## 3. 执行优先级总结

```
Phase 1 (前后端连通) ← 最高优先级，阻塞一切
  ├── stores 接入 invoke
  ├── Service 实际启动代理
  ├── 实时事件流
  └── Settings 字段对齐

Phase 2 (前端交互补全)
  ├── 7 tabs 内容实现
  ├── cURL/Replay/Theme 按钮生效
  ├── 右键菜单
  └── Settings 管理页扩展

Phase 3 (引擎管道接入)
  ├── Rewrite 实际应用
  ├── Breakpoint 暂停/放行
  ├── Map Local/Remote 路由重定向
  └── WebSocket 帧捕获

Phase 4 (差异化 + 打磨)
  ├── GraphQL 内省
  ├── Diff 比较
  └── CA 证书安装指引
```

每完成一个 Task 执行 `cd src-tauri && cargo check` + `pnpm check` 确保零错误。
