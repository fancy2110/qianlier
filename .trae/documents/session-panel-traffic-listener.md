# SessionPanel 监听 Service 中 TrafficRecord 信息

## 一、现状分析与问题

### 1.1 当前存在两个独立的 TrafficRecord 类型

| 类型 | 位置 | 可见性 | 用途 |
|------|------|--------|------|
| `service::traffic::TrafficRecord` | `app/qianlier/src/service/traffic.rs` | `pub(crate)` | Agent层简化类型：timestamp, source, destination, protocol, method, path, status_code, size, metadata |
| `proxy::TrafficRecord` | `crates/proxy/src/record.rs` | `pub` | 完整HTTP代理记录：id, request(headers/body), response(headers/body), timing, metadata |

这导致以下问题：
- **类型割裂**：Agent层广播 `service::traffic::TrafficRecord`，UI层使用 `proxy::TrafficRecord`，需要一个不存在的反向转换
- **数据丢失**：ProxyService 通过 `convert_record()` 将完整的 `proxy::TrafficRecord` 简化为 service 层类型，丢失大量信息
- **桥接断裂**：Service 的 `traffic_tx` 已创建但从未接收 agent 的数据

### 1.2 当前数据流断裂点

```
Agent → broadcast(service::TrafficRecord) → ❌ 无人桥接 → Service.traffic_tx(空)
                                                              ↓
SessionStore.add_traffic_record(proxy::TrafficRecord) ← ❌ 无人调用
                                                              ↓
SessionPanel ← ❌ 硬编码5000条测试数据
```

### 1.3 受影响文件清单

修改 `service::traffic::TrafficRecord` 类型定义将涉及以下文件：

- `service/traffic.rs` — **定义** (替换为 enum)
- `service/agent.rs` — 导入 + `subscribe()` 返回类型
- `service/mod.rs` — 导入 + `Service.traffic_tx` 类型
- `service/pcap.rs` — 导入 + `PcapService.traffic_tx` + 抓包循环构造
- `service/proxy.rs` — 导入 + `ProxyService.traffic_tx` + `convert_record()`
- `service/vpn.rs` — 导入 + `VpnService` 相关类型
- `model/mod.rs` — 导入 + `Session::Traffic` 变体
- `model/session_store.rs` — 导入 + `add_traffic_record()` 签名 + `persist()`
- `ui/session_list.rs` — 间接影响 (通过 Session)
- `ui/session_item.rs` — 间接影响 (通过 Session 方法)

---

## 二、设计方案：统一 TrafficRecord Enum

### 2.1 核心思想

用一个 **enum** 统一 `service::traffic::TrafficRecord` 和 `proxy::TrafficRecord`，消除类型割裂和转换损耗。

### 2.2 新类型定义

**位置**：新建 `app/qianlier/src/model/traffic.rs`

```rust
use std::collections::HashMap;

/// 统一的流量记录类型，适配不同数据源
#[derive(Debug, Clone)]
pub enum TrafficRecord {
    /// Pcap 抓包捕获的原始网络流量（仅含包头信息）
    Pcap {
        timestamp: chrono::DateTime<chrono::Utc>,
        source: String,
        destination: String,
        protocol: String,
        size: u64,
        metadata: HashMap<String, String>,
    },
    /// HTTP 代理捕获的完整请求/响应记录
    Proxy(proxy::TrafficRecord),
    /// VPN 模式捕获的流量（与 Pcap 结构类似）
    Vpn {
        timestamp: chrono::DateTime<chrono::Utc>,
        source: String,
        destination: String,
        protocol: String,
        size: u64,
        metadata: HashMap<String, String>,
    },
}

impl TrafficRecord {
    /// 创建新的 Pcap 记录
    pub fn new_pcap() -> Self { ... }
    /// 创建新的 Vpn 记录
    pub fn new_vpn() -> Self { ... }

    // 便捷访问方法，屏蔽内部枚举差异
    pub fn title(&self) -> &str { ... }
    pub fn protocol_name(&self) -> &str { ... }
    pub fn status_code(&self) -> Option<u16> { ... }
    pub fn method(&self) -> &str { ... }
    pub fn path(&self) -> &str { ... }
    pub fn duration_ms(&self) -> Option<u64> { ... }
    pub fn source_type(&self) -> &str { ... }
}
```

