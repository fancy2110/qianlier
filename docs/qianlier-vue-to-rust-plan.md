# Qianlier UI 框架重构 — 技术实施方案

> 基于 `demo/` Vue 原型交互验证，指导 Rust/GPUI 代码重构。
> 目标：组件粒度小、职责单一、状态中心化、易于维护。

---

## 1. 组件树映射

Vue 原型中 29 个组件按职责分为 6 层。以下逐一映射到 Rust/GPUI 的 `Entity` 结构：

```
App.vue  →  Home (已有, app/qianlier/src/home.rs)
│
├─ AppTitleBar.vue        →  title_bar::AppTitleBar      (已有, 微调)
├─ AppToolbar.vue          →  ui::toolbar::ToolBar        (重构)
├─ AppStatusBar.vue        →  ui::status_bar::StatusBar   (已有, 微调)
│
├─ SidebarPanel.vue        →  ui::session_list_panel::TrafficPanel  (重构)
│  ├─ SidebarHeader.vue    →  内联 render 方法
│  ├─ SidebarSearch.vue    →  内联 render 方法
│  ├─ SidebarFilters.vue   →  内联 render 方法
│  ├─ SidebarViewToggle.vue→  内联 render 方法
│  ├─ RecordItem.vue       →  抽取为函数 render_record_row()
│  ├─ RecordList.vue       →  内联 render_sequence_view()
│  └─ RecordTree.vue       →  内联 render_structure_view()
│
├─ DetailPanel.vue         →  ui::content::ContentPanel   (重构)
│  ├─ RequestHeader.vue    →  内联 render_record_header()
│  ├─ TabBar.vue           →  使用 gpui_component::TabBar (已有)
│  └─ TabContent.vue       →  动态分发 (已有)
│     ├─ OverviewTab.vue   →  ui::content::overview_tab
│     ├─ RequestTab.vue    →  ui::content::request_tab
│     ├─ ResponseTab.vue   →  ui::content::response_tab
│     ├─ HeadersTab.vue    →  ui::content::summary_tab
│     ├─ CookiesTab.vue    →  ui::content::cookie_tab
│     ├─ SslTab.vue        →  ui::content::ssl_tab
│     ├─ TimingTab.vue     →  ui::content::chart_tab
│     └─ NotesTab.vue      →  ui::content::notes_tab
│
├─ ContextMenu.vue         →  内联 TrafficPanel::render_context_menu()
├─ SettingsModal.vue       →  ui::settings_window::SettingsWindow (已有)
└─ AppToast.vue            →  Root::render_notification_layer()   (已有)
```

**原则**：
- Sidebar 子组件（Header/Search/Filters/ViewToggle）是纯渲染块，**不拆独立 Entity**，直接在 `TrafficPanel::render()` 中调用方法
- `RecordItem` 拆为独立函数 `fn render_record_row(record, selected, cx) -> impl IntoElement`
- 8 个 Tab 已是独立 Entity，保持不变
- 右键菜单保持为 `TrafficPanel` 内部方法

---

## 2. 状态管理中心化

当前问题：状态散落在 `TrafficPanel`、`TrafficStore`、`ToolBar` 中，多处维护副本。

### 2.1 Pinia Store → GPUI Global

Vue 原型用单一 Pinia store 管理全部状态。Rust 对应方案：

```
┌─────────────────────────────────────────────────┐
│  TrafficStore (Global, model/traffic.rs)         │
│  ─────────────────────────────────────────────── │
│  records: Vec<Rc<TrafficRecord>>                 │
│  selected_id: Option<String>                     │
│  filter: TrafficFilter                           │
│  view_mode: ViewMode                             │
│  mode: NetworkMode                               │
│  running: bool                                   │
│  settings_open: bool                             │
│  active_tab: usize                               │
│  context_menu: Option<ContextMenuState>           │
│  toasts: Vec<String>  (或通过 Service 管理)      │
│                                                   │
│  // computed                                     │
│  filtered_records() -> Vec<Rc<TrafficRecord>>     │
│  selected_record() -> Option<Rc<TrafficRecord>>   │
│  tree_data() -> Vec<TreeHost>                     │
│  total_size() -> u64                              │
│  avg_duration() -> u64                            │
└─────────────────────────────────────────────────┘
```

