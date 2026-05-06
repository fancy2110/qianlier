# Devices 数据流改造方案

## 一、当前问题

每个 Service 内部用 `Mutex<Vec<DeviceInfo>>` 管理设备，`all_devices()` 返回快照副本，是**同步拉取**模式。外部无法感知设备增删。

```
当前：
  PcapService { devices: Mutex<Vec<DeviceInfo>> }  ← 同步 Mutex
  ProxyService { devices: Mutex<Vec<DeviceInfo>> }  ← 同步 Mutex
  VpnService   { devices: Mutex<Vec<DeviceInfo>> }  ← 同步 Mutex

  all_devices() → .lock().clone()  → 无事件通知
```

## 二、目标设计

每个 Service 内置独立的 `broadcast::Sender<DeviceEvent>` 设备广播通道，在设备变更时实时推送。`NetAgent` trait 新增 `observe_devices()` 方法，保持 API 一致性。

```
PcapService {
    device_tx: broadcast::Sender<DeviceEvent>,  ← 构造后发 Init → 清空后重新读取
    device_cache: Mutex<HashMap<K, DeviceInfo>>, ← 去重缓存
}
ProxyService {
    device_tx: broadcast::Sender<DeviceEvent>,  ← start 时添加，stop 时清空
    device_cache: Mutex<HashMap<K, DeviceInfo>>, ← 支持增删
}
VpnService {
    device_tx: broadcast::Sender<DeviceEvent>,  ← start/stop 同理
    device_cache: Mutex<HashMap<K, DeviceInfo>>,
}

NetAgent trait:
    + fn observe_devices(&self) -> broadcast::Receiver<DeviceEvent>;
```

## 三、详细设计

### 3.1 `NetAgent` trait 扩展

**文件：** `agent.rs`

```rust
pub(crate) trait NetAgent: Send + Sync {
    // ... 现有方法 ...

    fn all_devices(&self) -> Vec<DeviceInfo>;

    fn set_target_device(&mut self, device: Option<DeviceInfo>);

    /// 订阅设备变更事件流（实时推送）
    fn observe_devices(&self) -> broadcast::Receiver<DeviceEvent>;
}
```

### 3.2 `PcapService` 改造

**当前：** `devices: Mutex<Vec<DeviceInfo>>` 在 `fetch_devices()` 中清空+重新填充。

**改造：**
1. PcapInner 新增 `device_tx: broadcast::Sender<DeviceEvent>`
2. 移除 `devices: Mutex<Vec<DeviceInfo>>`，改用 `device_cache: Mutex<HashMap<String, DeviceInfo>>`（按 name 去重）
3. `PcapService::new()` 中同步调用 `fetch_devices` 预读取设备列表 → 立即广播
4. `NetAgent::start()` 在 connect 成功后重新广播当前设备列表

```rust
fn fetch_devices(inner: &PcapInner) -> Result<(), Error> {
    let os_devices = Device::list()?;
    let mut cache = inner.device_cache.lock()...;
    cache.clear();

    for dev in os_devices {
        let my_dev = DeviceInfo::Pcap(PcapDevice::from_pcap_device(dev));
        let _ = inner.device_tx.send(DeviceEvent::Added(my_dev.clone()));
        cache.insert(my_dev.name().to_string(), my_dev);
    }
    Ok(())
}
```

### 3.3 `ProxyService` 改造

**当前：** `devices: Mutex<Vec<DeviceInfo>>`，start 时 `build_device_list` 覆盖，stop 时清空。

**改造：**
1. 新增 `device_tx: broadcast::Sender<DeviceEvent>`
2. 新增 `device_cache: Mutex<HashMap<String, DeviceInfo>>`
3. `start()` 时对每个 device 发送 `DeviceEvent::Added`
4. `stop()` 时对每个 device 发送 `DeviceEvent::Removed` 后清空缓存

```rust
fn start(&mut self) -> Result<()> {
    // ... 现有启动逻辑 ...
    let devices = Self::build_device_list(&self.config);
    let mut cache = self.device_cache.lock()...;
    for dev in &devices {
        let _ = self.device_tx.send(DeviceEvent::Added(dev.clone()));
        cache.insert(dev.title().to_string(), dev.clone());
    }
    Ok(())
}

fn stop(&mut self) {
    let mut cache = self.device_cache.lock()...;
    for dev in cache.values() {
        let _ = self.device_tx.send(DeviceEvent::Removed(dev.clone()));
    }
    cache.clear();
    // ... 现有停止逻辑 ...
}
```

### 3.4 `VpnService` 改造

与 ProxyService 完全一致的 start/stop 模式。

### 3.5 `Service` 层桥接

`Service` 中已经持有全局 `device_tx: broadcast::Sender<DeviceEvent>`。通过 `cx.spawn` 将当前 agent 的设备流桥接到全局设备流：

```rust
fn connect_inner(&mut self, dao: &DaoSettings) {
    let agent = self.agent_mut_with_dao(dao);
    if let Err(err) = agent.start() {
        error!(...);
    } else {
        info!(...);
        // 桥接 agent 设备流 → Service 全局设备流
        self.bridge_device_stream();
    }
}

fn bridge_device_stream(&self) {
    if let Some(agent) = self.agent() {
        let mut agent_rx = agent.observe_devices();
        let service_tx = self.device_tx.clone();
        tokio::spawn(async move {
            while let Ok(event) = agent_rx.recv().await {
                let _ = service_tx.send(event);
            }
        });
    }
}
```

## 四、文件变更清单

| 操作 | 文件 | 说明 |
|------|------|------|
| **修改** | `service/agent.rs` | `NetAgent` 新增 `observe_devices()` |
| **修改** | `service/pcap.rs` | PcapInner 新增 `device_tx` + `device_cache`；`fetch_devices` 改广播；`new()` 同步预读 |
| **修改** | `service/proxy.rs` | 新增 `device_tx` + `device_cache`；`start`/`stop` 发送 Added/Removed |
| **修改** | `service/vpn.rs` | 新增 `device_tx` + `device_cache`；`start`/`stop` 发送 Added/Removed |
| **修改** | `service/mod.rs` | `connect_inner` 后桥接 agent 设备流 |

## 五、实施步骤

1. `agent.rs` — `NetAgent` 新增 `observe_devices()`
2. `pcap.rs` — 新增 `device_tx`/`device_cache`，`fetch_devices` 广播，构造时同步预读
3. `proxy.rs` — 新增 `device_tx`/`device_cache`，start/stop 广播
4. `vpn.rs` — 新增 `device_tx`/`device_cache`，start/stop 广播
5. `mod.rs` — `connect_inner` 后桥接设备流
6. 编译验证