### 2.3 各变体对比

| 字段 | Pcap | Proxy | Vpn |
|------|------|-------|-----|
| timestamp | ✅ | ✅ (timing.start_time) | ✅ |
| source | ✅ | ✅ (metadata.client_addr) | ✅ |
| destination | ✅ | ✅ (scheme://host/path) | ✅ |
| method | ❌ | ✅ (request.method) | ❌ |
| path | ❌ | ✅ (request.path) | ❌ |
| status_code | ❌ | ✅ (response.status_code) | ❌ |
| headers | ❌ | ✅ (request/response.headers) | ❌ |
| body | ❌ | ✅ (request/response.body) | ❌ |
| tls_info | ❌ | ✅ (metadata.tls_enabled) | ❌ |
| duration | ❌ | ✅ (timing.total_duration_ms) | ❌ |
| id | ❌ | ✅ | ❌ |

便捷方法对缺失字段返回默认/空值即可。

### 2.4 模块组织

```
model/
├── mod.rs           # 原有内容 + pub mod traffic; use traffic::TrafficRecord;
└── traffic.rs       # 新文件：TrafficRecord enum 定义 + 便捷方法
```

`model/mod.rs` 中删除 `use proxy::TrafficRecord;`，改为 `use crate::model::traffic::TrafficRecord;`

`service/traffic.rs` 删除整个文件，或改为：
```rust
// Re-export from model layer
pub(crate) use crate::model::traffic::TrafficRecord;
```

### 2.5 `Session` 方法适配

`Session` 的方法（`title()`, `protocol_name()`, `status_code()` 等）改为委托给 `TrafficRecord` 的同名方法：

```rust
impl Session {
    pub fn title(&self) -> &str {
        match self {
            Session::Http { title } => title.as_str(),
            Session::Traffic(record) => record.title(),    // 委托
            Session::Tcp => "TCP",
            Session::Udp => "UDP",
        }
    }
    // 其他方法同理...
}
```

---

## 三、实施步骤

### 步骤 1：创建 `model/traffic.rs` — 定义统一 TrafficRecord enum

- 新建文件 `app/qianlier/src/model/traffic.rs`
- 定义 `pub enum TrafficRecord { Pcap{...}, Proxy(proxy::TrafficRecord), Vpn{...} }`
- 实现所有便捷方法：`title()`, `protocol_name()`, `status_code()`, `method()`, `path()`, `duration_ms()`, `source_type()`
- 实现 `Display` trait
- 实现 `new_pcap()` 和 `new_vpn()` 构造函数

### 步骤 2：更新 `model/mod.rs`

- 添加 `pub mod traffic;`
- 将 `use proxy::TrafficRecord;` 替换为 `use crate::model::traffic::TrafficRecord;`
- 更新 `Session::Traffic(TrafficRecord)` 变体中的类型
- 更新所有 `Session` 方法，改为委托给 `TrafficRecord` 同名方法
- 更新 `Display for Session` 实现

### 步骤 3：重构 `service/traffic.rs` → 改为 re-export

- 删除原有 `struct TrafficRecord` 定义
- 改为 `pub(crate) use crate::model::traffic::TrafficRecord;`
- 这样所有 service 层文件无需修改 import 路径

### 步骤 4：更新 Agent 层代码

**`service/pcap.rs`**:
- 抓包循环中将 `TrafficRecord::new()` 替换为 `TrafficRecord::new_pcap()`
- `PcapService.traffic_tx` 类型自动适配（因为 `TrafficRecord` 现在是同一个 enum）

**`service/proxy.rs`**:
- `convert_record()` 改为 `fn convert_record(record: proxy::TrafficRecord) -> TrafficRecord` 返回 `TrafficRecord::Proxy(record)`
- 注意：这里不再做字段级转换，直接包裹完整的 `proxy::TrafficRecord`，**保留全部信息**
- 删除原有的手动字段映射代码

**`service/vpn.rs`**:
- 构造记录时使用 `TrafficRecord::new_vpn()`

### 步骤 5：Service 中桥接流量记录

**`service/mod.rs` — `connect_inner()`**:

参照现有的设备事件桥接模式，添加流量记录的桥接：

```rust
fn connect_inner(&mut self, dao: &DaoSettings) {
    // ... 现有的设备事件桥接代码保持不变 ...

    // 新增：流量记录桥接（参照设备事件桥接）
    let service_traffic_tx = self.traffic_tx.clone();
    let handle = self.rt.handle().clone();
    let mut agent_traffic_rx = agent.subscribe();  // mpsc::Receiver<TrafficRecord>
    std::thread::spawn(move || {
        handle.block_on(async move {
            while let Some(record) = agent_traffic_rx.recv().await {
                let _ = service_traffic_tx.send(record);
            }
        });
    });

    // ... 现有的 agent.start() 代码 ...
}
```

### 步骤 6：更新 `model/session_store.rs`

- 删除 `use proxy::TrafficRecord;`，改为 `use crate::model::traffic::TrafficRecord;`
- `add_traffic_record()` 签名更新为接受 `crate::model::traffic::TrafficRecord`
- `persist()` 中适配：匹配 `TrafficRecord::Proxy(r)` 时提取字段，其他变体跳过（或使用默认值）

### 步骤 7：SessionPanel 监听 Service 流量广播

**`ui/session_list_panel.rs`**:

7.1 在 `SessionPanel` 结构体中添加异步任务句柄：
```rust
pub struct SessionPanel {
    // ... 现有字段 ...
    _traffic_task: gpui::Task<()>,
}
```

7.2 在 `SessionPanel::new()` 中初始化流量监听（使用 `cx.spawn()` + `subscribe()` 模式，参照 `device_list.rs` 中 `ModePanel` 的设备监听）：

```rust
let mut traffic_rx = Service::global(cx).subscribe();
let traffic_task = cx.spawn(async move |this, cx| {
    while let Ok(record) = traffic_rx.recv().await {
        this.update(cx, |panel, cx| {
            let store = SessionStore::global_mut(cx);
            store.add_traffic_record(record);
            cx.notify();
        })?;
    }
});
```

7.3 添加 `cx.observe_global::<SessionStore>()` 订阅，当 store 更新时自动刷新列表。

7.4 移除硬编码的 5000 条测试数据（`build_file_items` 和 `load_sessions`），改用 SessionStore 数据初始化列表。

### 步骤 8：验证编译

- `cargo check --package qianlier` 或 `cargo build`

---

## 四、涉及文件变更总结

| 文件 | 操作 | 说明 |
|------|------|------|
| `model/traffic.rs` | **新建** | 统一 `TrafficRecord` enum + 便捷方法 |
| `model/mod.rs` | 修改 | 声明 `pub mod traffic`，更新导入和 `Session` |
| `model/session_store.rs` | 修改 | 更新 `add_traffic_record()` 类型和实现 |
| `service/traffic.rs` | **重构** | 删除 struct，改为 re-export model 层的 enum |
| `service/agent.rs` | **无需改** | 因为 `service/traffic.rs` re-export，import 不变 |
| `service/mod.rs` | 修改 | `connect_inner()` 添加流量桥接 |
| `service/pcap.rs` | 修改 | 抓包循环使用 `new_pcap()` |
| `service/proxy.rs` | 修改 | `convert_record()` 改为直接包裹 |
| `service/vpn.rs` | 修改 | 使用 `new_vpn()` |
| `ui/session_list_panel.rs` | 修改 | 添加流量监听、移除测试数据 |
| `ui/session_item.rs` | **无需改** | 通过 `Session` 方法间接访问，自动适配 |
| `ui/session_list.rs` | **无需改** | 通过 `Session` / `SessionStore` 间接访问 |

