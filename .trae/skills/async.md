# 异步编程技能参考（Qianlier 项目内）

> **目标**：为本项目的 tokio 异步代码提供一致的模式和最佳实践参考。

---

## 1. 本项目异步架构

```
main thread (GPUI foreground)
├── cx.spawn() ─────────────→ 前台异步任务（UI 数据轮询）
│     └── cx.background_spawn() → 后台线程（CPU 密集 / 阻塞 I/O）
│
├── ProxyService.tokio_runtime ─→ 代理 Tokio Runtime（独立线程池）
│     └── runtime.spawn() ────→ 代理服务器主循环
│           ├── tokio::select! { cancel_token, traffic_receiver }
│           └── mpsc::UnboundedSender → 推送到 UI 层
│
└── CoreService thread ──────→ 原始线程（标准 mpsc channel）
      └── thread::spawn() ───→ loop { rx.recv() → match cmd {...} }
```

## 2. 关键模式

### 2.1 Tokio Runtime 管理（ProxyService）
```rust
// 创建独立 runtime（不阻塞 GPUI 主线程）
let runtime = tokio::runtime::Builder::new_multi_thread()
    .enable_all()
    .build()
    .context("Failed to build tokio runtime")?;

// 启动代理任务
runtime.spawn(async move {
    let proxy = start_proxy(options).await?;
    proxy.run().await?;
});

// 优雅关闭
cancel_token.cancel();
```

### 2.2 mpsc Channel 流量管道
```rust
// 创建无界通道
let (tx, rx) = mpsc::unbounded_channel();

// 生产者端（代理 runtime）
tokio::select! {
    _ = cancel_token.cancelled() => {
        proxy.shutdown();
        break;
    }
    record = receiver.recv() => {
        if tx.send(record).is_err() {
            break;  // 消费者已 drop
        }
    }
}

// 消费者端（GPUI 前台线程）
cx.spawn(async move |this, cx| {
    loop {
        let record = receiver.recv().await;
        let result = this.update(cx, |panel, cx| {
            panel.on_traffic_record(record, cx);
        });
        if result.is_err() { break; }  // Entity 已 drop
    }
}).detach();
```

### 2.3 CancellationToken 优雅关闭
```rust
use tokio_util::sync::CancellationToken;

let cancel = CancellationToken::new();
let cancel_clone = cancel.clone();

// 监听取消信号
tokio::select! {
    _ = cancel_clone.cancelled() => { break; }
    // ... 其他分支
}

// 外部触发取消
cancel.cancel();
```

### 2.4 GPUI 异步任务
```rust
// spawn（前台线程异步）
cx.spawn(async move |this, cx| {
    // cx 是 AsyncApp 或特定的异步上下文类型
    this.update(cx, |this, cx| {
        this.state = new_state;
        cx.notify();
    }).log_err();
}).detach();

// background_spawn（后台线程，再回到前台）
cx.spawn(async move |this, cx| {
    let result = cx.background_spawn(async move {
        // 耗时操作——不在 UI 线程
        compute_heavy().await
    }).await;

    this.update(cx, |this, cx| {
        this.result = Some(result);
        cx.notify();
    }).ok();
}).detach();
```

### 2.5 标准 mpsc Channel（CoreService 线程通信）
```rust
// 创建
let (tx, rx) = std::sync::mpsc::channel();

// 生产者
tx.send(Message::Connect("device".into())).log_err();

// 消费者（独立线程）
thread::spawn(move || {
    while let Ok(cmd) = rx.recv() {
        match cmd {
            Message::Init => { ... }
            Message::Connect(device) => { ... }
            Message::Disconnect => { ... }
            Message::Refresh => { ... }
        }
    }
});
```

## 3. Task 生命周期管理

```rust
// 方式1：detach（无限期运行，不关心结果）
task.detach();

// 方式2：detach + 错误记录
task.detach_and_log_err(cx);

// 方式3：存储到字段（随结构体 drop 而取消）
struct MyService {
    _task: Task<()>,
}

// 方式4：等待完成
let result = task.await;

// 方式5：创建即完成的 task
Task::ready(())
```

## 4. 常见陷阱

| 陷阱 | 解决方案 |
|------|---------|
| Entity drop 后 spawn 任务仍运行 | 检查 `this.update(cx, ...)` 的 Result，Err 时 break |
| `runtime.spawn` 阻塞 GPUI 主线程 | 使用独立的 tokio Runtime（非 GPUI 的 executor） |
| `cx.spawn` 中的 cx 生命周期 | 异步闭包内只能用 AsyncApp，不能用 App 或 Context<T> |
| mpsc sender 全部 drop 后 receiver 返回 None | 消费者要处理 None 情况 |
| CancellationToken 忽略 | 确保所有 spawn 任务都监听了 cancel token |

## 5. 本项目 async 依赖

```toml
tokio = { version = "1", features = ["rt", "sync", "net", "macros", "fs"] }
smol = "2"
futures = "0.3"
futures-util = "0.3"
async-trait = "0.1"
```

## 6. 调试异步问题

```rust
// 1. 启用 tokio 追踪
// RUST_LOG=tokio=trace cargo run

// 2. 使用 tracing 记录关键异步路径
info!("Starting proxy on port {}", port);
debug!("Traffic record: {} {} {}", method, host, path);
error!("Proxy failed: {:#}", err);

// 3. 检查是否有 task 泄漏
// 每个 spawn 必须 detach / await / 存入字段
```
