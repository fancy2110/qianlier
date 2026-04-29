# 网络模式切换功能实现计划

## 背景

当前工程具备两项网络监听能力：

1. **Pcap 设备抓包模式**：通过 `CoreService`（`app/qianlier/src/service/core.rs`）实现，基于 `pcap` crate 监听指定网络设备的流量包。已在标题栏 Connect/Disconnect 联动，可正常工作。

2. **HTTP/HTTPS 代理模式**：通过 `crates/proxy` 实现了完整的 `ProxyRuntime`（反向代理、负载均衡、流量录制存储等），`ProxyService`（`app/qianlier/src/service/proxy.rs`）目前仅是一个空壳（只保存 `running: bool`），未与代理运行时集成。设置面板（`app/qianlier/src/ui/settings/proxy.rs`）已有完整的代理配置 UI。

**目标**：在应用程序窗口的「设置」区域提供两种模式的切换能力，让用户可以根据需求选择使用 Pcap 抓包还是 HTTP 代理服务。

---

## 实现步骤

### 步骤 1：在 `DaoSettings` 中添加 `network_mode` 字段

**文件**：`crates/settings/src/settings_content/dao_settings.rs`

**操作**：
- 在 `DaoSettings` 结构体中添加字段：
  ```rust
  /// Network monitoring mode: "pcap" (device capture) or "proxy" (HTTP proxy service)
  /// Default: "pcap"
  pub network_mode: String,
  ```
- 在 `Default` 实现中将 `network_mode` 默认值设为 `"pcap".to_string()`

由于 `DaoSettings` 已派生 `Serialize/Deserialize`，新增的字段会自动参与持久化（JSON 文件读写 + observe_global 自动保存），无需额外处理。

---

### 步骤 2：在设置面板添加「Network Mode」下拉选择

**文件**：`app/qianlier/src/ui/settings/proxy.rs`

**操作**：
- 在 `proxy_setting_page` 方法中，在现有的 `"HTTP Proxy"` group 之前，新增一个 `SettingGroup`：

```rust
SettingGroup::new()
    .title("Network Mode")
    .items(vec![
        SettingItem::new(
            "Capture Mode",
            SettingField::dropdown(
                vec![
                    ("pcap".into(), "Pcap Capture (Device)".into()),
                    ("proxy".into(), "HTTP Proxy Service".into()),
                ],
                |cx: &App| SharedString::from(DaoSettings::global(cx).network_mode.clone()),
                |val: SharedString, cx: &mut App| {
                    debug!("Setting network_mode to {}", val);
                    DaoSettings::global_mut(cx).network_mode = val.to_string();
                },
            ),
        )
        .description(
            "Select the network monitoring mode: Pcap Capture listens on a network device; \
             HTTP Proxy Service runs a local proxy server to intercept traffic.",
        ),
    ]),
```

`(value, label)` 对中，`"pcap"` / `"proxy"` 是内部存储值，`"Pcap Capture (Device)"` / `"HTTP Proxy Service"` 是用户在 UI 中看到的显示文本。

---

### 步骤 3：增强 `ProxyService`，使其能真正启动/停止代理运行时

**文件**：`app/qianlier/src/service/proxy.rs`

**当前状态**：
```rust
pub struct ProxyService {
    running: bool,
}
```

**目标**：
```rust
use std::sync::Arc;
use tokio::sync::Mutex;
use proxy_lib::{ProxyRuntime, ProxyOptions, ProxyConfig};
use tokio_util::sync::CancellationToken;

pub struct ProxyService {
    runtime: Option<Arc<ProxyRuntime>>,
    cancel_token: Option<CancellationToken>,
    traffic_rx: Option<...>,
    running: bool,
}
```

**新增方法**：
- `start(config: ProxyConfig) -> Result<()>`：在后台 tokio 任务中启动代理，保存 `ProxyRuntime` 和 `CancellationToken`
- `stop()`：取消 token，等待代理关闭
- `is_running() -> bool`：保持现有 API

**关键细节**：
- 需要在 GPUI 应用中可以访问 tokio runtime 来执行异步操作。检查项目中是否已有 tokio runtime，或使用 `tokio::runtime::Runtime::new()` 创建一个后台线程。
- 如果项目本身运行在 tokio 上，可以直接使用 `tokio::spawn`。
- 需要确保 `crates/proxy` 在 `app/qianlier/Cargo.toml` 中已经作为依赖存在（检查依赖名，可能是 `proxy-lib` 或类似）。

---

### 步骤 4：修改 `Service::connect()` 支持模式分发

**文件**：`app/qianlier/src/service/mod.rs`

**当前逻辑**：
```rust
pub fn connect(&mut self) {
    self.is_active = true;
    self.service.connect();  // 只走 pcap 抓包
}
```