### 2.2 迁移对照

| 当前散落位置 | 迁移目标 |
|-------------|---------|
| `TrafficPanel.filter` / `.host_search` / `.tls_filter` | `TrafficStore.filter: TrafficFilter` |
| `TrafficPanel.view_mode` | `TrafficStore.view_mode` |
| `TrafficPanel.selected_record` | `TrafficStore.selected_id` (用 id 查询) |
| `ToolBar.is_running` / `.current_mode` | `TrafficStore.running` / `TrafficStore.mode` |
| `Service.is_active` | `TrafficStore.running` (单一真值源) |
| `ContentPanel.record` | 通过 `TrafficStore.selected_record()` 计算 |

### 2.3 变更后 TrafficStore 结构

```rust
pub struct TrafficStore {
    records: Vec<Rc<TrafficRecord>>,
    selected_id: Option<String>,
    filter: TrafficFilter,
    view_mode: ViewMode,
    mode: NetworkMode,
    running: bool,
    active_tab: usize,
    context_menu: Option<ContextMenuState>,
    persist_path: PathBuf,
    dirty: bool,
}

// 计算属性
impl TrafficStore {
    pub fn filtered_records(&self) -> Vec<Rc<TrafficRecord>> { .. }
    pub fn selected_record(&self) -> Option<Rc<TrafficRecord>> { .. }
    pub fn tree_data(&self) -> Vec<TreeHost> { .. }
}
```

---

## 3. 组件实现规格

### 3.1 AppTitleBar (title_bar.rs)

```
┌──────────────────────────────────────────────────┐
│ ● ● ●    Qianlier Network Inspector     ◐  ⚙    │
└──────────────────────────────────────────────────┘
```

**职责**：显示窗口标题 + 主题切换 + 设置入口

**状态依赖**：`useTheme` composable → 通过 `DaoSettings` 或独立 global 管理

**改动**：
- 移除原有的 gear 外多余 icon，保留 `◐` 主题切换 + `⚙` 设置
- 布局：`grid_template_columns: 110px 1fr 110px`

### 3.2 AppToolbar (toolbar.rs) — 重构

```
┌──────────────────────────────────────────────────┐
│ [Proxy|PCAP|VPN]          [▶ Start] [⏸ Pause]   │
└──────────────────────────────────────────────────┘
```

**改动**：
- 移除 `status_pill`（状态指示器 + 端口）→ 移至 StatusBar
- 移除 `search` → 移至 Sidebar
- 移除 `Clear` → 移至 Sidebar header
- 模式 segment 放在左侧
- Start/Pause 放在右侧
- 移除 `ToolBarEvent` 事件，改为直接操作 `TrafficStore`

**新 ToolBar 结构**：
```rust
pub struct ToolBar {
    focus_handle: FocusHandle,
    _subscriptions: Vec<Subscription>,  // 仅 observe TrafficStore
}
```

**render**：从 `TrafficStore` 读取 `mode`/`running`，按钮直接调用 `store.set_mode()` / `store.toggle_running()`

### 3.3 SidebarPanel / TrafficPanel (session_list_panel.rs) — 重构

```
┌──────────────────────────────────┐
│ REQUESTS               [count]   │  ← SidebarHeader
│                          [✕ Clear]│
├──────────────────────────────────┤
│ ⌕ Filter host, path, status...   │  ← SidebarSearch
├──────────────────────────────────┤
│ [All] [2xx] [3xx] [4xx] [5xx] [🔒]│  ← SidebarFilters
├──────────────────────────────────┤
│ [ ☰ List | ⊞ Tree ]             │  ← SidebarViewToggle
├──────────────────────────────────┤
│ ▼ api.github.com          (3)    │  ← RecordTree
│   ▼ /repos                       │
│     GET /repos/zed...  200  234ms│
│ ...                              │
└──────────────────────────────────┘
```

