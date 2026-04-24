# Rust 编码技能参考（Qianlier 项目向）

> **目标**：为本项目的 Rust 代码提供一致的编码模式和最佳实践参考。

---

## 1. 项目使用的 Rust 特性

| 特性 | 用途 |
|------|------|
| `edition = "2024"` | 使用最新 Rust 语法和语义 |
| `async/await` | 基于 tokio 的异步代理服务器 |
| `Arc<Mutex<T>>` | 多线程共享状态（CoreService） |
| `Rc<T>` | 单线程共享数据（Session in UI） |
| `trait Global` | GPUI 全局状态类型标记 |
| `proc_macro` | settings_macros, util_macros |
| `workspace inheritance` | Cargo.toml 依赖版本统一管理 |

## 2. 错误处理模式

### 2.1 项目使用的错误库
```rust
anyhow       // 应用层通用错误 → use anyhow::Result / Context
thiserror    // 库层自定义错误 → #[derive(Error)]
tracing      // 结构化日志 → info!/debug!/error!
```

### 2.2 典型模式

```rust
// ✅ 模式1：传播 + 上下文
fn do_work(path: &Path) -> anyhow::Result<Data> {
    let content = std::fs::read_to_string(path)
        .context("Failed to read config file")?;
    let data: Data = serde_json::from_str(&content)
        .context("Failed to parse config JSON")?;
    Ok(data)
}

// ✅ 模式2：记录但不传播（UI 事件处理）
fn handle_event(&mut self, event: &Event, cx: &mut Context<Self>) {
    if let Err(e) = self.try_process(event) {
        error!("Failed to process event: {:#}", e);
    }
}

// ✅ 模式3：GPUI Entity 更新忽略错误
entity.update(cx, |this, cx| { this.do_thing(cx); }).ok();

// ✅ 模式4：Result 的 .log_err() 快捷方式
sender.send(msg).log_err();  // 等价于 if let Err(e) = ... { error!(...) }
```

### 2.3 反模式

```rust
// ❌ 禁止
let val = thing.unwrap();                         // 生产代码中 panic
let val = thing.expect("will never fail");        // 只要可能失败就不能 expect
let _ = fallible_operation();                     // 静默丢失错误
panic!("unexpected state: {:?}", state);          // 用 Result 或 error! 替代
```

## 3. 所有权与借用模式

### 3.1 异步上下文中的 clone（本项目惯例）
```rust
// 进入异步块前 clone 需要的数据
let tx = self.traffic_tx.clone();
let runtime = self.tokio_runtime.clone();
let cancel_token = self.cancel_token.clone().unwrap();

runtime.spawn(async move {
    // 使用已 clone 的 tx, cancel_token
    loop {
        tokio::select! {
            _ = cancel_token.cancelled() => break,
            record = receiver.recv() => {
                if tx.send(record).is_err() { break; }
            }
        }
    }
});
```

### 3.2 Entity 更新中的借用
```rust
// ✅ 正确：使用 update 方法，内部 cx 替代外部 cx
self.tree_state.update(cx, |state, cx| {
    state.set_items(items, cx);
});

// ❌ 错误：在 update 闭包中使用外部 cx
self.tree_state.update(cx, |state, _cx| {
    state.set_items(items, cx);  // 多重借用问题
});
```

## 4. GPUI 类型使用速查

| 类型 | 用途 | 示例 |
|------|------|------|
| `Entity<T>` | 可变状态的句柄 | `Entity<SessionPanel>` |
| `WeakEntity<T>` | 弱引用（打破循环） | 异步闭包中持有 |
| `Context<T>` | Entity 的可变上下文 | `cx: &mut Context<Self>` |
| `App` | 根上下文 | `cx: &mut App` |
| `AsyncApp` | 异步上下文 | `cx.spawn(async move \|cx\| ...)` |
| `Window` | 窗口引用 | `window: &mut Window` |
| `Subscription` | 事件订阅句柄 | `self._subscriptions.push(sub)` |
| `Task<R>` | 异步任务句柄 | `task.detach()` |
| `SharedString` | 共享字符串 | `impl Into<SharedString>` |
| `FocusHandle` | 焦点管理 | `cx.focus_handle()` |

## 5. 常用依赖速查

```toml
# 核心框架
gpui = "0.2.2"
gpui-component = { version = "0.5.1", features = ["webview", "tree-sitter-languages"] }

# 异步
tokio = { version = "1", features = ["rt", "sync", "net", "macros"] }
smol = "2"

# HTTP
hyper = { version = "1.8", default-features = false }
hyper-rustls = { version = "0.27", features = ["http1", "http2"] }

# 序列化
serde = { version = "1", features = ["derive"] }
serde_json = "1"

# 错误
anyhow = "1"
thiserror = "2"
tracing = "0.1"

# 网络
pcap = "2.3"
hyper-util = { version = "0.1", features = ["full"] }
```

## 6. 本项目特有约定

1. **新文件使用 `src/foo.rs` 而非 `src/foo/mod.rs`**（`.rules` 要求）
2. **库 crate 使用 `[lib] path = "xxx.rs"` 指定入口**（如 `crates/proxy/Cargo.toml` 中 `path = "src/proxy.rs"`）
3. **workspace 依赖统一在根 Cargo.toml 管理**，子 crate 使用 `workspace = true`
4. **避免缩写变量名**（`.rules` 要求：`queue` 而非 `q`）
5. **导入顺序**：std → 外部 → crate → super → self
