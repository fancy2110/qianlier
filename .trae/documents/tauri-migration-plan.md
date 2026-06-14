# Qianlier Tauri 框架迁移技术方案

## 一、总览 (Summary)

将 Qianlier 从 GPUI (Rust 原生 UI) 架构迁移到 Tauri 2.x 框架。核心策略是 **"保留 Rust 后端核心，用 Web 前端重建 UI"**：

- **保留**：`crates/proxy/`(代理引擎)、`crates/settings/`(配置系统)、`app/qianlier/src/service/`(服务层)、`app/qianlier/src/model/`(数据模型) 等纯 Rust 业务逻辑。
- **替换**：GPUI → Tauri Webview；gpui-component → HTML/CSS/JS 组件。
- **前端技术选型**：Svelte 5 + TypeScript + Tailwind CSS + Zustand (详见下方决策记录)。
- **UI 设计参考**：`design-preview.html` (3 模式：Proxy/Pcap/VPN，深色主题)。

---

## 二、当前工程现状分析 (Current State Analysis)

### 2.1 项目结构

```
Qianlier/
├── app/qianlier/           # 主应用入口 + UI + 服务编排
│   ├── src/
│   │   ├── main.rs         # Application::new().run() — GPUI 入口
│   │   ├── lib.rs          # create_new_window_with_size(), init()
│   │   ├── home.rs         # Home 页面：标题栏 + 工具栏 + 模式切换
│   │   ├── title_bar.rs    # AppTitleBar 组件 (GPUI)
│   │   ├── boot_tasks.rs   # 依赖图启动任务 (12 个 task)
│   │   ├── model/          # TrafficStore, TrafficRecord, TrafficFilter
│   │   ├── service/        # Service(编排), ProxyService, PcapService, VpnService, NetAgent trait
│   │   ├── ui/             # 全部 GPUI UI 组件
│   │   │   ├── toolbar.rs          # 模式切换 + 启动/停止按钮
│   │   │   ├── proxy_panel.rs      # 可调整大小的侧边栏 + 内容面板
│   │   │   ├── status_bar.rs       # 运行状态 + 流量统计
│   │   │   ├── session_list_panel.rs # 请求列表（树/列表视图）
│   │   │   ├── content/mod.rs      # 详情内容面板（8 个 Tab：Overview/Request/Response/Headers/Cookies/SSL/Timing/Notes）
│   │   │   ├── content/pcap_panel.rs  # Wireshark 风格数据包面板
│   │   │   ├── content/vpn_panel.rs   # Surge 风格 VPN 仪表盘
│   │   │   └── settings/           # 设置窗口
│   │   └── config.rs, cert_util.rs, themes.rs, ...
│   └── Cargo.toml          # 依赖 gpui, gpui-component
├── crates/
│   ├── proxy/              # HTTP/HTTPS 代理引擎 — 核心纯逻辑
│   ├── settings/           # 全局配置系统 (DaoSettings, NetworkMode)
│   ├── icons/              # SVG 图标资源
│   └── ... (fs, util, git, paths, etc.)
```

### 2.2 核心架构模式

| 层次 | 当前实现 | 迁移策略 |
|------|---------|---------|
| **UI 渲染** | GPUI `Render` trait (Rust 原生元素树) | HTML/CSS/JS (Webview) |
| **全局状态** | GPUI `Global` trait (`TrafficStore`, `Service`, `DaoSettings`) | Tauri State (`tauri::State`) + 事件通知 |
| **响应式更新** | `cx.notify()`, `cx.observe_global()` | Tauri events (`emit`/`listen`) + 前端状态管理 |
| **组件库** | gpui-component (Button, TabBar, tree, list, h_flex, v_flex) | CSS Flexbox/Grid + 新建 Web 组件 |
| **主题** | gpui_component::Theme | CSS 变量 (`design-preview.html` 已有完整 Dark 主题) |
| **事件总线** | `broadcast::channel` / `cx.subscribe` | Tauri IPC (`invoke` + events) |
| **窗口管理** | GPUI `cx.open_window` | Tauri `WebviewWindowBuilder` |
| **启动流程** | `task_graph::TaskExecutor` (依赖图) | Tauri `setup()` + `Builder::manage()` |

