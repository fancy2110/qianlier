# 合并 Session 为 TrafficRecord，废弃移除 Session

## 一、现状分析

### 1.1 当前结构

```rust
// model/traffic.rs
pub enum TrafficRecord { Pcap{...}, Proxy(proxy::TrafficRecord), Vpn{...} }
// 已有方法: title(), protocol_name(), status_code(), method(), path(), duration_ms(), as_proxy(), Display

// model/mod.rs  
pub enum Session {
    Http { title: String },    // ❌ 从未构造
    Traffic(TrafficRecord),     // ✅ 唯一被使用的变体
    Tcp,                        // ❌ 从未构造
    Udp,                        // ❌ 从未构造
}
// Session 方法全部委托给 TrafficRecord 同名方法，是纯粹的无意义中间层
```

### 1.2 问题

- **冗余中间层**：`Session::Traffic(TrafficRecord)` 增加了不必要的嵌套
- **无效变体**：`Http`/`Tcp`/`Udp` 从未被构造，但分散在 3 个文件的 pattern match 中
- **双重解包**：UI 面板需要 `session.traffic_record().and_then(|r| r.as_proxy())` 才能拿到 proxy 数据
- **`Session` 类型名过于泛化**：容易与 settings 层的 `SessionSettingsContent`、git 的 `AskPassSession` 混淆

### 1.3 影响范围

`Session` 枚举被以下文件引用（共 15 个）：

| 文件 | 使用方式 |
|------|---------|
| `model/mod.rs` | 定义 + `Host` 结构体 |
| `model/session_store.rs` | 存储 `Vec<Rc<Session>>`，构造 `Session::Traffic(...)` |
| `ui/session_list_panel.rs` | `SessionPanelEvent::Selected(Rc<Session>)` + `build_items_from_sessions` |
| `ui/session_list.rs` | `Vec<Rc<Session>>` 字段 |
| `ui/session_item.rs` | `Rc<Session>` 字段 + 4分支 match |
| `ui/content/mod.rs` | `Option<Rc<Session>>` + 调用 `method()/title()/status_code()` 等 |
| `ui/content/overview_tab.rs` | `Option<Rc<Session>>` + `traffic_record()` + `as_proxy()` |
| `ui/content/summary_tab.rs` | 同上 |
| `ui/content/ssl_tab.rs` | 同上 |
| `ui/content/chart_tab.rs` | 同上 |
| `ui/content/payload_tab.rs` | `if let Session::Traffic(record) = s.as_ref()` + `as_proxy()` |
| `ui/content/notes_tab.rs` | `Option<Rc<Session>>`（仅存值，无访问） |
| `ui/content/http_request_content.rs` | `Rc<Session>`（仅存值，无访问） |
| `home.rs` | `SessionPanelEvent::Selected(session)` 匹配 |
| `boot_tasks.rs` | 初始化 `SessionStore` |

---

## 二、设计方案

### 2.1 核心变更

```
变更前:  SessionStore → Vec<Rc<Session>> → Session::Traffic(TrafficRecord) → as_proxy()
变更后:  TrafficStore → Vec<Rc<TrafficRecord>> → 直接使用
```

### 2.2 类型替换表

| 旧类型 | 新类型 |
|--------|--------|
| `Rc<Session>` | `Rc<TrafficRecord>` |
| `Option<Rc<Session>>` | `Option<Rc<TrafficRecord>>` |
| `Vec<Rc<Session>>` | `Vec<Rc<TrafficRecord>>` |
| `&[Rc<Session>]` | `&[Rc<TrafficRecord>]` |
| `SessionPanelEvent::Selected(Rc<Session>)` | `Selected(Rc<TrafficRecord>)` |
| `session: Option<Rc<Session>>` | `record: Option<Rc<TrafficRecord>>` |

### 2.3 重命名

