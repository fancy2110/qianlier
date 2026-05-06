# Service 架构重构设计方案

## 一、当前架构分析

### 现状

```
┌─────────────────────────────────────┐
│           Service (门面)             │
│  - is_active: bool                  │
│  - service: Arc<PcapService>        │
│  - connect() / disconnect()         │
│     根据 NetworkMode 分发            │
└──────────┬──────────────────────────┘
           │
    ┌──────┴──────┐
    │             │
┌───▼────────┐  ┌▼──────────────┐
│PcapService │  │ ProxyService  │
│ (Actor模式) │  │ (Global模式)   │
│ pcap.rs    │  │ proxy.rs      │
└────────────┘  └───────────────┘
```

**存在的问题：**
1. `Service` 直接持有 `Arc<PcapService>`，耦合度高
2. `ProxyService` 是独立 Global，与 `Service` 的关系不清晰
3. 没有统一 trait，不同服务的生命周期管理方式不一致
4. `VPNService` 尚未实现，但没有统一的扩展框架
5. 各服务的内部 API 暴露在 pub 级别

---

## 二、目标架构

采用 **策略模式（Strategy Pattern）+ 门面模式（Facade Pattern）**：

```
┌──────────────────────────────────────────────────────────┐
│                       NetAgent                           │
│  (统一接口 - crate 内部可见)                               │
│  + start() -> Result                                      │
│  + stop()                                                 │
│  + is_running() -> bool                                   │
│  + subscribe_traffic() -> Receiver<TrafficRecord>         │
│  + set_filter(filter: FilterConfig)                       │
│  + network_mode() -> NetworkMode                          │
└──────────────────────────────────────────────────────────┘
          ▲                      ▲                   ▲
          │                      │                   │
  ┌───────┴───────┐    ┌────────┴────────┐   ┌──────┴──────┐
  │  PcapService  │    │  ProxyService   │   │ VpnService  │
  │  (pcap.rs)    │    │  (proxy.rs)     │   │ (vpn.rs)    │
  │  pub(crate)   │    │  pub(crate)     │   │pub(crate)   │
  └───────────────┘    └─────────────────┘   └─────────────┘
          │                      │                   │
          └──────────────────────┼───────────────────┘
                                 │
                    ┌────────────┴────────────┐
                    │        Service          │
                    │  (service/mod.rs)       │
                    │  - active: Box<dyn      │
                    │    NetAgent>            │
                    │  - switch(mode)         │
                    │  - pub 对外暴露          │
                    └─────────────────────────┘
```

---

## 三、详细设计

### 3.1 统一接口：`NetAgent`

**文件：** `app/qianlier/src/service/agent.rs`（新建）

```rust
use crate::service::filter::FilterConfig;
use crate::service::traffic::TrafficRecord;
use settings::NetworkMode;
use tokio::sync::mpsc::Receiver;
use anyhow::Result;

/// 网络代理统一接口
/// 所有网络模式（Pcap/Proxy/Vpn）都必须实现此 trait
pub(crate) trait NetAgent: Send + Sync {
    /// 启动代理
    fn start(&mut self) -> Result<()>;

    /// 停止代理
    fn stop(&mut self);

    /// 查询代理是否运行中
    fn is_running(&self) -> bool;

    /// 订阅流量数据，返回异步接收器
    fn subscribe_traffic(&self) -> Receiver<TrafficRecord>;

    /// 设置/更新流量过滤器
    fn set_filter(&mut self, filter: FilterConfig);

    /// 返回当前代理对应的网络模式
    fn network_mode(&self) -> NetworkMode;

    /// 获取代理名称（用于 UI 展示）
    fn name(&self) -> &'static str;
}
```

### 3.2 支撑类型

#### `TrafficRecord` — 流量数据记录

**文件：** `app/qianlier/src/service/traffic.rs`（新建）

```rust
/// 统一的流量数据记录，各代理将原始数据转换为该结构后发送
pub(crate) struct TrafficRecord {
    pub timestamp: chrono::DateTime<chrono::Utc>,
    pub source: String,       // 来源地址
    pub destination: String,  // 目标地址
    pub protocol: String,     // 协议 (HTTP/HTTPS/TCP/UDP...)
    pub method: Option<String>,  // HTTP 方法
    pub path: Option<String>,    // URL 路径
    pub status_code: Option<u16>,
    pub size: u64,
    pub metadata: std::collections::HashMap<String, String>,
}
```

#### `FilterConfig` — 过滤器配置

**文件：** `app/qianlier/src/service/filter.rs`（新建）

```rust
/// 流量过滤器配置
pub(crate) struct FilterConfig {
    pub enabled: bool,
    pub source_ip: Option<String>,
    pub dest_ip: Option<String>,
    pub port: Option<u16>,
    pub protocol: Option<String>,
    pub method: Option<String>,
    pub path_pattern: Option<String>,
    pub status_range: Option<(u16, u16)>,
}
```

### 3.3 `Service` — 服务管理器（门面）

**文件：** `app/qianlier/src/service/mod.rs`（重构）

作为唯一的对外门面，对外暴露 `pub` 接口，内部各代理为 `pub(crate)` 不可见。

```rust
/// 网络服务管理器
/// 作为应用中的全局单例，管理所有网络代理的生命周期
pub struct Service {
    /// 当前激活的代理（使用 trait object 实现多态切换）
    active: Option<Box<dyn NetAgent>>,

    /// 当前网络模式
    current_mode: NetworkMode,

    /// 所有各类型代理的实例池（懒加载/按需创建）
    pcap: Option<PcapService>,
    proxy: Option<ProxyService>,
    vpn: Option<VpnService>,

    /// 全局流量广播通道 — 所有代理的流量汇聚到此
    traffic_tx: tokio::sync::broadcast::Sender<TrafficRecord>,

    /// 全局过滤器配置
    filter_config: FilterConfig,

    /// 代理整体激活状态
    pub is_active: bool,
}
```

