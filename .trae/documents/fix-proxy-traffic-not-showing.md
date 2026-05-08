# 定位并修复 Proxy 模式下流量不出现在 TrafficPanel 的问题

## 一、完整数据流链路追踪

```
用户点击 Switch (title_bar.rs)
  └─ Service::connect(cx)
      └─ connect_inner()
          ├─ [1] agent.subscribe() → mpsc::Receiver  ← 桥接线程 B
          │      └─ ProxyService.subscribe()
          │           ├─ self.traffic_tx.subscribe()  → broadcast::Receiver (rx)
          │           ├─ mpsc::channel(1024)           → (tx, mpsc_rx)
          │           └─ std::thread::spawn { 新tokio rt: rx.recv() → tx.send() }
          │
          ├─ [2] agent.start()  ← 启动代理服务器
          │      └─ ProxyService.start()
          │           ├─ new tokio rt
          │           ├─ rt.block_on { proxy_rt.run() } → mpsc::UnboundedReceiver
          │           └─ rt.spawn { receiver.recv() → traffic_tx.send() }
          │                                              ↑ broadcast::Sender
          └─ 两个桥接线程并发运行
```

## 二、关键发现：存在的 Bug

### Bug：`subscribe()` 中创建的 tokio runtime 与 `recv()` 的生命周期问题