### 2.3 当前 UI 模式 (与 design-preview.html 对齐)

```
┌─────────────────────────────────────────────┐
│ Title Bar: "Qianlier — Traffic Inspector"    │ ◐ ⚙
├─────────────────────────────────────────────┤
│ Toolbar: [Proxy] [Pcap] [VPN]        [▶ Start]│
├─────────────────────────────────────────────┤
│                                             │
│  模式内容区域 (根据 data-mode 切换)           │
│                                             │
│  Proxy: 侧边栏 (请求列表) + 详情面板 (Tab)    │
│  Pcap:  过滤栏 + 包列表 + 底部细节/字节面板    │
│  VPN:   速度仪表盘 + 隧道卡片 + 连接列表       │
│                                             │
├─────────────────────────────────────────────┤
│ Status Bar: ● Running | 34 requests | ↑↓ 流量│
└─────────────────────────────────────────────┘
```

### 2.4 数据流

```
代理引擎 (ProxyRuntime)         PcapService / VpnService
       │                              │
       ▼                              ▼
   broadcast::channel ───────── broadcast::channel
       │                              │
       ▼                              ▼
   Service (全局编排) ──────► TrafficStore (全局存储)
                                      │
                                      ▼
                              GPUI observe_global
                                      │
                                      ▼
                              UI 组件自动重渲染
```

---

## 三、关键技术决策 (已确认)

| # | 决策点 | 选择 | 理由 |
|---|-------|------|------|
| D1 | **前端框架** | Svelte 5 + TypeScript | 编译时框架，运行时零依赖，体积极小，适合桌面应用 |
| D2 | **状态管理** | Zustand | 极轻量（<1KB），API 简洁，天然支持 Tauri IPC 集成 |
| D3 | **CSS 方案** | Tailwind CSS | 与 design-preview.html 的 CSS 变量驱动设计系统最匹配 |
| D4 | **构建工具** | Vite | Tauri 官方推荐，HMR 极快 |
| D5 | **后端架构** | Tauri 后端直接管理代理生命周期，前端通过 IPC 获取数据 | 保持当前分层架构，最小化后端改动 |
| D6 | **包管理** | pnpm | 快速、节省磁盘空间 |

---

## 四、详细迁移方案 (Proposed Changes)

### Phase 1: 项目结构重构

#### 4.1.1 新增 Tauri 项目结构

