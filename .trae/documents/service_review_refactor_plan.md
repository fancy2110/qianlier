# Service 全量 Review & 重构方案

## 一、当前数据流问题诊断

### 问题1：PcapService 设备广播时序丢失

```
Service::connect()
  → connect_inner()
    → require_agent(dao)
      → factory → PcapService::new()
        → fetch_devices()
          → device_tx.send(Added(...))  ← 广播了，但 Service 桥接线程还没建！
    → agent.start()  ← 只做了 connect_inner，不广播设备
    → 建桥接线程 agent.observe_devices() → 这个线程错过了之前的 Added 事件
```

**结果：Pcap 模式连接后，DeviceList 组件收不到设备列表。**

### 问题2：PcapService.start() 不初始化设备

`NetAgent::start()` 只调用 `connect_inner()`，但 `fetch_devices()` 在 `new()` 中已经调过一次。`start()` 应该重新广播当前缓存的设备列表，确保 Service 桥接能捕获。

### 问题3：PcapService 设备切换不重连

`set_target_device()` 只更新 `target_device` 字段。如果服务正在运行，不应该只改变目标——应该先停旧捕获、再启动新捕获。

### 问题4：device_tx broadcast channel size=1

`mod.rs:44`: `broadcast::channel(1)` — 缓冲区只有1。如果无人订阅，第一个 send 就丢失。应设为合理值（如 64）。

### 问题5：Service 桥接线程在 agent.start() 之后才启动

桥接线程的 `observe_devices()` 在 `agent.start()` 成功后才订阅。`start()` 里发的 Added 事件在订阅前到达，全部丢失。

### 问题6：DeviceEvent 缺少批量通知

`DeviceEvent::Added` 是单设备粒度。`start()` 的场景应该是一次性广播完整列表，当前方案是逐个 Added，容易丢失且效率低。

### 问题7：ModePanel render 条件

`render()` 只在 `pending_devices.is_some()` 时更新 UI，但 `new()` 时初始化为 `None`。如果初始化时的设备列表已经是正确的，render 也会因为 `pending_devices.take()` 后为 `None` 而不再设置。

---

## 二、目标架构

### 完整数据流

```
Service::init()
  └─ device_tx 创建 (channel=64)

Service::connect(cx)
  ├─ 如已激活 → disconnect
  ├─ require_agent → 工厂构建 agent
  ├─ agent.start()
  │   ├─ PcapService: fetch_devices → cache + device_tx.broadcast(Added)
  │   ├─ ProxyService: build_device_list → cache + device_tx.broadcast(Added)
  │   └─ VpnService: build device → cache + device_tx.broadcast(Added)
  ├─ bridge agent device stream
  │   └─ agent.observe_devices() → Service.device_tx
  └─ notify current devices (确保 UI 初始化拿到列表)

Service::disconnect(cx)
  ├─ agent.stop()
  │   ├─ ProxyService: device_tx.broadcast(Removed) for each device
  │   └─ VpnService: device_tx.broadcast(Removed) for each device
  └─ is_active = false

PcapService::set_target_device(device)
  ├─ 更新 target_device
  ├─ 如果正在运行: stop旧捕获 → 启动新捕获
  └─ 如果未运行: 仅保存
```

### 设备事件保证

| 事件 | 发起者 | 时机 | 保证 |
|------|--------|------|------|
| `Added` | agent.start() | 每次启动时 | 必须在 bridge 订阅之后发送 |
| `Removed` | agent.stop() | Proxy/Vpn 停止时 | 清除 UI 中的设备 |
| `Added` | PcapService.new() | 首次 fetch_devices | 仅缓存，不与 Service bridge 耦合 |

---

## 三、详细改造

### 3.1 `NetAgent` trait 调整

保持 `start()` 语义：**启动服务 + 初始化设备列表 + 广播设备**。每个实现的职责一致：

```rust
// agent.start() 必须做到:
// 1. 启动核心功能（Pcap: 连接设备; Proxy: 启动 HTTP server; Vpn: 占位）
// 2. 构建/刷新 device_cache
// 3. 通过 device_tx 广播 Added 事件
```

### 3.2 `Service` 重构

```rust
fn connect_inner(&mut self, dao: &DaoSettings) {
    let agent = self.require_agent(dao);

    // 先建桥接，确保后续事件能被捕获
    {
        let mut agent_rx = agent.observe_devices();
        let service_tx = self.device_tx.clone();
        let handle = self.rt.handle().clone();
        std::thread::spawn(move || {
            handle.block_on(async move {
                while let Ok(event) = agent_rx.recv().await {
                    let _ = service_tx.send(event);
                }
            });
        });
    }

    // 然后启动 agent（start 里会发 Added 事件）
    if let Err(err) = agent.start() {
        error!("Failed to start {} agent: {}", agent.name(), err);
    } else {
        info!("{} agent started", agent.name());
    }
}
```

**关键：先订阅，再启动。** 确保 `start()` 里的 Added 事件被桥接线程捕获。

### 3.3 `PcapService` 重构

```rust
impl NetAgent for PcapService {
    fn start(&mut self) -> Result<()> {
        if self.capture_running.load(Ordering::SeqCst) {
            return Ok(());
        }

        // 1. 刷新设备列表并广播
        if let Err(e) = self.fetch_devices() {
            error!("Failed to fetch devices: {}", e);
        }

        // 2. 连接捕获
        self.connect_inner()?;
        Ok(())
    }

    fn set_target_device(&mut self, device: Option<DeviceInfo>) {
        let mut target = match self.target_device.lock() { ... };
        *target = match device {
            Some(DeviceInfo::Pcap(d)) => CaptureSource::Device(DeviceInfo::Pcap(d)),
            _ => CaptureSource::None,
        };
        drop(target);

        // 如果正在运行，重启捕获
        if self.capture_running.load(Ordering::SeqCst) {
            self.stop();       // 停旧
            let _ = self.connect_inner();  // 启新
        }
    }
}
```

### 3.4 `ModePanel` 初始化修复

`new()` 初始化后应主动设置 `pending_devices`，确保首次 render 时 SelectState 拿到设备：

```rust
Self {
    ...
    cached_devices: devices.clone(),
    pending_devices: Some(devices),  // ← 确保首次 render 设置 items
    ...
}
```

### 3.5 device_tx channel 容量

```rust
// mod.rs
let (device_tx, _) = broadcast::channel(64);  // ← 从 1 改为 64
```

---

## 四、文件变更清单

| 操作 | 文件 | 说明 |
|------|------|------|
| **修改** | `service/mod.rs` | connect_inner 调整顺序（先桥接再启动）；device_tx channel=64；connect 后通知设备 |
| **修改** | `service/pcap.rs` | start() 增加 fetch_devices 广播；set_target_device 增加自动重连 |
| **修改** | `ui/device_list.rs` | pending_devices 初始值设为 Some(devices) |
| **修改** | `service/agent.rs` | 无需变更 |

---

## 五、实施步骤

1. `mod.rs`: `device_tx` channel 1→64；`connect_inner` 先桥接再启动
2. `pcap.rs`: `start()` 增加 `fetch_devices()`；`set_target_device` 增加运行时重连
3. `device_list.rs`: `pending_devices` 初始值修正
4. 编译验证
5. 运行时验证：Pcap 模式连接 → DeviceList 显示设备 → 切换设备 → Pcap 重连