**职责**：
- `render_sidebar_header()` — "REQUESTS" 标签 + count badge + Clear 按钮
- `render_search()` — 搜索输入框，绑定 `store.query`
- `render_filter_bar()` — 过滤芯片，绑定 `store.filter`
- `render_view_toggle()` — 视图切换 `store.view_mode`
- `render_records()` — 根据 `store.view_mode` 分发 List / Tree
- `render_context_menu()` — 右键菜单

**关键：记录行渲染函数**
```rust
fn render_record_row(
    record: &TrafficRecord,
    selected: bool,
    compact: bool,  // true = tree leaf, false = list row
    cx: &Context<TrafficPanel>,
) -> impl IntoElement
```

**清除选择交互**：
- Clear 按钮 → `store.clear_all()` 清空 records + 重置 filter/query
- 模式切换不丢失选择（通过 `record.id` UUID 稳定引用）

### 3.4 DetailPanel / ContentPanel (content/mod.rs) — 微调

```
┌──────────────────────────────────────────────┐
│ GET  https://api.github.com/repos/...  200  🔒│  ← RequestHeader
│ 234ms          [⌘ cURL] [↺ Replay]          │
├──────────────────────────────────────────────┤
│ Overview | Request | Response | Headers | ... │  ← TabBar
├──────────────────────────────────────────────┤
│                                              │
│  [Overview Grid / Tab Content]               │  ← TabContent
│                                              │
└──────────────────────────────────────────────┘
```

**职责**：
- `render_record_header()` — 显示 method badge + URL + status + TLS + 时长 + cURL/Replay 按钮
- TabBar — 已有 `gpui_component::TabBar`，绑定 `store.active_tab`
- TabContent — 已有 8 个独立 Entity Panel，通过 `store.selected_record()` 获取数据

**改动**：
- 移除 `ContentPanel.record` 字段，改为从 `TrafficStore::selected_record()` 获取
- cURL/Replay 按钮直接调用 `clipboard::copy_as_curl()` + toast
- 通知层使用已有的 `Root::render_notification_layer()`

### 3.5 AppStatusBar (status_bar.rs) — 微调

```
┌──────────────────────────────────────────────────────────┐
│ ● Running | 8 requests | ↑ 1.2MB ↓ 3.8MB     Avg 234ms │
└──────────────────────────────────────────────────────────┘
```

**改动**：
- 移除重复的端口/模式信息（已在 Toolbar 的 segment 中可见）
- 保留 `● Running / ○ Idle` + 记录数 + 流量统计 + 平均延迟
- 添加 `⚠ N dropped` 当丢包 > 0 时
- 直接从 `TrafficStore` 读取全部数据

### 3.6 ContextMenu — 保持内联

右键菜单仍在 `TrafficPanel` 内部实现（位置状态在 `TrafficStore.context_menu` 中），四个菜单项：
- `⌕ Copy URL` — `clipboard::copy_url()` + toast
- `⌘ Copy cURL` — `clipboard::copy_as_curl()` + toast
- `⊕ Focus Host` — 设置 `store.query = record.host`，关闭菜单
- `↓ Export HAR` — `proxy::har::export_har()` + 写文件 + toast

### 3.7 SettingsModal — 已有

使用已有 `SettingsWindow` 实现，从 `TrafficStore.settings_open` 控制显隐。

### 3.8 Toast — 已有

使用 `Root::render_notification_layer()` 或已有的 notification 机制。

---

## 4. 布局网格规格

### 4.1 主窗口

```
app-window: grid-template-rows: 38px 46px 1fr 28px
  ├── titlebar (38px)
  ├── toolbar (46px)
  ├── workspace (1fr)
  │   ├── sidebar: 232px .. 292px
  │   └── detail: 1fr
  └── statusbar (28px)
```