```
Qianlier/
├── src-tauri/                    # Tauri Rust 后端 (新建)
│   ├── Cargo.toml                # 依赖 tauri, 引用内部 crates
│   ├── tauri.conf.json           # Tauri 配置
│   ├── build.rs
│   ├── icons/                    # 应用图标
│   └── src/
│       ├── main.rs               # Tauri 入口 (替代原 GPUI main.rs)
│       ├── lib.rs                # Tauri Builder 配置
│       ├── commands/             # Tauri IPC Commands (前后端桥接)
│       │   ├── mod.rs
│       │   ├── proxy.rs          # 代理启动/停止/配置
│       │   ├── traffic.rs        # 流量数据查询
│       │   ├── settings.rs       # 配置读写
│       │   ├── pcap.rs           # 抓包控制
│       │   └── vpn.rs            # VPN 控制
│       └── state.rs              # Tauri Managed State
├── src/                          # Web 前端 (新建)
│   ├── app.html                  # Svelte 入口 HTML
│   ├── app.css                   # 全局样式 + Tailwind 指令
│   ├── main.ts                   # Svelte 入口，挂载 App
│   ├── App.svelte                # 根组件
│   ├── lib/
│   │   ├── styles/
│   │   │   └── design-tokens.css # 从 design-preview.html 提取的 CSS 变量
│   │   ├── components/
│   │   │   ├── TitleBar.svelte
│   │   │   ├── Toolbar.svelte    # 模式切换 + Start/Stop
│   │   │   ├── StatusBar.svelte
│   │   │   ├── proxy/            # Proxy 模式组件
│   │   │   │   ├── ProxyPanel.svelte   # 主面板 (sidebar + content)
│   │   │   │   ├── SessionList.svelte  # 请求列表 (树/列表切换)
│   │   │   │   ├── SessionItem.svelte
│   │   │   │   ├── SearchBar.svelte
│   │   │   │   ├── FilterBar.svelte
│   │   │   │   ├── ContentTabs.svelte  # 详情 Tab 栏
│   │   │   │   ├── tabs/
│   │   │   │   │   ├── OverviewTab.svelte
│   │   │   │   │   ├── RequestTab.svelte
│   │   │   │   │   ├── ResponseTab.svelte
│   │   │   │   │   ├── HeadersTab.svelte
│   │   │   │   │   ├── CookiesTab.svelte
│   │   │   │   │   ├── SslTab.svelte
│   │   │   │   │   ├── TimingTab.svelte
│   │   │   │   │   └── NotesTab.svelte
│   │   │   │   └── RecordHeader.svelte
│   │   │   ├── pcap/             # Pcap 模式组件
│   │   │   │   ├── PcapPanel.svelte
│   │   │   │   ├── FilterBar.svelte
│   │   │   │   ├── PacketList.svelte
│   │   │   │   ├── PacketDetails.svelte
│   │   │   │   ├── HexViewer.svelte
│   │   │   │   └── PcapStats.svelte
│   │   │   └── vpn/              # VPN 模式组件
│   │   │       ├── VpnPanel.svelte
│   │   │       ├── SpeedDashboard.svelte
│   │   │       ├── TunnelCards.svelte
│   │   │       ├── ConnectionList.svelte
│   │   │       └── DnsSection.svelte
│   │   ├── stores/               # 状态管理 (Zustand)
│   │   │   ├── trafficStore.ts   # TrafficStore 映射
│   │   │   ├── serviceStore.ts   # Service 状态
│   │   │   └── settingsStore.ts  # 配置状态
│   │   └── types/                # TypeScript 类型定义
│   │       ├── traffic.ts        # TrafficRecord 等
│   │       └── settings.ts       # DaoSettings 等
├── crates/
│   ├── proxy/                    # (不变)
│   ├── settings/                 # (不变)
│   └── ...                       # (不变)
├── app/qianlier/                 # (逐步废弃，保留 service/model 逻辑迁移到 src-tauri)
└── ...
```

#### 4.1.2 工作空间调整

`Cargo.toml` 根工作空间新增 `src-tauri` 成员：

```toml
[workspace]
members = [
    "src-tauri",
    # ... 现有 members 保留
]
```

`app/qianlier` 成员最终可以从 workspace 移除（但保留代码作为参考）。

---

### Phase 2: Tauri Rust 后端改造

#### 4.2.1 入口文件 `src-tauri/src/main.rs`

```rust
// 替代原 GPUI Application::new().run()
fn main() {
    tauri::Builder::default()
        .setup(|app| {
            // 初始化所有全局状态 (替换 boot_tasks 依赖图)
            init_app_state(app)?;
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::proxy::start_proxy,
            commands::proxy::stop_proxy,
            commands::proxy::get_proxy_status,
            commands::traffic::get_traffic_records,
            commands::traffic::get_traffic_record_detail,
            commands::traffic::clear_traffic,
            commands::traffic::filter_traffic,
            commands::settings::get_settings,
            commands::settings::update_settings,
            commands::pcap::start_capture,
            commands::pcap::stop_capture,
            commands::pcap::list_devices,
            commands::vpn::start_vpn,
            commands::vpn::stop_vpn,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
```