| 旧名称 | 新名称 |
|--------|--------|
| `SessionStore` | `TrafficStore` |
| `set_session()` | `set_record()` |
| `selected_session()` | `selected_record()` |
| `SessionPanel` | `TrafficPanel` (文件名保持) |
| `SessionPanelEvent` | `TrafficPanelEvent` |
| `SessionList` | `TrafficList` |
| `SessionItem` | `TrafficItem` |

---

## 三、实施步骤

### 步骤 1：重命名 `session_store.rs` → `traffic_store.rs`

**新建文件** `model/traffic_store.rs`：
- `SessionStore` → `TrafficStore`
- `sessions: Vec<Rc<Session>>` → `records: Vec<Rc<TrafficRecord>>`
- `add_traffic_record(record)` 中去掉 `Rc::new(Session::Traffic(record))`，改为 `Rc::new(record)`
- `sessions()` → `records()` 返回 `&[Rc<TrafficRecord>]`
- `selected_session()` → `selected_record()` 返回 `Option<Rc<TrafficRecord>>`
- `persist()` 中去掉 `Session::Traffic(record) => match record {` 外层匹配，直接 match `record`
- `load_mock_data()` 中 `Rc::new(Session::Traffic(...))` → `Rc::new(TrafficRecord::Proxy(...))`
- `load_persisted()` 返回 `Vec<Rc<TrafficRecord>>`

### 步骤 2：更新 `model/mod.rs` — 移除 Session 枚举

- 删除整个 `Session` 枚举定义及其 `impl` 块（`title`, `protocol_name`, `traffic_record`, `status_code`, `method`, `path`, `duration_ms`）
- 删除 `Display for Session` 实现
- 删除 `use crate::model::traffic::TrafficRecord;`
- 改为 `pub mod traffic_store;`
- 保留 `Host` 结构体
- 删除不再需要的 `use std::fmt;` 如果 Host 不需要

### 步骤 3：删除旧 `session_store.rs`

删除文件 `model/session_store.rs`

### 步骤 4：更新 `session_list_panel.rs` → UI 层面适配

- `SessionPanel` → `TrafficPanel`（内部结构体名）
- `SessionPanelEvent::Selected(Rc<Session>)` → `TrafficPanelEvent::Selected(Rc<TrafficRecord>)`
- `selected_session: Option<Rc<Session>>` → `selected_record: Option<Rc<TrafficRecord>>`
- `build_items_from_sessions(&[Rc<Session>])` → `build_items_from_records(&[Rc<TrafficRecord>])`，调用 `record.title()`
- 导入：`SessionStore` → `TrafficStore`，`observe_global::<SessionStore>` → `observe_global::<TrafficStore>`
- `SessionList` → `TrafficList` 引用更新

### 步骤 5：更新 `session_list.rs`

- `SessionList` → `TrafficList`
- `_sessions: Vec<Rc<Session>>` → `_records: Vec<Rc<TrafficRecord>>`
- `_matched_sessions: Vec<Rc<Session>>` → `_matched_records: Vec<Rc<TrafficRecord>>`
- `new(Vec<Host>, Vec<Rc<Session>>)` → `new(Vec<Host>, Vec<Rc<TrafficRecord>>)`
- `SessionItem` → `TrafficItem`

### 步骤 6：更新 `session_item.rs`

- `SessionItem` → `TrafficItem`
- `session: Rc<Session>` → `record: Rc<TrafficRecord>`
- `new(..., session: Rc<Session>, ...)` → `new(..., record: Rc<TrafficRecord>, ...)`
- `RenderOnce` 中移除 4 分支 `match session { Session::Http/::Traffic/::Tcp/::Udp }`，改为直接使用 `record` 的方法：
  - `Session::Http { title }` 分支 → 用 `record.title()` 替代
  - `Session::Traffic(record)` 分支 → 直接访问 `record`（已有的 as_proxy 逻辑保留）
  - `Session::Tcp` / `Session::Udp` 分支 → 删除（这些变体从不构造）