### 4.2 Sidebar 网格

```
sidebar: grid-template-rows: auto auto auto auto 1fr
  ├── header (auto)
  ├── search (auto)
  ├── filters (auto)
  ├── view-toggle (auto)
  └── records (1fr, overflow-y: auto)
```

### 4.3 Detail 网格

```
detail: grid-template-rows: auto auto 1fr
  ├── request-header (auto)
  ├── tabs (auto)
  └── tab-content (1fr, overflow-y: auto)
```

### 4.4 关键尺寸

| 元素 | 高度 | 字号 |
|------|------|------|
| Titlebar | 38px | — |
| Toolbar | 46px | — |
| StatusBar | 28px | 12px |
| Segmented (mode) | 30px | 12px |
| Segmented (view) | 28px | 12px |
| Button (Start/Pause) | 28px | 12px |
| Clear btn | 22px | 11px |
| Search bar | 30px | 12px |
| Filter chip | 24px | 12px |
| Method badge | 20px | 10px |
| Record row (list) | min-height 44px | host 12px / path 11px |
| Record row (tree) | min-height 36px | path 12px |
| Tab | 36px | 12px |
| Card title | — | 12px |
| Timing row | — | 11px/10px |
| Code block | — | 11px |

### 4.5 色值规范

| Token | Dark | Light |
|-------|------|-------|
| `--window-bg` | `#17191d` | `#f8f9fa` |
| `--panel` | `#202329` | `#ffffff` |
| `--panel-raised` | `#262a31` | `#f1f3f5` |
| `--panel-soft` | `#2d323b` | `#e9ecef` |
| `--border` | `#373c46` | `#dee2e6` |
| `--border-soft` | `rgba(255,255,255,0.07)` | `rgba(0,0,0,0.04)` |
| `--text` | `#e5e7eb` | `#212529` |
| `--text-muted` | `#9ca3af` | `#6c757d` |
| `--text-dim` | `#6b7280` | `#adb5bd` |
| `--blue` | `#4f8cff` | — |
| `--cyan` | `#22d3ee` | — |
| `--green` | `#35d07f` | — |
| `--amber` | `#f5b84b` | — |
| `--red` | `#f87171` | — |
| `--violet` | `#a78bfa` | — |

---

## 5. 数据流

### 5.1 写入路径（用户操作）

```
用户点击 → Entity 方法 → TrafficStore::global_mut(cx).action()
                                       ↓
                                cx.notify() 触发 observe_global
                                       ↓
                          所有订阅者 → cx.notify() → 重渲染
```

### 5.2 读取路径（渲染）

```
TrafficPanel::render()
  ├── store.filtered_records()     →  List / Tree 数据
  ├── store.selected_record()      →  高亮 + Detail 数据
  ├── store.view_mode / filter / query →  UI 状态
  └── store.running / mode         →  Toolbar 状态

ToolBar::render()
  ├── store.mode                   →  模式 segment
  └── store.running                →  Start/Pause 按钮文字

StatusBar::render()
  ├── store.running                → ●/○
  ├── store.filtered_records()     →  计数 + 流量
  └── store.avg_duration()         →  平均延迟

DetailPanel::render()
  └── store.selected_record()     →  8 个 Tab 数据
```

### 5.3 跨面板事件（保留）

```rust
// Home 中订阅 TrafficPanel 事件 → 传递给 ContentPanel
cx.subscribe(&session_panel, |_this, _emitter, event, cx| {
    // event: TrafficPanelEvent::Selected(record)
});
```

---

## 6. 任务拆解

### Task G1: 迁移状态到 TrafficStore（1-2h）

**文件**：`app/qianlier/src/model/traffic.rs`