#### 4.2.2 状态管理 `src-tauri/src/state.rs`

将原 GPUI `Global` 状态迁移为 Tauri Managed State：

```rust
use std::sync::Arc;
use tokio::sync::{Mutex, broadcast};

/// 全局应用状态 (替代 GPUI Global)
pub struct AppState {
    pub traffic_store: Arc<Mutex<TrafficStore>>,
    pub service: Arc<Mutex<Service>>,
    pub settings: Arc<Mutex<DaoSettings>>,
    pub traffic_tx: broadcast::Sender<TrafficRecord>,
}

// 在 tauri::Builder::setup() 中:
// app.manage(AppState::new());
```

#### 4.2.3 事件流改造

从 `broadcast::channel` + GPUI observer 改为 Tauri 事件系统：

```rust
// 后端 emit 到前端
app_handle.emit("traffic:new-record", &record)?;
app_handle.emit("service:status-changed", &status)?;
app_handle.emit("settings:changed", &settings)?;

// 前端 listen
await listen<NewRecord>('traffic:new-record', (event) => { ... });
```

#### 4.2.4 IPC Commands 示例

```rust
#[tauri::command]
async fn start_proxy(state: State<'_, AppState>) -> Result<(), String> {
    let mut service = state.service.lock().await;
    service.connect().map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_traffic_records(
    state: State<'_, AppState>,
    filter: Option<TrafficFilter>,
) -> Result<Vec<TrafficRecord>, String> {
    let store = state.traffic_store.lock().await;
    let records = store.filtered_records();
    Ok(records)
}
```

#### 4.2.5 需要从 `app/qianlier/` 迁移的模块

| 原位置 | 迁移至 | 说明 |
|--------|--------|------|
| `app/qianlier/src/service/` | `src-tauri/src/service/` | 整体迁移，去除 GPUI 依赖 |
| `app/qianlier/src/model/` | `src-tauri/src/model/` | 整体迁移，移除 `Global` impl |
| `app/qianlier/src/config.rs` | `src-tauri/src/config.rs` | 整体迁移 |
| `app/qianlier/src/cert_util.rs` | `src-tauri/src/cert_util.rs` | 整体迁移 |
| `app/qianlier/src/boot_tasks.rs` | `src-tauri/src/setup.rs` | 改为 `setup()` 中顺序初始化 |
| `app/qianlier/src/themes.rs` | 前端 CSS 变量 | 不再需要 Rust 主题代码 |
| `app/qianlier/src/log.rs` | `src-tauri/src/log.rs` | 日志初始化 |
| `crates/settings/src/settings_content/dao_settings.rs` | 不变 | 直接引用，但移除 `Global` impl |
| `crates/proxy/` | 不变 | 直接引用 |

#### 4.2.6 DaoSettings 改造

当前 `DaoSettings` 实现了 `impl Global for DaoSettings`，这在 Tauri 中不需要。需要：
- 移除 `Global` impl
- 改为通过 `AppState` 访问，或使用 `tauri::State<Arc<Mutex<DaoSettings>>>`
- `DaoSettings::init()` 中的 `cx.observe_global` 改为在 `setup()` 中手动注册保存逻辑

#### 4.2.7 Service 改造

当前 `Service` 同样实现了 `impl Global for Service`：
- 移除 `Global` impl
- `Service::connect()` 和 `Service::disconnect()` 不再接受 `&mut App`，改为接受 `&mut Self`
- 内部线程 relay（device_relay, traffic_relay）改由 Tokio runtime 管理，通过 Tauri events 推送到前端

#### 4.2.8 TrafficStore 改造

- 移除 `Global` impl
- `TrafficStore::init()` 中的 `cx.spawn` + `cx.observe_global` 改为在 `setup()` 中启动 Tokio 任务
- 自动持久化改为 `Arc<Mutex<TrafficStore>>` 内部处理

---

### Phase 3: Web 前端重建

