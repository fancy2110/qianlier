# 修复计划：Proxy Record 启动后 session_list 为空 + 500 错误

## 问题概述

当 proxy 启动并打开 Record 开关后，访问 `http://127.0.0.1:8080/` 出现以下问题：
1. 返回 `{"error": "Internal Server Error", "status": 500}`
2. session_list 面板为空，没有任何数据
3. StatusBar 中的 Records 计数会增加

---

## 根因分析

### Bug 1：访问 `http://127.0.0.1:8080/` 返回 500 错误

**原因：** 当浏览器中直接输入 `http://127.0.0.1:8080/` 访问代理地址时，浏览器发送的是**普通 HTTP 请求**（非代理风格）：
```
GET / HTTP/1.1
Host: 127.0.0.1:8080
```

`build_target_uri()` 方法（[handler.rs:L345-L372](file:///Users/xiaocy/Documents/fancy2110/Qianlier/crates/proxy/src/handler.rs#L345-L372)）期望接收绝对 URI（如 `http://example.com/path`），当收到相对路径 `/` 时：
- L352-L354: `original_uri.host()` 返回 `None`（因为 `/` 没有 host 部分）
- 抛出 `ProxyError::InvalidUri("Missing host in URI")`
- 该错误在 [error.rs:L123](file:///Users/xiaocy/Documents/fancy2110/Qianlier/crates/proxy/src/error.rs#L123) 的 catch-all 分支中被映射为 `StatusCode::INTERNAL_SERVER_ERROR`
- `synthetic_error_response()` 生成 `{"error": "Internal Server Error", "status": 500}`

**错误流程追踪：**
```
浏览器 GET / HTTP/1.1
  → HttpMessageHandler::handle_request() [handler.rs:L77]
    → TrafficRecord::new() 创建录制记录 [L87-L90]
    → handle_request_inner() [L92-L94]
      → build_target_uri("/") [L233]
        → original_uri.host() = None → Err(InvalidUri) [L352-L354]
    → 错误分支：add_tag("error")，response 保持 None [L122-L128]
    → record_traffic(traffic_record) 发送无响应的记录 [L131]
    → synthetic_error_response(500) 返回 JSON 错误 [L135-L137]
```

### Bug 2：session_list 面板为空

**原因：** `TrafficPanel` 维护了两个独立的数据源，但从未同步：

1. `self.items: Vec<TreeItem>` — 在数据变更时被正确更新
2. `self.tree_state: Entity<TreeState>` — **始终为空，从未被填充**

`tree::tree(&self.tree_state, ...)` 渲染依赖于 `TreeState` 内部的 `entries` 列表。由于 `TreeState` 从未通过 `set_items()` / `items()` 方法接收过条目数据，内部 `entries` 始终为空 `Vec`，导致树形视图不会渲染任何内容。

`gpui_component` 的 `TreeState` API（[tree.rs](file:///Users/xiaocy/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/gpui-component-0.5.1/src/tree.rs)）：
- **初始设置：** `TreeState::new(cx).items(items)` — 构造时传入
- **运行时更新：** `state.set_items(items, cx)` — 全量替换（没有增量 add/push/remove 方法）

### Bug 3（附带）：Records 计数增加但未显示

**原因：** StatusBar 直接从 `TrafficStore::global(cx).len()` 读取计数，TrafficStore 的 `records` Vec 确实在增加（traffic task 正确调用了 `add_traffic_record()`），所以计数正确显示。但 TrafficPanel 的 TreeState 没有同步，所以列表为空。

---

## 修复方案

### 修复 1：处理非代理风格的 HTTP 请求（`handler.rs`）

**文件：** [`crates/proxy/src/handler.rs`](file:///Users/xiaocy/Documents/fancy2110/Qianlier/crates/proxy/src/handler.rs)

**方案：** 在 `handle_request_inner` 中，当 `build_target_uri` 因缺少 host 而失败时，尝试从 HTTP `Host` header 中提取目标主机来构造完整 URI。

**具体修改：**

修改 `build_target_uri`（L345-L372），新增一个参数 `host_header: Option<&str>`，当 `original_uri.host()` 为 `None` 时，尝试从 `Host` header 构建目标 URI：

```rust
fn build_target_uri(
    &self,
    original_uri: &Uri,
    _tls_enabled: bool,
    host_header: Option<&str>,
) -> ProxyResult<Uri> {
    let uri_str = original_uri.to_string();

    if uri_str.starts_with("http://") || uri_str.starts_with("https://") {
        return Ok(original_uri.clone());
    }

    let host = original_uri
        .host()
        .or_else(|| host_header.and_then(|h| h.split(':').next()))
        .ok_or_else(|| ProxyError::InvalidUri("Missing host in URI".to_string()))?;

    // ... 其余保持不变
}
```

并在 `handle_request_inner` 的调用处（L233）传入 `Host` header：

```rust
let host_header = headers.get(http::header::HOST).and_then(|v| v.to_str().ok());
let mut target_uri = self.build_target_uri(&uri, tls_enabled, host_header)?;
```

**效果：** 当浏览器直接访问 `http://127.0.0.1:8080/` 时，请求 URI 为 `/`，但 `Host` header 为 `127.0.0.1:8080`。修改后 `build_target_uri` 会从 Host header 提取 `127.0.0.1` 作为目标主机，构建 `http://127.0.0.1:8080/` 作为转发目标（虽然这会请求自身，但至少不会 500）。

### 修复 2：初始化时将 items 同步到 TreeState（`session_list_panel.rs`）

**文件：** [`app/qianlier/src/ui/session_list_panel.rs`](file:///Users/xiaocy/Documents/fancy2110/Qianlier/app/qianlier/src/ui/session_list_panel.rs)

**修改位置 1：** 构造函数 `new()` 中 L87：

```rust
// 修改前：
let tree_state = cx.new(|cx| TreeState::new(cx));

// 修改后：
let tree_state = cx.new(|cx| TreeState::new(cx).items(items.clone()));
```

**修改位置 2：** Store 订阅回调中（L91-L98），在 `cx.notify()` 之前添加同步：

```rust
let store_sub = cx.observe_global::<TrafficStore>(move |this: &mut TrafficPanel, cx| {
    let store = TrafficStore::global(cx);
    let records: Vec<Rc<TrafficRecord>> = store.records().to_vec();
    this.items = Self::build_items_from_records(&records, this.sort_column, this.sort_ascending);
    this.records = records;
    // 新增：同步到 TreeState
    this.tree_state.update(cx, |state, cx| {
        state.set_items(this.items.clone(), cx);
    });
    cx.notify();
});
```

**修改位置 3：** `toggle_sort` 方法（L180-L190），在 `cx.notify()` 之前添加：

```rust
fn toggle_sort(&mut self, column: SortColumn, cx: &mut Context<Self>) {
    if self.sort_column == column {
        self.sort_ascending = !self.sort_ascending;
    } else {
        self.sort_column = column;
        self.sort_ascending = true;
    }
    self.items =
        Self::build_items_from_records(&self.records, self.sort_column, self.sort_ascending);
    // 新增：同步到 TreeState
    self.tree_state.update(cx, |state, cx| {
        state.set_items(self.items.clone(), cx);
    });
    cx.notify();
}
```

**修改位置 4：** `rebuild_items` 方法（L418-L439），在方法末尾添加：

```rust
fn rebuild_items(&mut self, cx: &mut Context<Self>) {
    // ... 现有过滤逻辑 ...

    self.records = all;
    self.items =
        Self::build_items_from_records(&self.records, self.sort_column, self.sort_ascending);

    // 新增：同步到 TreeState
    self.tree_state.update(cx, |state, cx| {
        state.set_items(self.items.clone(), cx);
    });
}
```

### 修复 3（可选增强）：处理自身代理循环

**文件：** [`crates/proxy/src/handler.rs`](file:///Users/xiaocy/Documents/fancy2110/Qianlier/crates/proxy/src/handler.rs)

当修复 1 完成后，访问 `http://127.0.0.1:8080/` 会尝试将请求转发到 `http://127.0.0.1:8080/`（自身），造成代理循环。代理自身应该提供一个简单的状态页面或友好的错误提示。

**方案：** 在 `handle_request_inner` 中，转发前检测目标是否为代理自身地址，如果是则返回友好的提示信息：

```rust
// 在 forwarder.request() 之前（L300 附近）添加检测
let target_host = target_uri.host().unwrap_or("");
let target_port = target_uri.port_u16().unwrap_or(80);
let listen_port = self.config.http_port.unwrap_or(8080);

if target_host == "127.0.0.1" || target_host == "localhost" {
    if target_port == listen_port {
        return Ok(Response::builder()
            .status(StatusCode::OK)
            .header(http::header::CONTENT_TYPE, "text/html; charset=utf-8")
            .body(ResponseBody::from_string(
                "<html><body><h1>Qianlier Proxy</h1><p>Proxy server is running.</p></body></html>".to_string()
            ))
            .unwrap());
    }
}
```

或者作为更简单的替代方案：返回 400 Bad Request 而不是尝试转发到自身。

---

## 修改文件清单

| 文件 | 修改内容 | 优先级 |
|------|----------|--------|
| `crates/proxy/src/handler.rs` | 修复 1: `build_target_uri` 支持从 Host header 提取目标 | **高** |
| `crates/proxy/src/handler.rs` | 修复 3: 检测代理自身循环，返回友好页面 | **中** |
| `app/qianlier/src/ui/session_list_panel.rs` | 修复 2: 4 处 TreeState 同步 | **高** |

---

## 验证步骤

1. 启动应用，切换到 Proxy 模式，打开 Record 开关
2. 在浏览器中访问 `http://127.0.0.1:8080/`
3. 验证：不再返回 500 错误，能看到友好页面
4. 验证：session_list 面板中能看到新记录
5. 通过浏览器代理配置访问外部网站，验证记录正常显示
6. 验证 StatusBar 中 Records 计数与会话列表一致