1. 添加字段：`selected_id`, `filter`, `view_mode`, `mode`, `running`, `active_tab`, `context_menu`
2. 实现 computed 方法：`filtered_records()`, `selected_record()`, `tree_data()`
3. 实现 action 方法：`select()`, `set_filter()`, `set_view()`, `set_query()`, `set_mode()`, `toggle_running()`, `clear_all()`
4. 移除旧的 `selected_index` 字段（如还存在）

### Task G2: 重构 ToolBar（1h）

**文件**：`app/qianlier/src/ui/toolbar.rs`

1. 移除 `is_running`, `current_mode`, `search_text` 字段
2. 移除 `Clear`、`SearchChanged` 事件和相关 handler
3. 移除 status-pill、search input、Clear 按钮的渲染
4. 模式 segment 移到左侧，Start/Pause 移到右侧（spacer 在中间）
5. 按钮点击直接调用 `TrafficStore::global_mut(cx)`

### Task G3: 重构 TrafficPanel（2-3h）

**文件**：`app/qianlier/src/ui/session_list_panel.rs`

1. 移除 `status_filter`, `host_search`, `tls_filter`, `view_mode`, `selected_record` 字段 → 从 store 读取
2. 拆分 render 为命名方法：`render_sidebar_header()`, `render_search()`, `render_filter_bar()`, `render_view_toggle()`
3. 抽取 `fn render_record_row()` 作为 List/Tree 共用的行渲染函数
4. Tree 默认视图（`view_mode = Tree`）
5. 搜索输入框渲染在 header 和 filter 之间
6. Clear 按钮在 header 右侧
7. 移除 sidebar footer
8. 确保 List/Tree 切换保持选择

### Task G4: 微调 ContentPanel + Tabs（0.5h）

**文件**：`app/qianlier/src/ui/content/mod.rs`

1. 移除 `ContentPanel.record` 字段
2. `render_record_header()` 从 `TrafficStore::selected_record()` 获取数据
3. Tab 点击绑定 `store.active_tab`

### Task G5: 微调 StatusBar（0.5h）

**文件**：`app/qianlier/src/ui/status_bar.rs`

1. 移除重复的 mode/port 显示
2. 添加 `⚠ N dropped` 显示
3. 全部数据从 `TrafficStore` 读取

### Task G6: 微调 TitleBar（0.5h）

**文件**：`app/qianlier/src/title_bar.rs`

1. 主题切换使用已有的 `Theme::change()` 或新逻辑
2. 设置按钮保持已有功能

### Task G7: 对齐色值与尺寸（1h）

遍历所有渲染代码，对照第 4 节的规格表调整：
- 字号：body 12px, path 11px, 图标 15px/14px, card-title 12px, statusbar 12px
- 高度：toolbar 46px, segmented 30px, btn 28px, chip 24px
- Danger 按钮 hover 背景 `rgba(248,113,113,0.12)`

### Task G8: 亮色主题支持（1h）

基于已有的 `gpui_component::Theme::change()` 机制，注册亮色主题的色值映射。

### Task G9: 端到端验证（1h）

1. `cargo check -p Qianlier` — 0 error
2. `cargo test --workspace` — 全部通过
3. 人工验证：启动 → 切换模式 → 筛选 → 选记录 → 切 Tab → 右键菜单 → 清空 → 主题切换
4. 对照 `design-preview.html` 逐区对比

---

## 7. 风险与注意事项

1. **GPUI global 的 observe 性能** — `TrafficStore` 变化频繁（每条新记录都 notify），需要确保 render 不会过度重建整个树。建议 List/Tree 使用虚拟滚动（`gpui_component::list` 已有支持）。

2. **选择状态保持** — 使用 `record.id` (UUID) 而非向量索引，已在 B4 task 中实现，后续重构不应破坏此逻辑。

3. **Service 与 TrafficStore 的关系** — Service 的 `connect()` 受 settings 影响，settings 变更需通知 Store 更新 mode。保持现有 Service → TrafficStore 的单向数据流。

4. **向后兼容** — 重构应分步提交，每个 Task 独立可编译、可验证，避免大爆炸式修改。