#### 4.3.1 CSS 设计系统 (从 design-preview.html 提取)

直接复用 `design-preview.html` 中的 `:root` CSS 变量：

```css
:root {
  --bg: #17191d;
  --panel: #202329;
  --panel-raised: #262a31;
  --panel-soft: #2d323b;
  --border: #373c46;
  --text: #e5e7eb;
  --text-muted: #9ca3af;
  --text-dim: #6b7280;
  --blue: #4f8cff;
  --cyan: #22d3ee;
  --green: #35d07f;
  --amber: #f5b84b;
  --red: #f87171;
  --violet: #a78bfa;
  --pink: #f472b6;
  --radius: 6px;
  --mono: "SF Mono", Menlo, Consolas, monospace;
  --sans: -apple-system, BlinkMacSystemFont, "Segoe UI", "PingFang SC", sans-serif;
}
```

#### 4.3.2 组件映射 (design-preview.html → Svelte 组件)

design-preview.html 中每个模式有独立的 HTML 结构。Svelte 实现时采用条件渲染 (`{#if}`) 切换模式面板：

| HTML Section | Svelte Component | 说明 |
|---|---|---|
| `#titlebar` | `<TitleBar />` | 标题 "Qianlier — Traffic Inspector" + 设置/主题按钮 |
| `#toolbar` + `.mode-group` | `<Toolbar />` | 3 个模式按钮 + Start/Stop + 状态指示灯 |
| `.mode-proxy` | `<ProxyPanel />` | 侧边栏 + 内容面板，条件渲染 |
| `.mode-pcap` | `<PcapPanel />` | 包列表表格 + 详情 + Hex 面板 |
| `.mode-vpn` | `<VpnPanel />` | 速度仪表盘 + 隧道状态 + 连接列表 |
| `.statusbar` | `<StatusBar />` | 运行状态 + 请求计数 + 流量统计 |

#### 4.3.3 数据获取架构 (Zustand + Svelte)

Zustand 是框架无关的状态管理库，在 Svelte 中通过 `subscribe` 与 Svelte 的响应式 `$state` rune 集成：

```typescript
// lib/stores/trafficStore.ts (Zustand)
import { create } from 'zustand';
import { listen } from '@tauri-apps/api/event';
import { invoke } from '@tauri-apps/api/core';
import type { TrafficRecord, TrafficFilter } from '$lib/types/traffic';

interface TrafficStore {
  records: TrafficRecord[];
  selectedId: string | null;
  filter: TrafficFilter;
  viewMode: 'tree' | 'list';
  status: ServiceStatus;

  loadRecords: () => Promise<void>;
  selectRecord: (id: string) => void;
  setFilter: (filter: TrafficFilter) => void;
  startListening: () => Promise<void>;
}

export const trafficStore = create<TrafficStore>((set, get) => ({
  records: [],
  selectedId: null,
  filter: {},
  viewMode: 'tree',
  status: 'Idle',

  loadRecords: async () => {
    const records = await invoke<TrafficRecord[]>('get_traffic_records');
    set({ records });
  },

  selectRecord: (id) => set({ selectedId: id }),

  setFilter: (filter) => set({ filter }),

  startListening: async () => {
    await listen<TrafficRecord>('traffic:new-record', (event) => {
      set((state) => ({
        records: [event.payload, ...state.records.slice(0, 4999)]
      }));
    });
    await listen<ServiceStatus>('service:status-changed', (event) => {
      set({ status: event.payload });
    });
  },
}));
```

**Svelte 组件中使用 Zustand：**