**核心方法：**

| 方法 | 说明 |
|------|------|
| `init(cx)` | 初始化管理器，注册全局，创建广播通道 |
| `connect()` | 根据 `current_mode` 启动对应代理 |
| `disconnect()` | 停止当前代理 |
| `switch(mode)` | 切换到新模式：停旧 → 切换 → 按需启新 |
| `subscribe()` | 对外暴露，UI 层通过此订阅获取流量数据 |
| `set_filter(config)` | 设置全局过滤器，同步到当前活跃代理 |
| `all_devices()` | 委托给 PcapService（仅 Pcap 模式有效） |
| `set_target_device(device)` | 委托给 PcapService |

### 3.4 各代理改造

#### `PcapService` 改造

**文件：** `app/qianlier/src/service/pcap.rs`

- 改为 `pub(crate)` 可见性
- 实现 `NetAgent`
- `start()` 复用现有 actor 模式启动逻辑
- `stop()` 通过 `AtomicBool` + channel 发送 `Disconnect` 消息
- `subscribe_traffic()` 从内部 broadcast sender 克隆 receiver
- `set_filter()` 通过 channel 发送 filter 更新消息

#### `ProxyService` 改造

**文件：** `app/qianlier/src/service/proxy.rs`

- 改为 `pub(crate)` 可见性
- 实现 `NetAgent`
- `start()` 从 `Service` 获取配置（通过构造时注入）
- `stop()` 调用 `proxy_runtime.shutdown()`
- `subscribe_traffic()` 暴露流量 channel

#### `VpnService` 新增

**文件：** `app/qianlier/src/service/vpn.rs`（新建）

- `pub(crate)` 可见性
- 实现 `NetAgent`
- 初始阶段 `start()` 返回 "VPN 模式尚未实现" 错误
- 为后续 VPN 功能实现预留完整接口

### 3.5 全局访问模式

```rust
// 对外唯一入口
impl Global for Service {}

// UI 层使用方式
let service = Service::global(cx);
service.is_active
service.connect()
service.disconnect()
service.subscribe()
```

---

## 四、命名对照

| 旧名称 | 新名称 | 原因 |
|--------|--------|------|
| `NetworkServiceTrait` | `NetAgent` | "网络代理"直接表达含义，无多余后缀 |
| `NetworkServiceMgr` | `Service` | 保持原有命名，作为唯一 pub 门面 |
| `trait.rs` | `agent.rs` | 文件名与类型名一致 |
| `connect()/disconnect()` | 保持 | UI 层已习惯此命名 |
| `subscribe_traffic()` | `subscribe()` | 简化，上下文中含义自明 |
| `switch_mode()` | `switch()` | 参数已是 mode 类型 |

---

## 五、文件变更清单

| 操作 | 文件 | 说明 |
|------|------|------|
| **新建** | `app/qianlier/src/service/agent.rs` | `NetAgent` 定义 |
| **新建** | `app/qianlier/src/service/traffic.rs` | `TrafficRecord` 定义 |
| **新建** | `app/qianlier/src/service/filter.rs` | `FilterConfig` 定义 |
| **新建** | `app/qianlier/src/service/vpn.rs` | `VpnService` 骨架实现 |
| **重构** | `app/qianlier/src/service/mod.rs` | `Service` 增加代理池与模式切换 |
| **重构** | `app/qianlier/src/service/pcap.rs` | 改为 `pub(crate)`，实现 `NetAgent` |
| **重构** | `app/qianlier/src/service/proxy.rs` | 改为 `pub(crate)`，实现 `NetAgent` |
| **修改** | `app/qianlier/src/boot_tasks.rs` | 更新初始化引用 |
| **修改** | `app/qianlier/src/title_bar.rs` | 更新引用 |
| **修改** | `app/qianlier/src/ui/status_bar.rs` | 更新引用 |
| **修改** | `app/qianlier/src/ui/device_list.rs` | 更新引用 |
| **修改** | `app/qianlier/src/ui/session_list_panel.rs` | 更新引用 |
| **修改** | `app/qianlier/src/home.rs` | 更新引用 |

---

## 六、设计约束与风险

### 约束
1. **向下兼容**：UI 层接口尽量保持不变，仅替换类型名
2. **零停机切换**：模式切换时先停旧再启新，保证无资源泄漏
3. **线程安全**：`Service` 在 gpui 主线程操作，内部代理在各自线程运行

### 风险
1. **Trait Object 限制**：`Box<dyn NetAgent>` 要求 trait 为 object-safe（已满足）
2. **channel 生命周期**：`subscribe()` 返回的 Receiver 需要合理管理，避免死锁
3. **编译复杂度**：改动涉及 13 个文件，需要分步编译验证

---

## 七、实施步骤

1. 创建支撑类型文件：`traffic.rs`、`filter.rs`
2. 创建 `agent.rs`，定义 `NetAgent`
3. 创建 `vpn.rs`，实现 `VpnService` 骨架
4. 重构 `pcap.rs`：改为 `pub(crate)`，impl `NetAgent`
5. 重构 `proxy.rs`：改为 `pub(crate)`，impl `NetAgent`
6. 重构 `mod.rs`：`Service` 增加代理池与模式切换
7. 更新所有引用文件（boot_tasks、title_bar、status_bar、device_list、session_list_panel、home）
8. 编译验证 + 修复所有编译错误
9. 功能验证（Pcap 模式启动/停止、Proxy 模式启动/停止、模式切换）