**位置：** [proxy.rs:L167-L182](file:///Users/xiaocy/Documents/fancy2110/Qianlier/app/qianlier/src/service/proxy.rs#L167-L182)

```rust
fn subscribe(&self) -> mpsc::Receiver<TrafficRecord> {
    let mut rx = self.traffic_tx.subscribe();         // ① 创建 broadcast 订阅者
    let (tx, mpsc_rx) = mpsc::channel(1024);           // ② 创建 mpsc 通道
    std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new()         // ③ 新线程中创建 tokio runtime
            .expect("failed to create subscriber tokio runtime");
        rt.block_on(async move {                        // ④ block_on 阻塞线程
            while let Ok(record) = rx.recv().await {    // ⑤ 从 broadcast 读取
                if tx.send(record).await.is_err() {     // ⑥ 写入 mpsc
                    break;
                }
            }
        });
    });
    mpsc_rx                                             // ⑦ 返回 mpsc 接收端
}
```

**核心问题**：`rx.recv().await` 在 **第 5 步** 对 `broadcast::Receiver::recv()` 的调用，**必须在 tokio runtime 上下文中执行**。

第 3 行为每个 `subscribe()` 调用创建了一个**新的独立 tokio runtime**，然后将 broadcast→mpsc 桥接循环运行在这个新 runtime 上。

然而，`broadcast::Receiver::recv()` 内部依赖于 tokio 的 **协作式调度**。当 `connect_inner` 的桥接线程（运行在 Service 的 tokio runtime 上）通过 `handle2.block_on()` 调用 `agent_traffic_rx.recv().await` 时，mpsc 的 `send().await` 和 `recv().await` 需要在**同一个 runtime** 或通过 `block_in_place` 等方式协调。

**实际场景**：

- `subscribe()` 中的线程有独立的 runtime-A
- `connect_inner` 中的线程通过 `handle2.block_on()` 在 Service 的 runtime-B 上执行
- mpsc channel 的 `send()` (在 runtime-A) 和 `recv()` (在 runtime-B) 跨越了两个独立的 tokio runtime

这在 tokio 中通常是可以工作的（mpsc 支持跨 runtime），但 **broadcast::recv() 必须在其订阅时所在的 runtime 上下文** 中 poll。

### 更严重的 Bug：`broadcast::Receiver` 不能在跨线程的 runtime 中使用

`broadcast::Receiver` 不是 `Send` 的 —— 不，等等，它标记了 `Send`。但 `broadcast::Receiver::recv()` 使用 tokio 的内部通知机制，这个机制依赖于 runtime 的 waker。当 `rx` 从主线程（在 `subscribe()` 调用时的 tokio context）被移动到另一个线程的新 runtime 中时，可能存在 waker 失配。

### 实际验证：PcapService 是否有同样的问题？

[PcapService.subscribe()](file:///Users/xiaocy/Documents/fancy2110/Qianlier/app/qianlier/src/service/pcap.rs#L196-L211) 使用了**完全相同的模式**。如果 pcap 模式下流量**能出现**而 proxy 模式下不行，那么问题不在 `subscribe()` 的模式本身，而在 proxy 特有的部分。

## 三、最可能的原因：`proxy_rt.run()` 阻塞 + tokio runtime 嵌套

**位置：** [proxy.rs:L113-L121](file:///Users/xiaocy/Documents/fancy2110/Qianlier/app/qianlier/src/service/proxy.rs#L113-L121)

```rust
fn start(&mut self) -> Result<()> {
    let rt = tokio::runtime::Runtime::new()...;
    let proxy_rt = rt.block_on(async { ProxyRuntime::new(options).await })...;
    let receiver = rt.block_on(async { proxy_rt.run().await })...;
    //   ↑ 这里的 block_on 会阻塞当前线程

    let traffic_tx = self.traffic_tx.clone();
    rt.spawn(async move {                          // ← 在 rt 上 spawn
        let mut rx = receiver;
        while let Some(proxy_record) = rx.recv().await {
            ...
        }
    });
    ...
}
```

`start()` 在 `connect_inner` 的调用线程上执行（即 gpui 主线程），通过 `rt.block_on()` 阻塞等待服务器启动。这本身没问题，因为 `block_on` 在当前线程上驱动 runtime。

但是，`proxy_rt.run()` 内部调用了 `tokio::spawn()`（将数据转发到 storage 并桥接到新 channel）。这个 `tokio::spawn` 使用的是**当前的 tokio runtime 上下文**，即 `start()` 中刚创建的 `rt`。

所以 `rt` 上有：
- `proxy_rt.run()` 内部 spawn 的转发 task（storage 桥接）
- `start()` 中 spawn 的 traffic bridge task（mpsc → broadcast）

两者都在 `rt` 上运行，应该没问题。

## 四、深入定位：检查 `broadcast::Sender::send()` 是否因无接收者而失败

**位置：** [proxy.rs:L115-L119](file:///Users/xiaocy/Documents/fancy2110/Qianlier/app/qianlier/src/service/proxy.rs#L115-L119)

```rust
rt.spawn(async move {
    let mut rx = receiver;
    while let Some(proxy_record) = rx.recv().await {
        let record = ProxyService::convert_record(proxy_record);
        if traffic_tx.send(record).is_err() {  // ← 如果没有接收者，这里会失败并 break
            break;
        }
    }
});
```

`broadcast::Sender::send()` 在**没有任何活跃接收者**时返回 `Err(SendError(item))`。此时 `traffic_tx.send()` 会立即失败，循环 break，所有后续流量丢失。

**关键时序分析：**

```
Time ───────────────────────────────────────────────────►

Main Thread:
  connect_inner()
    ├─ agent.subscribe()      ← 创建 broadcast 订阅者 (sub1)
    ├─ spawn Bridge Thread B  ← mpsc → Service broadcast
    └─ agent.start()          ← start() 内：
         ├─ new tokio rt
         ├─ block_on { run() } → 服务器启动中...
         └─ rt.spawn { traffic_tx.send() } → 开始发送！

Bridge Thread (subscribe):
  std::thread::spawn 已启动
  new tokio runtime 正在初始化...
  broadcast.recv() 开始监听                    ← 这里可能滞后

Bridge Thread B (connect_inner):
  handle2.block_on { mpsc.recv() } 正在运行
```

**正常情况**：广播通道容量 1024，即使 Bridge Thread 稍慢启动，消息也会被缓冲。

## 五、最终诊断：检查 `proxy_rt.run()` 实际是否产生数据

让我验证 `proxy_rt.run()` 的返回链路：

[proxy.rs:L113](file:///Users/xiaocy/Documents/fancy2110/Qianlier/app/qianlier/src/service/proxy.rs#L113):
```rust
let receiver = rt.block_on(async { proxy_rt.run().await })...;
```

`proxy_rt.run()` 返回 `ProxyResult<mpsc::UnboundedReceiver<TrafficRecord>>`。

然后：
```rust
rt.spawn(async move {
    let mut rx = receiver;                         // mpsc::UnboundedReceiver
    while let Some(proxy_record) = rx.recv().await { // ← 从 mpsc 读取
        let record = ProxyService::convert_record(proxy_record);
        if traffic_tx.send(record).is_err() {      // → 写入 broadcast
            break;
        }
    }
});
```

这个链路看起来没问题。`proxy_rt.run()` 返回的 receiver 是通过内部 `tokio::spawn` 桥接到 storage 的。这个 spawn 在 `rt.block_on` 的上下文中，使用的是 `start()` 创建的 tokio runtime `rt`。

而 `rt.spawn()` 创建的 traffic bridge task 也使用同一个 `rt`。因此 mpsc unbounded channel 的 send 和 recv 都在同一个 runtime 上，应该工作正常。

## 六、真实 Bug 定位

综合以上分析，代码逻辑上**看起来是正确的**。但有一个关键疑点需要验证：

### 嫌疑点 1：`subscribe()` 中的 `broadcast::Receiver` 生命周期

`subscribe()` 在 `connect_inner` 中被调用。`connect_inner` 在 gpui 主线程上执行。

```rust
// 在 connect_inner 中 (mod.rs:L158)
let mut agent_traffic_rx = agent.subscribe();
```

`agent.subscribe()` (ProxyService.subscribe()) 返回 `mpsc::Receiver`。**mpsc::Receiver 是 `Send` 的**，所以可以移动到另一个线程。✅

但 `subscribe()` 内部的 `rx` (broadcast::Receiver) 是在**主线程**创建的（调用了 `self.traffic_tx.subscribe()`），然后被 move 到新线程中。

问题：`broadcast::Receiver` 的 `recv().await` 依赖于创建时的 tokio context 来注册 waker。如果在**没有 tokio runtime 的线程**中订阅，waker 可能无法正确设置。

验证：`subscribe()` 在 `connect_inner` 中调用，而 `connect_inner` 在 gpui 主线程中（不在 tokio runtime 上下文中）。因此 `self.traffic_tx.subscribe()` 在**非 tokio context** 中调用。

当这个 `broadcast::Receiver` 被移动到新线程，并在新 tokio runtime 中 poll：
- `recv().await` 首次 poll 时会注册 waker
- 当 `traffic_tx.send()` 被调用时（在 `start()` 的 runtime 中），它会唤醒所有 waker
- 但 waker 是在**新 runtime** 中注册的，而 `send()` 在**另一个 runtime** 中

在 tokio 中，`broadcast` 是**多 runtime 安全**的——waker 使用标准的 `std::task::Waker`，不绑定到特定 runtime。所以这个场景应该工作。

### 嫌疑点 2：`TrafficPanel` 的 `cx.spawn` 中 `broadcast::Receiver::recv()` 

[TrafficPanel](file:///Users/xiaocy/Documents/fancy2110/Qianlier/app/qianlier/src/ui/session_list_panel.rs#L67-L80):
```rust
let traffic_task = cx.spawn(
    async move |weak_self, cx: &mut gpui::AsyncApp| {
        while let Ok(record) = traffic_rx.recv().await {  // broadcast recv
            ...
        }
    },
);
```

`cx.spawn` 在 gpui 的异步上下文中运行。gpui 底层使用 tokio，所以 `traffic_rx.recv().await` 应该能正常工作。

### ⭐ 嫌疑点 3（最可能）：`traffic_tx.send()` 因无接收者立即失败

重新审视时序：

1. `subscribe()` 创建 broadcast 订阅者 (`sub1`)
2. `connect_inner` 桥接线程启动（mpsc → Service broadcast）
3. `start()` 创建 tokio runtime `rt`，阻塞等待代理服务器启动
4. `start()` 中的 `rt.spawn` 创建 traffic bridge task
5. 这个 task 开始从 `receiver` 读取 → 调用 `traffic_tx.send(record)`

在步骤 5 中，`traffic_tx.send(record)` 发送到 ProxyService 的内部 broadcast。

**有接收者吗？**
- `subscribe()` 创建的 `sub1` — **有**。但是 `sub1` 被移到了新建线程中。
- `subscribe()` 的线程可能还没有完成 tokio runtime 的初始化。

实际上这不是问题——broadcast 通道有容量 (1024)，即使接收端暂时不活跃，消息会缓冲。

**但是**，如果 `subscribe()` 在新线程中初始化 runtime 失败（如 panic），则 `sub1` 永远不会被 poll。此时 `traffic_tx.send()` 确实会有至少一个接收者（因为 `sub1` 虽然没被 poll，但作为接收者仍然存在于通道中）。

### 最终结论：需要实际确认的 Bug

综合分析，我怀疑问题可能出在以下几个地方：

1. **Proxy 模式下 `connect()` 可能根本未被调用** — 检查 title_bar 的 Switch 是否正确触发 proxy 模式连接
2. **`traffic_tx.send()` 因接收者被 drop 而静默失败** — 如果 subscribe 线程 panic 或过早退出
3. **Pcap 模式对比验证** — 如果 pcap 能正常显示而 proxy 不行，问题出在 proxy 特有代码

## 七、修复方案

### 方案 A：保证 `subscribe()` 的 broadcast→mpsc 桥接可靠运行

当前问题：`subscribe()` 在独立线程中创建新 tokio runtime，失败难以追踪。

**修复**：将 `subscribe()` 的逻辑改为直接在 Service 的 tokio runtime (`self.rt`) 上运行，避免创建额外的 runtime：

不推荐，因为 `subscribe()` 是 trait 方法，agent 不应依赖 Service 的 runtime。

### ⭐ 方案 B（推荐）：让 agent 直接暴露 `broadcast::Receiver`，简化数据流

当前数据流有冗余桥接：

```
ProxyService broadcast → [subscribe()桥接] → mpsc → [connect_inner桥接] → Service broadcast
```

**改为**：agent 直接提供 `broadcast::Receiver`，`connect_inner` 直接订阅 agent 的 broadcast：

1. 修改 `NetAgent` trait：`subscribe()` 返回 `broadcast::Receiver<TrafficRecord>`
2. ProxyService/PcapService 的 `subscribe()` 直接返回 `self.traffic_tx.subscribe()`
3. `connect_inner` 的桥接线程改为 `broadcast.recv().await → service_traffic_tx.send()`

消除中间 mpsc 桥接，减少故障点。

### 方案 C：让 agent 直接在 Service 的 runtime 上运行桥接

在 `subscribe()` 中使用 `Handle` 参数指定 runtime，由 Service 传入 `self.rt.handle()`。

### 建议实施顺序

1. 先添加日志到 `traffic_tx.send()` 之前后，确认 proxy 是否真的在产生和发送数据
2. 在 `subscribe()` 的桥接线程中添加日志
3. 在 `connect_inner` 的桥接线程中添加日志
4. 如果确认数据到达 Service broadcast 但不到 TrafficPanel，添加日志到 TrafficPanel 的 `recv()` 循环

## 八、实施步骤

### 步骤 1：修改 `NetAgent` trait — subscribe() 返回 `broadcast::Receiver`

**文件**: `app/qianlier/src/service/agent.rs`

```rust
fn subscribe(&self) -> broadcast::Receiver<TrafficRecord>;
```

### 步骤 2: 简化 `ProxyService::subscribe()`

**文件**: `app/qianlier/src/service/proxy.rs`

删除 broadcast→mpsc 桥接线程，直接返回 broadcast receiver：

```rust
fn subscribe(&self) -> broadcast::Receiver<TrafficRecord> {
    self.traffic_tx.subscribe()
}
```

### 步骤 3: 简化 `PcapService::subscribe()`

**文件**: `app/qianlier/src/service/pcap.rs`

同样改为直接返回 broadcast receiver。

### 步骤 4: 简化 `VpnService::subscribe()`

**文件**: `app/qianlier/src/service/vpn.rs`

需要改为返回 broadcast receiver。需要在 VpnService 中添加 `broadcast::Sender` / `broadcast::Receiver`。

### 步骤 5：简化 `Service::connect_inner()` 桥接线程

**文件**: `app/qianlier/src/service/mod.rs`

```rust
let mut agent_traffic_rx = agent.subscribe();  // 现在是 broadcast::Receiver
std::thread::spawn(move || {
    handle2.block_on(async move {
        while let Ok(record) = agent_traffic_rx.recv().await {
            let _ = service_traffic_tx.send(record);
        }
    });
});
```

### 步骤 6：验证编译

```bash
cargo check --package Qianlier
```
