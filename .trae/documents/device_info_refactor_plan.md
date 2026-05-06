# DeviceInfo 抽象化重构方案

## 一、当前问题

`DeviceInfo` 当前是一个 struct，字段直接绑定了 pcap 库的类型（`pcap::Address`、`pcap::Linktype`），导致：
1. ProxyService / VpnService 无法产生有意义的设备列表
2. `Service.all_devices()` 只能委托给 PcapService
3. ModePanel 在 Proxy/Vpn 模式下只能显示 Filter 下拉而无设备选择

## 二、目标设计

将 `DeviceInfo` 从 struct 重构为 enum，每种服务有自己独立的设备数据结构：

```
DeviceInfo (enum)
 ├─ Pcap(PcapDevice)     ← 硬件网卡设备
 ├─ Proxy(ProxyDevice)   ← 代理服务 / 连接到的设备
 └─ Vpn(VpnDevice)       ← VPN 连接设备
```

每个 variant 携带类型专属字段，同时提供统一的方法：`title()`、`info()`。

## 三、详细设计

### 3.1 `device.rs` — 核心抽象

```rust
/// 硬件网卡设备信息
pub struct PcapDevice {
    pub name: SharedString,
    pub desc: Option<String>,
    pub addresses: Vec<pcap::Address>,
    pub link_type: pcap::Linktype,
    pub version: String,
}

/// 代理服务设备信息（Proxy 模式下监听的地址）
pub struct ProxyDevice {
    pub listen_addr: String,     // 监听地址，如 "127.0.0.1:8080"
    pub server_info: String,     // 服务描述信息
}

/// VPN 连接设备信息
pub struct VpnDevice {
    pub server_addr: String,     // VPN 服务器地址
    pub device_name: String,     // 虚拟网卡名
}

/// 统一设备信息枚举
pub enum DeviceInfo {
    Pcap(PcapDevice),
    Proxy(ProxyDevice),
    Vpn(VpnDevice),
}

impl DeviceInfo {
    /// 统一标题 — UI 列表展示用
    pub fn title(&self) -> SharedString {
        match self {
            DeviceInfo::Pcap(d) => d.name.clone(),
            DeviceInfo::Proxy(d) => SharedString::from(d.listen_addr.clone()),
            DeviceInfo::Vpn(d) => SharedString::from(d.server_addr.clone()),
        }
    }

    /// 设备类型标签
    pub fn kind(&self) -> &'static str {
        match self {
            DeviceInfo::Pcap(_) => "Pcap",
            DeviceInfo::Proxy(_) => "Proxy",
            DeviceInfo::Vpn(_) => "VPN",
        }
    }

    /// 详细信息描述
    pub fn info(&self) -> String {
        match self {
            DeviceInfo::Pcap(d) => d.desc.clone().unwrap_or_default(),
            DeviceInfo::Proxy(d) => d.server_info.clone(),
            DeviceInfo::Vpn(d) => d.device_name.clone(),
        }
    }
}
```

**`SelectItem` 实现：**
```rust
impl SelectItem for DeviceInfo {
    type Value = DeviceInfo;
    fn title(&self) -> SharedString { self.title() }
    fn value(&self) -> &Self::Value { self }
}
```
移入 `device.rs` 使 UI 模块只依赖 `DeviceInfo` 类型。

### 3.2 `NetAgent` trait 扩展

在 `agent.rs` 中增加两个方法：

```rust
pub(crate) trait NetAgent: Send + Sync {
    // ... 现有方法 ...

    /// 获取该模式下可用的设备列表
    fn all_devices(&self) -> Vec<DeviceInfo>;

    /// 设置目标设备
    fn set_target_device(&mut self, device: Option<DeviceInfo>);
}
```

### 3.3 各 Service 实现

#### `PcapService`
- `all_devices()` → 从 `self.devices` 返回当前硬件设备列表
- `set_target_device()` → 已有，不变

#### `ProxyService`  
- 新增字段 `devices: Mutex<Vec<DeviceInfo>>`
- `start()` 时根据 config 构造 `DeviceInfo::Proxy(ProxyDevice { ... })`
- `stop()` 时清空
- `all_devices()` → 返回代理设备列表
- `set_target_device()` → 设置目标（可用于切换监听地址）

#### `VpnService`
- 新增字段 `devices: Mutex<Vec<DeviceInfo>>`
- `start()` / `stop()` 管理 VPN 设备
- `all_devices()` / `set_target_device()` 预留

### 3.4 `Service` 统一门面

```rust
impl Service {
    /// 根据当前模式返回对应服务设备列表
    pub fn all_devices(&self) -> Vec<DeviceInfo> {
        match self.current_mode {
            NetworkMode::Pcap => self.pcap.as_ref()
                .map(|s| s.all_devices()).unwrap_or_default(),
            NetworkMode::Proxy => self.proxy.as_ref()
                .map(|s| s.all_devices()).unwrap_or_default(),
            NetworkMode::Vpn => self.vpn.as_ref()
                .map(|s| s.all_devices()).unwrap_or_default(),
        }
    }

    /// 根据当前模式设置目标设备
    pub fn set_target_device(&mut self, device: Option<DeviceInfo>) {
        match self.current_mode {
            NetworkMode::Pcap => if let Some(ref s) = self.pcap { s.set_target_device(device); },
            NetworkMode::Proxy => if let Some(ref mut s) = self.proxy { s.set_target_device(device); },
            NetworkMode::Vpn => if let Some(ref mut s) = self.vpn { s.set_target_device(device); },
        }
    }
}
```

### 3.5 `device_list.rs` (ModePanel) 更新

- Proxy/Vpn 模式下也使用 device_select 展示对应设备
- Filter 下拉仅 Proxy 模式下显示
- 设备列表在模式切换时自动刷新

---

## 四、文件变更清单

| 操作 | 文件 | 说明 |
|------|------|------|
| **重构** | `service/device.rs` | `DeviceInfo` struct → enum，新增 `PcapDevice` / `ProxyDevice` / `VpnDevice` |
| **修改** | `service/agent.rs` | `NetAgent` 新增 `all_devices()` / `set_target_device()` |
| **修改** | `service/pcap.rs` | 适配新 `DeviceInfo` 枚举，`fetch_devices` 返回 Pcap 变体 |
| **修改** | `service/proxy.rs` | 新增 `devices` 字段，`start`/`stop` 管理设备 |
| **修改** | `service/vpn.rs` | 新增 `devices` 字段，预留 VPN 设备管理 |
| **修改** | `service/mod.rs` | `all_devices` / `set_target_device` 按模式分发；修复 Option 解包 |
| **修改** | `service/capture_source.rs` | 适配新 enum |
| **修改** | `service/capture_context.rs` | `Device(device)` 分支提取 pcap Device |
| **修改** | `ui/device_list.rs` | SelectItem 实现移走；Proxy/Vpn 模式也显示设备列表 |

---

## 五、实施步骤

1. 重构 `device.rs`：enum + 三个变体 struct + 公共方法
2. 扩展 `agent.rs`：`NetAgent` 添加 `all_devices()`、`set_target_device()`
3. 适配 `pcap.rs`：使用 `DeviceInfo::Pcap(...)` 构造
4. 适配 `proxy.rs`：新增 devices 管理
5. 适配 `vpn.rs`：新增 devices 管理
6. 适配 `capture_source.rs` / `capture_context.rs`
7. 重构 `mod.rs`：`all_devices` / `set_target_device` 按模式分发
8. 更新 `device_list.rs`
9. 编译验证 + 修复