### 步骤 7：更新 `home.rs`

- `SessionPanel` → `TrafficPanel`，`SessionPanelEvent` → `TrafficPanelEvent`
- `session_panel` 字段名可保留，只是 Entity 类型变了
- `SessionPanelEvent::Selected(session)` → `TrafficPanelEvent::Selected(record)`
- `panel.set_session(session, cx)` → `panel.set_record(record, cx)`

### 步骤 8：更新 `content/mod.rs`

- `session: Option<Rc<Session>>` → `record: Option<Rc<TrafficRecord>>`
- `set_session(Rc<Session>)` → `set_record(Rc<TrafficRecord>)`
- `render_session_header` → `render_record_header`，内部调用 `record.method()` 等（这些方法已在 TrafficRecord 上）
- 传递给子面板的 `set_session` → `set_record`

### 步骤 9：更新所有 Content 子面板

**overview_tab.rs / summary_tab.rs / ssl_tab.rs / chart_tab.rs**：
- `session: Option<Rc<Session>>` → `record: Option<Rc<TrafficRecord>>`
- `set_session(Rc<Session>)` → `set_record(Rc<TrafficRecord>)`
- `self.session.as_ref().and_then(|s| s.traffic_record()).and_then(|r| r.as_proxy())` 
  → `self.record.as_ref().and_then(|r| r.as_proxy())`

**payload_tab.rs**：
- 同上字段/方法重命名
- `if let Session::Traffic(record) = s.as_ref()` → `if let Some(r) = self.record.as_ref()`
- 去掉外层 `Session` 解包，直接用 `r.as_proxy()`

**notes_tab.rs**：
- 字段和方法重命名为 `record` / `set_record`

**http_request_content.rs**：
- `session: Rc<Session>` → `record: Rc<TrafficRecord>`

### 步骤 10：更新 `boot_tasks.rs`

- `SessionStore` → `TrafficStore`（导入和调用）
- `model::session_store::SessionStore` → `model::traffic_store::TrafficStore`

### 步骤 11：更新 `ui/mod.rs` — 模块声明

确认模块声明都正确指向更新后的类型名（通常不需要改，因为文件名不变，只是内部类型重命名）

### 步骤 12：验证编译

- `cargo check --package Qianlier`

---

## 四、涉及文件变更总结

| 文件 | 操作 |
|------|------|
| `model/traffic_store.rs` | **新建**（从 session_store.rs 迁移） |
| `model/session_store.rs` | **删除** |
| `model/mod.rs` | 修改：删除 Session 枚举，声明 `pub mod traffic_store;`，保留 Host |
| `model/traffic.rs` | **无需改**（TrafficRecord 已完备） |
| `ui/session_list_panel.rs` | 修改：Session→Traffic 重命名，适配 Rc<TrafficRecord> |
| `ui/session_list.rs` | 修改：同上 |
| `ui/session_item.rs` | 修改：移除 4 分支 match，直接使用 TrafficRecord |
| `home.rs` | 修改：类型名更新 |
| `ui/content/mod.rs` | 修改：字段/方法重命名 |
| `ui/content/overview_tab.rs` | 修改：字段/方法重命名，简化解包 |
| `ui/content/summary_tab.rs` | 修改：同上 |
| `ui/content/ssl_tab.rs` | 修改：同上 |
| `ui/content/chart_tab.rs` | 修改：同上 |
| `ui/content/payload_tab.rs` | 修改：字段/方法重命名，简化 pattern match |
| `ui/content/notes_tab.rs` | 修改：字段/方法重命名 |
| `ui/content/http_request_content.rs` | 修改：字段/方法重命名 |
| `boot_tasks.rs` | 修改：导入/调用更新 |
| `ui/mod.rs` | 可能无需改（文件名不变） |
| `service/traffic.rs` | **无需改**（re-export 指向 model::traffic::TrafficRecord） |