```svelte
<!-- lib/components/proxy/SessionList.svelte -->
<script lang="ts">
  import { trafficStore } from '$lib/stores/trafficStore';
  import { onMount } from 'svelte';

  // 通过 subscribe 连接 Zustand store 到 Svelte 响应式
  let records = $derived(trafficStore.getState().records);
  let selectedId = $derived(trafficStore.getState().selectedId);

  // 订阅 Zustand 变化，触发 Svelte 更新
  const unsub = trafficStore.subscribe((state) => {
    records = state.records;
    selectedId = state.selectedId;
  });

  onMount(() => {
    trafficStore.getState().loadRecords();
    trafficStore.getState().startListening();
  });

  onDestroy(() => unsub());
</script>

<div class="records-list">
  {#each records as record}
    <SessionItem {record} selected={record.id === selectedId}
      onclick={() => trafficStore.getState().selectRecord(record.id)} />
  {/each}
</div>
```

#### 4.3.4 IPC 命令接口清单

| Command | 方向 | 参数 | 返回值 |
|---------|------|------|--------|
| `start_proxy` | 前端→后端 | - | `Result<(), String>` |
| `stop_proxy` | 前端→后端 | - | `Result<(), String>` |
| `get_proxy_status` | 前端→后端 | - | `ServiceStatus` |
| `start_pcap` | 前端→后端 | `{ device: string, filter?: string }` | `Result<(), String>` |
| `stop_pcap` | 前端→后端 | - | `Result<(), String>` |
| `list_pcap_devices` | 前端→后端 | - | `Vec<DeviceInfo>` |
| `start_vpn` | 前端→后端 | - | `Result<(), String>` |
| `stop_vpn` | 前端→后端 | - | `Result<(), String>` |
| `get_traffic_records` | 前端→后端 | `{ filter?: TrafficFilter }` | `Vec<TrafficRecord>` |
| `get_traffic_detail` | 前端→后端 | `{ id: String }` | `Option<TrafficRecord>` |
| `clear_traffic` | 前端→后端 | - | `Result<(), String>` |
| `get_settings` | 前端→后端 | - | `DaoSettings` |
| `update_settings` | 前端→后端 | `DaoSettings` | `Result<(), String>` |
| `copy_cert_to_downloads` | 前端→后端 | - | `Result<String, String>` |

| Event | 方向 | Payload |
|-------|------|---------|
| `traffic:new-record` | 后端→前端 | `TrafficRecord` |
| `service:status-changed` | 后端→前端 | `ServiceStatus` |
| `settings:changed` | 后端→前端 | `DaoSettings` |
| `pcap:device-added` | 后端→前端 | `DeviceInfo` |
| `pcap:device-removed` | 后端→前端 | `DeviceInfo` |

#### 4.3.5 前端安全 (CSP)

Tauri 前端是本地文件系统加载的，不需要远程资源（当前所有图标/字体均可本地化），CSP 策略可设为：

```json
// tauri.conf.json
{
  "app": {
    "security": {
      "csp": "default-src 'self'; style-src 'self' 'unsafe-inline'; font-src 'self' data:"
    }
  }
}
```

---

### Phase 4: 配置与构建

#### 4.4.1 Tauri 配置 `src-tauri/tauri.conf.json`

```json
{
  "$schema": "https://raw.githubusercontent.com/tauri-apps/tauri/dev/crates/tauri-config-schema/schema.json",
  "productName": "Qianlier",
  "version": "0.0.1",
  "identifier": "com.fancy2110.qianlier",
  "build": {
    "frontendDist": "../dist",
    "devUrl": "http://localhost:1420",
    "beforeDevCommand": "pnpm dev",
    "beforeBuildCommand": "pnpm build"
  },
  "app": {
    "windows": [
      {
        "title": "Qianlier — Traffic Inspector",
        "width": 1536,
        "height": 864,
        "minWidth": 480,
        "minHeight": 320,
        "titleBarStyle": "Overlay",
        "hiddenTitle": true
      }
    ],
    "security": {
      "csp": "default-src 'self'; style-src 'self' 'unsafe-inline'; font-src 'self' data:"
    }
  },
  "bundle": {
    "active": true,
    "targets": "all",
    "icon": [
      "icons/32x32.png",
      "icons/128x128.png",
      "icons/128x128@2x.png",
      "icons/icon.icns",
      "icons/icon.ico"
    ]
  }
}
```

