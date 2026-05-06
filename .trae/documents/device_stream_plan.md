# Device 流式监听数据源方案

## 一、当前问题

`Service.all_devices()` 是同步拉取，`ModePanel` 只在初始化时调用一次，后续设备列表变化（模式切换、代理启停、硬件刷新）无法感知。

```
当前：
  ModePanel::new() → Service::all_devices() → 初始化 SelectState
  模式切换 / 代理启停 → 设备变化 → UI 无感知 ❌
```

## 二、目标设计

`Service` 内置设备变更广播，外部通过订阅机制实时感知：

```
目标：
  Service
    ├─ device_tx: broadcast::Sender<DeviceEvent>  ← 设备变化时广播
    ├─ observe_devices() → broadcast::Receiver    ← UI 订阅
    └─ 在 connect/disconnect/switch 后主动推送
    
  ModePanel
    ├─ cx.spawn → receiver.recv() → cx.notify()
    └─ render → Service::all_devices() 实时反映
```

## 三、详细设计

### 3.1 `DeviceEvent` — 设备变更事件

**文件：** `service/device.rs`

```rust
/// 设备变更事件
#[derive(Debug, Clone)]
pub enum DeviceEvent {
    /// 设备列表已更新
    DevicesUpdated(Vec<DeviceInfo>),
}
```

### 3.2 `Service` 变更

**文件：** `service/mod.rs`

```rust
pub struct Service {
    // ... 现有字段 ...
    device_tx: broadcast::Sender<DeviceEvent>,
}

impl Service {
    pub fn init(cx: &mut App) {
        let (device_tx, _) = broadcast::channel(16);
        let service = Self {
            device_tx,
            // ...
        };
        cx.set_global::<Service>(service);
    }

    /// 订阅设备变更事件流（用于 UI 层实时监听）
    pub fn observe_devices(&self) -> broadcast::Receiver<DeviceEvent> {
        self.device_tx.subscribe()
    }

    /// 广播当前设备列表
    fn notify_devices(&self) {
        let devices = self.all_devices();
        let _ = self.device_tx.send(DeviceEvent::DevicesUpdated(devices));
    }
}
```

**关键调用点 — 在设备列表发生变化后自动广播：**

| 位置 | 触发时机 |
|------|----------|
| `connect_inner()` | 代理启动成功 → 设备列表从无到有 |
| `disconnect_inner()` | 代理停止 → 设备列表清零 |
| `switch()` | 模式切换 → 设备列表切换 |
| Pcap `Message::Init` 完成后 | 硬件设备列表刷新完成 |

### 3.3 `ModePanel` 订阅

**文件：** `ui/device_list.rs`

```rust
impl ModePanel {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // ... 现有初始化 ...

        // 订阅设备变更通知
        let device_rx = Service::global(cx).observe_devices();
        let device_subscription = cx.spawn(|this, mut cx| async move {
            let mut rx = device_rx;
            while let Ok(event) = rx.recv().await {
                let _ = this.update(&mut cx, |panel, cx| {
                    match event {
                        DeviceEvent::DevicesUpdated(devices) => {
                            panel.device_select.update(
                                cx,
                                |state, cx| { state.set_items(devices, cx); },
                            );
                        }
                    }
                    cx.notify();
                });
            }
        });

        // 同时观察 DaoSettings 变化（模式切换）
        let dao_sub = cx.observe_global::<DaoSettings>(|this, cx| {
            let devices = Service::global(cx).all_devices();
            this.device_select.update(cx, |state, cx| {
                state.set_items(devices, cx);
            });
            cx.notify();
        });

        Self {
            // ... 现有字段 ...
            _subscriptions: vec![device_subscription, dao_sub],
        }
    }
}
```

**注意：** `device_subscription` 类型是 `Task<()>`，需要存入 `_subscriptions` 或用 `.detach()` 使其在 `ModePanel` 生命周期内保持活跃。这里用 `cx.spawn` 返回的 `Task` 直接作为 subscription。

### 3.4 `StatusBar` 订阅（可选）

可以同样订阅以便在状态栏显示当前设备名称/状态变化。

## 四、PcapService 推送

Pcap 设备列表通过 actor 线程在 `Message::Init` 完成后刷新。需要在 `Service` 层面感知，而非 `PcapService` 直接访问 `Service`（破坏分层）。

**方案：** 在 `Service.connect_inner()` Pcap 分支中，connect 完成后广播一次设备列表。同时 `PcapService` 新增一个 `broadcast::Sender` 回调，但为了简单，可以通过 `Service.all_devices()` 在关键节点广播。

更简洁的方案：`PcapService` 自身的 `devices` 字段变更后无法通知 Service，但 Service 是唯一的门面调用者，可以在 `connect()` 返回后 broadcast。

## 五、实现步骤

1. **`device.rs`** — 新增 `DeviceEvent` 枚举
2. **`mod.rs`** — `Service` 新增 `device_tx` 字段 + `observe_devices()` + 在关键位置调用 `notify_devices()`
3. **`device_list.rs`** — `ModePanel` 通过 `cx.spawn` 订阅设备流，`DaoSettings` 变更时也更新设备列表
4. 编译验证

## 六、文件变更清单

| 操作 | 文件 | 说明 |
|------|------|------|
| **修改** | `service/device.rs` | 新增 `DeviceEvent` 枚举 |
| **修改** | `service/mod.rs` | 新增 `device_tx` + `observe_devices()` + `notify_devices()` |
| **修改** | `ui/device_list.rs` | `ModePanel` 订阅设备流，DaosSettings 变更时刷新设备列表 |