**修改为**：
```rust
pub fn connect(&mut self, cx: &mut App) {
    self.is_active = true;
    let mode = DaoSettings::global(cx).network_mode.clone();
    match mode.as_str() {
        "proxy" => {
            // 从 DaoSettings 读取代理配置，构建 ProxyConfig
            let dao = DaoSettings::global(cx);
            let config = ProxyConfig::builder()
                .http_port(dao.http_port.unwrap_or(8080))
                .https_port(dao.https_port.unwrap_or(8443))
                // ... 其他配置
                .build();
            ProxyService::global_mut(cx).start(config);
        }
        _ => {
            // 默认走 pcap 模式
            self.service.connect();
        }
    }
}
```

同理修改 `disconnect()`：
```rust
pub fn disconnect(&mut self, cx: &mut App) {
    self.is_active = false;
    let mode = DaoSettings::global(cx).network_mode.clone();
    match mode.as_str() {
        "proxy" => {
            ProxyService::global_mut(cx).stop();
        }
        _ => {
            self.service.disconnect();
        }
    }
}
```

**注意事项**：
- `connect()` 和 `disconnect()` 的调用方需要适配新的签名（增加 `cx` 参数）
- 调用方主要在：
  1. `title_bar.rs` 的 `ServiceSwitch::render()` 中（`service.connect()` / `service.disconnect()`）——这里已经有 `cx: &mut Context<Self>`，可以通过 `cx` 获取 `&mut App`
  2. `home.rs` 的 `Home::new()` 中订阅 `TitleBarEvent::Connect/Disconnect`——这里直接调用了 `Service::global_mut(cx).connect()`，已经有 `cx`

---

### 步骤 5：更新调用方适配新的 API 签名

**文件**：`app/qianlier/src/title_bar.rs`
- `ServiceSwitch` 的 `on_click` 回调中：`service.connect(cx)` / `service.disconnect(cx)`

**文件**：`app/qianlier/src/home.rs`
- `TitleBarEvent::Connect` 处理：`Service::global_mut(cx).connect(cx)`
- `TitleBarEvent::Disconnect` 处理：`Service::global_mut(cx).disconnect(cx)`

---

### 步骤 6：更新状态栏以反映当前模式

**文件**：`app/qianlier/src/ui/status_bar.rs`

**当前状态**：显示 `"Qianlier Proxy"` 和 `"Recording"/"Idle"`，通过 `ProxyService::global(cx).is_running()` 判断。

**修改**：
- 同时读取 `Service::global(cx).is_active` 和 `DaoSettings::global(cx).network_mode`
- 根据模式显示不同文本：
  - Pcap 模式 + 运行中：`"Pcap Recording"`
  - Pcap 模式 + 空闲：`"Pcap Idle"`
  - Proxy 模式 + 运行中：`"Proxy Active"`
  - Proxy 模式 + 空闲：`"Proxy Idle"`
- 左侧标签文本改为模式名称而非固定的 `"Qianlier Proxy"`

**同时订阅 `DaoSettings` 变化**：在 `StatusBar::new()` 中添加 `cx.observe_global::<DaoSettings>(...)` 订阅，使得网络模式切换时状态栏自动刷新。

---

### 步骤 7：添加 `network_mode` 常量

**文件**：`app/qianlier/src/service/mod.rs`（或新建 `service/constants.rs`）

可选：定义网络模式常量以避免字符串拼写错误：
```rust
pub const NETWORK_MODE_PCAP: &str = "pcap";
pub const NETWORK_MODE_PROXY: &str = "proxy";
```

---

### 步骤 8：验证依赖配置

**文件**：`app/qianlier/Cargo.toml`

确认以下依赖已存在：
- `proxy`（或 `proxy-lib`）——`crates/proxy` 对应的 crate 名
- `tokio`（用于异步代理运行时）
- `tokio-util`

---

## 文件变更清单

| 文件 | 变更类型 | 说明 |
|------|---------|------|
| `crates/settings/src/settings_content/dao_settings.rs` | 修改 | 添加 `network_mode` 字段 |
| `app/qianlier/src/ui/settings/proxy.rs` | 修改 | 添加 Network Mode 下拉选择 |
| `app/qianlier/src/service/proxy.rs` | 重写 | 实现真正的代理启停逻辑 |
| `app/qianlier/src/service/mod.rs` | 修改 | `connect()`/`disconnect()` 增加模式分发 |
| `app/qianlier/src/title_bar.rs` | 修改 | 适配新的 `connect(cx)` 签名 |
| `app/qianlier/src/home.rs` | 修改 | 适配新的 `connect(cx)` / `disconnect(cx)` 签名 |
| `app/qianlier/src/ui/status_bar.rs` | 修改 | 显示当前模式状态 |
| `app/qianlier/Cargo.toml` | 可能需要修改 | 确认依赖 |

## 预期效果

- 用户在「设置 → Proxy → Network Mode」中看到下拉选择，可在「Pcap Capture (Device)」和「HTTP Proxy Service」之间切换
- 切换模式后，标题栏的 Connect 开关的行为相应改变：
  - Pcap 模式：Connect 启动选中设备的 pcap 抓包
  - Proxy 模式：Connect 启动 HTTP/HTTPS 代理服务器（使用配置的端口）
- 状态栏显示当前模式和运行状态
- 两种模式互斥，同一时间只有一种在运行