#### 4.4.2 `src-tauri/Cargo.toml`

```toml
[package]
name = "qianlier"
version = "0.0.1"
edition = "2024"

[lib]
name = "qianlier_lib"
crate-type = ["staticlib", "cdylib", "rlib"]

[build-dependencies]
tauri-build = { version = "2", features = [] }

[dependencies]
tauri = { version = "2", features = [] }
tauri-plugin-shell = "2"
serde = { version = "1", features = ["derive"] }
serde_json = "1"
tokio = { version = "1", features = ["full"] }

# 引用内部 crates
proxy = { path = "../crates/proxy" }
settings = { path = "../crates/settings" }
paths = { path = "../crates/paths" }
# ... 其他需要的 crates
```

#### 4.4.3 前端 `package.json`

```json
{
  "name": "qianlier-frontend",
  "private": true,
  "version": "0.0.1",
  "type": "module",
  "scripts": {
    "dev": "vite dev",
    "build": "vite build",
    "preview": "vite preview",
    "check": "svelte-check --tsconfig ./tsconfig.json",
    "tauri": "tauri"
  },
  "dependencies": {
    "@tauri-apps/api": "^2",
    "@tauri-apps/plugin-shell": "^2",
    "zustand": "^5"
  },
  "devDependencies": {
    "@sveltejs/vite-plugin-svelte": "^5",
    "@tailwindcss/vite": "^4",
    "svelte": "^5",
    "svelte-check": "^4",
    "tailwindcss": "^4",
    "typescript": "~5.7",
    "vite": "^6"
  }
}
```

#### 4.4.4 Vite 配置 `vite.config.ts`

```typescript
import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import tailwindcss from "@tailwindcss/vite";

const host = process.env.TAURI_DEV_HOST;

export default defineConfig(async () => ({
  plugins: [tailwindcss(), svelte()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host ? { protocol: "ws", host, port: 1421 } : undefined,
    watch: { ignored: ["**/src-tauri/**"] },
  },
}));
```

#### 4.4.5 Svelte 入口与 App 根组件

`src/main.ts`：
```typescript
import App from "./App.svelte";
import "./app.css";

const app = new App({ target: document.getElementById("app")! });
export default app;
```

`src/App.svelte`：
```svelte
<script lang="ts">
  import { onMount } from 'svelte';
  import { trafficStore } from '$lib/stores/trafficStore';
  import { serviceStore } from '$lib/stores/serviceStore';
  import { settingsStore } from '$lib/stores/settingsStore';
  import TitleBar from '$lib/components/TitleBar.svelte';
  import Toolbar from '$lib/components/Toolbar.svelte';
  import StatusBar from '$lib/components/StatusBar.svelte';
  import ProxyPanel from '$lib/components/proxy/ProxyPanel.svelte';
  import PcapPanel from '$lib/components/pcap/PcapPanel.svelte';
  import VpnPanel from '$lib/components/vpn/VpnPanel.svelte';

  let mode = $state<'proxy' | 'pcap' | 'vpn'>('proxy');

  onMount(() => {
    trafficStore.getState().startListening();
    serviceStore.getState().startListening();
    settingsStore.getState().loadSettings();

    // 订阅模式变化
    settingsStore.subscribe((s) => { mode = s.network_mode; });
  });
</script>

<div class="app-container">
  <TitleBar />
  <Toolbar />
  <main class="mode-content">
    {#if mode === 'proxy'}
      <ProxyPanel />
    {:else if mode === 'pcap'}
      <PcapPanel />
    {:else if mode === 'vpn'}
      <VpnPanel />
    {/if}
  </main>
  <StatusBar />
</div>
```

---

### Phase 5: 迁移执行步骤

| 步骤 | 内容 | 预估工作量 |
|------|------|-----------|
| S1 | 创建 `src-tauri/` 项目骨架 (`create-tauri-app` 或手动) | 0.5d |
| S2 | 迁移 `crates/settings/src/../dao_settings.rs` — 移除 `impl Global` | 0.5d |
| S3 | 迁移 `app/qianlier/src/service/` → `src-tauri/src/service/` — 去除 GPUI 依赖 | 1d |
| S4 | 迁移 `app/qianlier/src/model/` → `src-tauri/src/model/` — 去除 GPUI 依赖 | 0.5d |
| S5 | 实现 `src-tauri/src/commands/` — 全部 IPC handler | 2d |
| S6 | 实现 Tauri 事件推送 (traffic events, status events) | 1d |
| S7 | 搭建前端项目 (Vite + Svelte + Tailwind CSS) | 0.5d |
| S8 | 提取 `design-preview.html` CSS → `design-tokens.css` + Tailwind 配置 | 0.5d |
| S9 | 实现 `<TitleBar />`, `<Toolbar />`, `<StatusBar />` 组件 | 1d |
| S10 | 实现 Proxy 模式组件 (SessionList + ContentTabs + 8 个子 Tab) | 3d |
| S11 | 实现 Pcap 模式组件 (PacketList + Details + HexViewer + Stats) | 2d |
| S12 | 实现 VPN 模式组件 (Dashboard + Tunnels + Connections + DNS) | 1.5d |
| S13 | 实现设置页面 (Web 版) | 1d |
| S14 | 前后端联调 + 集成测试 | 2d |
| S15 | 打包配置 (macOS codesign, Windows MSI, Linux AppImage) | 1d |
| S16 | 文档 + 清理旧 GPUI 代码 | 0.5d |

**总计约 18 人天**。

---

## 五、风险与假设 (Assumptions & Risks)

### 假设
1. **`crates/proxy/` 不需要重大改动** — 其内部逻辑（hyper server, TLS forwarding, storage）不依赖 GPUI，可以直接引用。
2. **`crates/settings/` 仅需接口层适配** — 移除 `Global` impl 后逻辑不变。
3. **Tauri 2.x 可用** — Tauri 2.0 已于 2024 年发布稳定版。
4. **macOS 为主要目标平台** — 当前代码有 `#[cfg(target_os = "macos")]` 分支，Tauri 原生支持跨平台（Windows/Linux/macOS）。

### 风险
| 风险 | 影响 | 缓解策略 |
|------|------|---------|
| CA 证书安装流程变化 | 中 | macOS 上 CA 证书安装用 `security add-trusted-cert` 命令，Tauri 可通过 `Command` API 调用 |
| 大量实时流量时 IPC 性能瓶颈 | 中 | 前端使用虚拟列表 + 批量推送（最多 5000 条记录），与当前限制一致 |
| pcap 库的系统权限 | 低 | macOS 需 `com.apple.developer.network-capture` entitlement，Tauri 支持自定义 plist |
| 原 app/qianlier 的 settings window 逻辑丢失 | 低 | 改为 Web 内嵌的设置面板或独立窗口 |
| 前端 npm 依赖膨胀 | 低 | 使用 Tailwind + Zustand 等轻量库，避免引入 Ant Design 等重量库 |

---

## 六、验证方案 (Verification)

1. **单元测试**：`crates/proxy/` 和 `crates/settings/` 现有测试应继续通过。
2. **集成测试**：
   - 启动 Tauri 应用，验证三种模式切换无报错。
   - 启动 Proxy 模式，curl 请求通过代理，验证 UI 实时显示。
   - 启动 Pcap 模式，选择网卡，验证数据包列表显示。
3. **UI 一致性检查**：将迁移后的应用与 `design-preview.html` 在浏览器中并排对比。
4. **构建验证**：
   - `pnpm build` (前端) 无错误。
   - `cargo build --release` (后端) 无警告。
   - `tauri build` 可生成 macOS .dmg / .app。
